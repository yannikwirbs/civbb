//! A test client of the node, shared by the integration tests: hello, join, control messages and poses.
#![allow(dead_code, reason = "each test file uses a part of it")]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use civbb_node::{Node, dev};
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::{
    ClientControl, ClientDatagram, InstanceId, Message, PlayerId, SeatKey, ServerControl, ServerDatagram, VERSION,
    frame,
};
use quinn::rustls::pki_types::CertificateDer;
use tokio::time::timeout;

/// Longest any expected message may take.
pub const WAIT: Duration = Duration::from_secs(5);

/// Lets this process run before normal ones: a loaded PC holds its threads up for longer than the tests allow the node and
/// its clients, which have PCs of their own (#233).
pub fn prioritise() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, HIGH_PRIORITY_CLASS, SetPriorityClass};
        // SAFETY: the pseudo handle of the calling process is always valid.
        unsafe { SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS) };
    }
}

/// A key that no other client of the test has.
pub fn key() -> SeatKey {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    SeatKey(u128::from(NEXT.fetch_add(1, Relaxed)).to_le_bytes())
}

/// A test client: one connection, its control stream and a read buffer.
pub struct Client {
    pub conn: quinn::Connection,
    pub send: quinn::SendStream,
    recv: quinn::RecvStream,
    buf: Vec<u8>,
    /// The node's clock as far as this client knows it (ADR 0148).
    clock: Box<dyn Fn() -> u64 + Send>,
    pub key: SeatKey,
}

impl Client {
    pub async fn connect(node: &Node) -> Client {
        Client::connect_through(node, node.addr).await
    }

    /// Connects to the node through `addr`, which forwards to it.
    pub async fn connect_through(node: &Node, addr: std::net::SocketAddr) -> Client {
        Client::connect_with(node, addr, quinn::TransportConfig::default()).await
    }

    pub async fn connect_with(node: &Node, addr: std::net::SocketAddr, transport: quinn::TransportConfig) -> Client {
        Client::try_connect(node, addr, transport).await.expect("handshake")
    }

    /// [`Client::connect_with`] of a node that may refuse it.
    pub async fn try_connect(
        node: &Node,
        addr: std::net::SocketAddr,
        transport: quinn::TransportConfig,
    ) -> Result<Client, quinn::ConnectionError> {
        let clock = node.clock();
        let mut c = Client::dial(node.certificate.clone(), "127.0.0.1:0", addr, transport).await?;
        c.clock = Box::new(move || clock.now());
        Ok(c)
    }

    /// Connects from `from` to the node at `addr` that has `certificate`: another program's or another PC's. Its clock is
    /// unknown until [`Client::sync`].
    pub async fn dial(
        certificate: CertificateDer<'static>,
        from: &str,
        addr: std::net::SocketAddr,
        transport: quinn::TransportConfig,
    ) -> Result<Client, quinn::ConnectionError> {
        prioritise();
        let mut endpoint = quinn::Endpoint::client(from.parse().expect("address")).expect("endpoint");
        let mut config = dev::client_config(certificate).expect("client config");
        config.transport_config(Arc::new(transport));
        endpoint.set_default_client_config(config);
        let conn = endpoint.connect(addr, dev::SERVER_NAME).expect("connect").await?;
        let (send, recv) = conn.open_bi().await.expect("control stream");
        Ok(Client {
            conn,
            send,
            recv,
            buf: Vec::new(),
            clock: Box::new(|| 0),
            key: key(),
        })
    }

    /// Sends a pose update stamped with the node's clock.
    pub fn pose(&self, update: pose::Update) {
        let time = (self.clock)() as u32;
        let m = ClientDatagram::Pose {
            time,
            update: update.into(),
        };
        self.conn.send_datagram(m.encode().into()).expect("datagram");
    }

    /// Sends a voice frame stamped with the node's clock.
    pub fn voice(&self, seq: u16, frame: Vec<u8>) {
        let time = (self.clock)() as u32;
        let m = ClientDatagram::Voice { seq, time, frame };
        self.conn.send_datagram(m.encode().into()).expect("datagram");
    }

    /// Asks the node for its clock, after the hello; other control messages that arrive first are dropped.
    pub async fn sync(&mut self) {
        self.send(ClientControl::Ping { time: 0 }).await;
        loop {
            match self.next().await.expect("a pong") {
                ServerControl::Pong { server, .. } => {
                    let then = std::time::Instant::now();
                    self.clock = Box::new(move || server + then.elapsed().as_micros() as u64);
                    return;
                }
                _ => continue,
            }
        }
    }

    pub async fn send(&mut self, m: ClientControl) {
        self.send.write_all(&frame::encode(&m)).await.expect("send");
    }

    /// The next control message, `None` when the node finished the stream.
    pub async fn next(&mut self) -> Option<ServerControl> {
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

    pub async fn expect(&mut self, m: ServerControl) {
        assert_eq!(self.next().await, Some(m));
    }

    /// Hello and join instance 1; returns the client's player id.
    pub async fn join(node: &Node) -> (Client, PlayerId) {
        Client::connect(node).await.enter().await
    }

    /// [`Client::join`] of a connected client.
    pub async fn enter(self) -> (Client, PlayerId) {
        let mut c = self;
        c.send(ClientControl::Hello {
            version: VERSION,
            build: "test".into(),
        })
        .await;
        c.expect(ServerControl::Welcome { version: VERSION }).await;
        c.send(ClientControl::Join {
            instance: InstanceId(1),
            key: c.key,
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

/// Sends `pose` until the node acknowledges it, so the node holds it as the player's newest.
pub async fn send_until_acked(c: &Client, tx: &mut pose::Sender, pose: &Pose) {
    timeout(WAIT, async {
        loop {
            let update = tx.update(pose);
            let seq = update.seq;
            c.pose(update);
            while let Ok(Ok(d)) = timeout(Duration::from_millis(20), c.conn.read_datagram()).await {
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
    .expect("the node acknowledges the pose");
}
