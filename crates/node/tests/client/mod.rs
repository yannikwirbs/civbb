//! A test client of the node, shared by the integration tests: hello, join, control messages and poses.
#![allow(dead_code, reason = "each test file uses a part of it")]

use std::time::Duration;

use civbb_node::{Clock, Node, dev};
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::{
    ClientControl, ClientDatagram, InstanceId, Message, PlayerId, ServerControl, ServerDatagram, VERSION, frame,
};
use tokio::time::timeout;

/// Longest any expected message may take.
pub const WAIT: Duration = Duration::from_secs(5);

/// A test client: one connection, its control stream and a read buffer.
pub struct Client {
    pub conn: quinn::Connection,
    pub send: quinn::SendStream,
    recv: quinn::RecvStream,
    buf: Vec<u8>,
    clock: Clock,
}

impl Client {
    pub async fn connect(node: &Node) -> Client {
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
            clock: node.clock(),
        }
    }

    /// Sends a pose update stamped with the node's clock.
    pub fn pose(&self, update: pose::Update) {
        let time = self.clock.now() as u32;
        let m = ClientDatagram::Pose {
            time,
            update: update.into(),
        };
        self.conn.send_datagram(m.encode().into()).expect("datagram");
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
