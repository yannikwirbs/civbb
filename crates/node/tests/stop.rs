//! A node that stops: its clients hear of it at once, and the program ends on a signal (ADR 0277). Also a client of a node
//! that runs elsewhere, which the image's workflow joins the container with.

use std::net::{SocketAddr, ToSocketAddrs};
use std::time::{Duration, Instant};

use civbb_node::{Config, Node};
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::{ClientControl, InstanceId, Message, ServerControl, ServerDatagram};
use quinn::rustls::pki_types::CertificateDer;
use tokio::time::timeout;

use crate::client::{Client, WAIT};

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_node_tells_its_clients_at_once() {
    let node = Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        ..Config::default()
    })
    .expect("node starts");
    let (a, _) = Client::join(&node).await;
    // Joins on a runtime that nothing drives afterwards, so it never answers again.
    let (elsewhere, silent) = std::thread::scope(|s| {
        s.spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            let (silent, _) = runtime.block_on(Client::join(&node));
            (runtime, silent)
        })
        .join()
        .expect("the silent client joins")
    });

    let start = Instant::now();
    let (heard, ()) = tokio::join!(
        async { (timeout(WAIT, a.conn.closed()).await, start.elapsed()) },
        async {
            timeout(Duration::from_secs(2), node.stop())
                .await
                .expect("stops in time")
        },
    );
    let (reason, after) = heard;
    let quinn::ConnectionError::ApplicationClosed(close) = reason.expect("closed") else {
        panic!("the node closes the connection");
    };
    assert_eq!(&close.reason[..], b"node closing");
    assert!(after < Duration::from_millis(500), "heard after {after:?}");
    drop(silent);
    elsewhere.shutdown_background();
}

#[cfg(unix)]
mod signals {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    /// The program, ended if the test fails.
    struct Running(Child);

    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn stops_on(signal: &str) {
        let identity = std::env::temp_dir().join(format!("civbb-stop-{}{signal}.pem", std::process::id()));
        let child = Command::new(env!("CARGO_BIN_EXE_civbb-node"))
            .args(["serve", "--listen", "127.0.0.1:0", "--identity"])
            .arg(&identity)
            .stderr(Stdio::piped())
            .spawn()
            .expect("the program starts");
        let mut node = Running(child);
        // Kept open until the program has ended: it says that it stops.
        let mut lines = BufReader::new(node.0.stderr.take().expect("piped")).lines();
        let ready = lines.any(|l| l.expect("a line").starts_with("civbb-node: listening on"));
        assert!(ready, "the program ended before it listened");
        let pid = node.0.id().to_string();
        assert!(
            Command::new("kill")
                .args([signal, &pid])
                .status()
                .expect("kill")
                .success()
        );
        let start = Instant::now();
        let status = loop {
            if let Some(status) = node.0.try_wait().expect("the program's state") {
                break status;
            }
            assert!(start.elapsed() < Duration::from_secs(2), "{signal} does not stop it");
            std::thread::sleep(Duration::from_millis(10));
        };
        let _ = std::fs::remove_file(identity);
        assert!(status.success(), "{signal}: {status}");
    }

    #[test]
    fn sigterm_stops_the_program() {
        stops_on("-TERM");
    }

    #[test]
    fn sigint_stops_the_program() {
        stops_on("-INT");
    }
}

/// `CIVBB_NODE_ADDR=host:port CIVBB_NODE_CERT=node.der cargo test -p civbb-node --test all joins_a_node -- --ignored`
#[tokio::test]
#[ignore = "needs CIVBB_NODE_ADDR and CIVBB_NODE_CERT"]
async fn joins_a_node_elsewhere() {
    let var = |name| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    // IPv4 as the node listens by default: `localhost` names `::1` first.
    let addr = var("CIVBB_NODE_ADDR")
        .to_socket_addrs()
        .expect("CIVBB_NODE_ADDR as host:port")
        .find(SocketAddr::is_ipv4)
        .expect("an IPv4 address of that name");
    let certificate = CertificateDer::from(std::fs::read(var("CIVBB_NODE_CERT")).expect("the certificate"));
    let connect = async || {
        let dialled = Client::dial(certificate.clone(), "0.0.0.0:0", addr, Default::default());
        let client = timeout(WAIT, dialled).await.expect("an answer in time");
        client.expect("handshake").enter().await
    };

    // The second gets the first with the join snapshot; a node in use has other players and things as well.
    let (mut a, pa) = connect().await;
    let (mut b, _) = connect().await;
    loop {
        if let ServerControl::PlayerJoined { player, .. } = b.next().await.expect("the snapshot")
            && player == pa
        {
            break;
        }
    }

    a.sync().await;
    let mut tx = pose::Sender::default();
    let pose = Pose::default();
    timeout(WAIT, async {
        loop {
            let update = tx.update(&pose);
            let seq = update.seq;
            a.pose(update);
            while let Ok(Ok(d)) = timeout(Duration::from_millis(100), a.conn.read_datagram()).await {
                if let Ok(ServerDatagram::Ack { seq: acked }) = ServerDatagram::decode(&d) {
                    tx.ack(acked);
                    if acked == seq {
                        return;
                    }
                }
            }
        }
    })
    .await
    .expect("the node acknowledges a pose");

    a.send(ClientControl::Leave).await;
    loop {
        if let ServerControl::PlayerLeft { player } = b.next().await.expect("the node says who left")
            && player == pa
        {
            break;
        }
    }
    for c in [&a, &b] {
        c.conn.close(0u32.into(), b"done");
    }
    // The closes go out before the runtime ends.
    tokio::time::sleep(Duration::from_millis(100)).await;
}
