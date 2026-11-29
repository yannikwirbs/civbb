//! A node on loopback with test clients: joins and leaves announced, poses relayed, refusals for wrong versions,
//! unknown instances, full instances and out-of-order messages.

use std::time::Duration;

use civbb_node::{Config, Node, dev};
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::{
    ClientControl, ClientDatagram, InstanceId, Message, PlayerId, Refusal, ServerControl, ServerDatagram, VERSION,
    frame,
};
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(5);

fn node(max_players: usize) -> Node {
    Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        max_players,
    })
    .expect("node starts")
}

/// A test client: one connection, its control stream and a read buffer.
struct Client {
    conn: quinn::Connection,
    send: quinn::SendStream,
    recv: quinn::RecvStream,
    buf: Vec<u8>,
}

impl Client {
    async fn connect(node: &Node) -> Client {
        let mut endpoint = quinn::Endpoint::client("127.0.0.1:0".parse().expect("address")).expect("endpoint");
        endpoint.set_default_client_config(dev::client_config(node.certificate.clone()).expect("client config"));
        let conn = endpoint
            .connect(node.addr, dev::SERVER_NAME)
            .expect("connect")
            .await
            .expect("handshake");
        let (send, recv) = conn.open_bi().await.expect("control stream");
        Client {
            conn,
            send,
            recv,
            buf: Vec::new(),
        }
    }

    async fn send(&mut self, m: ClientControl) {
        self.send.write_all(&frame::encode(&m)).await.expect("send");
    }

    /// The next control message, `None` when the node finished the stream.
    async fn next(&mut self) -> Option<ServerControl> {
        timeout(WAIT, async {
            loop {
                if let Some((m, used)) = frame::decode(&self.buf).expect("valid frame") {
                    self.buf.drain(..used);
                    return Some(m);
                }
                let mut chunk = [0u8; 1024];
                match self.recv.read(&mut chunk).await {
                    Ok(Some(n)) => self.buf.extend_from_slice(&chunk[..n]),
                    _ => return None,
                }
            }
        })
        .await
        .expect("a control message in time")
    }

    async fn expect(&mut self, m: ServerControl) {
        assert_eq!(self.next().await, Some(m));
    }

    /// Hello and join instance 1; returns the client's player id.
    async fn join(node: &Node) -> (Client, PlayerId) {
        let mut c = Client::connect(node).await;
        c.send(ClientControl::Hello {
            version: VERSION,
            build: "test".into(),
        })
        .await;
        c.expect(ServerControl::Welcome { version: VERSION }).await;
        c.send(ClientControl::Join {
            instance: InstanceId(1),
        })
        .await;
        match c.next().await {
            Some(ServerControl::Joined {
                instance: InstanceId(1),
                you,
            }) => (c, you),
            other => panic!("expected Joined, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn two_clients_see_each_other_join_relay_and_leave() {
    let node = node(80);
    let (mut a, pa) = Client::join(&node).await;
    let (mut b, pb) = Client::join(&node).await;
    assert_ne!(pa, pb);
    b.expect(ServerControl::PlayerJoined { player: pa }).await;
    a.expect(ServerControl::PlayerJoined { player: pb }).await;

    // A streams 60 poses with acks on both legs (A from the node, B to the node); datagrams may be lost even on
    // loopback, so B checks the newest pose it applied, and that deltas, not only full states, arrived.
    let mut tx = pose::Sender::default();
    let mut rx = pose::Receiver::default();
    let mut deltas = 0;
    let mut last = Pose::default();
    for i in 0..60 {
        last = Pose {
            heading: i * 100,
            params: vec![i as u8],
            ..Pose::default()
        };
        let update = tx.update(&last);
        a.conn
            .send_datagram(ClientDatagram::Pose { update: update.into() }.encode().into())
            .expect("datagram");
        tokio::time::sleep(Duration::from_millis(5)).await;
        while let Ok(Ok(d)) = timeout(Duration::from_millis(1), a.conn.read_datagram()).await {
            match ServerDatagram::decode(&d).expect("valid datagram") {
                ServerDatagram::Ack { seq } => tx.ack(seq),
                other => panic!("the sender hears only acks, got {other:?}"),
            }
        }
        while let Ok(Ok(d)) = timeout(Duration::from_millis(1), b.conn.read_datagram()).await {
            let ServerDatagram::Pose { player, update } = ServerDatagram::decode(&d).expect("valid datagram") else {
                panic!("B is sent poses only");
            };
            assert_eq!(player, pa);
            deltas += usize::from(update.back != 0);
            if rx.receive(&update).is_some() {
                let ack = ClientDatagram::Ack {
                    acks: vec![(pa, update.seq)],
                };
                b.conn.send_datagram(ack.encode().into()).expect("datagram");
            }
        }
    }
    // Resend the last pose until B has it (a lost final datagram is not resent otherwise).
    timeout(WAIT, async {
        while rx.newest() != Some(&last) {
            let update = tx.update(&last);
            a.conn
                .send_datagram(ClientDatagram::Pose { update: update.into() }.encode().into())
                .expect("datagram");
            if let Ok(Ok(d)) = timeout(Duration::from_millis(20), b.conn.read_datagram()).await
                && let Ok(ServerDatagram::Pose { update, .. }) = ServerDatagram::decode(&d)
            {
                rx.receive(&update);
            }
        }
    })
    .await
    .expect("B applies A's last pose");
    assert!(deltas > 30, "only {deltas} of 60 relayed updates were deltas");

    b.send(ClientControl::Leave).await;
    a.expect(ServerControl::PlayerLeft { player: pb }).await;
    // A dropped connection counts as a leave too.
    let (c, pc) = Client::join(&node).await;
    a.expect(ServerControl::PlayerJoined { player: pc }).await;
    c.conn.close(0u32.into(), b"bye");
    a.expect(ServerControl::PlayerLeft { player: pc }).await;
}

#[tokio::test]
async fn refusals() {
    let node = node(1);
    // A version outside the node's range: refused, then the stream ends.
    let mut c = Client::connect(&node).await;
    c.send(ClientControl::Hello {
        version: VERSION + 1,
        build: "future".into(),
    })
    .await;
    c.expect(ServerControl::Refused {
        reason: Refusal::Version {
            oldest: civbb_protocol::OLDEST,
            newest: VERSION,
        },
    })
    .await;
    assert_eq!(c.next().await, None);

    // Join before hello breaks the protocol.
    let mut c = Client::connect(&node).await;
    c.send(ClientControl::Join {
        instance: InstanceId(1),
    })
    .await;
    c.expect(ServerControl::Refused {
        reason: Refusal::Protocol,
    })
    .await;
    assert_eq!(c.next().await, None);

    // An unknown instance, then the one instance at capacity; the connection stays usable.
    let (_first, _) = Client::join(&node).await;
    let mut c = Client::connect(&node).await;
    c.send(ClientControl::Hello {
        version: VERSION,
        build: "test".into(),
    })
    .await;
    c.expect(ServerControl::Welcome { version: VERSION }).await;
    c.send(ClientControl::Join {
        instance: InstanceId(9),
    })
    .await;
    c.expect(ServerControl::Refused {
        reason: Refusal::NoInstance,
    })
    .await;
    c.send(ClientControl::Join {
        instance: InstanceId(1),
    })
    .await;
    c.expect(ServerControl::Refused { reason: Refusal::Full }).await;

    // Bytes that are not a frame break the protocol.
    let mut c = Client::connect(&node).await;
    c.send.write_all(&[0xff; 6]).await.expect("send");
    c.expect(ServerControl::Refused {
        reason: Refusal::Protocol,
    })
    .await;
}
