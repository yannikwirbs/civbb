//! A node on loopback with test clients: joins and leaves announced, poses relayed, refusals for wrong versions,
//! unknown instances, full instances and out-of-order messages.

use std::time::Duration;

use civbb_node::{Config, Node, dev};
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

    // Datagrams may be lost even on loopback: send until one arrives.
    let pose = ClientDatagram::Pose { data: vec![1, 2, 3] }.encode();
    let received = timeout(WAIT, async {
        loop {
            a.conn.send_datagram(pose.clone().into()).expect("datagram");
            if let Ok(Ok(d)) = timeout(Duration::from_millis(100), b.conn.read_datagram()).await {
                return ServerDatagram::decode(&d).expect("valid datagram");
            }
        }
    })
    .await
    .expect("a relayed pose");
    assert_eq!(
        received,
        ServerDatagram::Pose {
            player: pa,
            data: vec![1, 2, 3]
        }
    );
    // The sender does not hear its own pose back.
    assert!(
        timeout(Duration::from_millis(200), a.conn.read_datagram())
            .await
            .is_err()
    );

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
