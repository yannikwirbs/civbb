//! What one hostile client can do to the node and the others (#244, ADR 0178): joining and leaving without end is told to
//! the others a few times only, and who doesn't read is disconnected and loses its seat.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use civbb_node::manager::Limits;
use civbb_node::{Config, Node, dev};
use civbb_protocol::{ClientControl, InstanceId, Refusal, SeatKey, ServerControl, VERSION, frame};
use tokio::time::timeout;

use crate::client::{Client, WAIT, prioritise};

const JOIN: ClientControl = ClientControl::Join {
    instance: InstanceId(1),
    key: SeatKey([1; 16]),
};

fn node(players: usize) -> Node {
    limited(Limits {
        players,
        ..Limits::default()
    })
}

fn limited(limits: Limits) -> Node {
    Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        limits,
        ..Config::default()
    })
    .expect("node starts")
}

fn hello() -> ClientControl {
    ClientControl::Hello {
        version: VERSION,
        build: "test".into(),
    }
}

fn bytes(messages: &[ClientControl]) -> Vec<u8> {
    messages.iter().flat_map(frame::encode).collect()
}

#[tokio::test]
async fn joins_and_leaves_in_a_loop_reach_the_others_a_few_times_only() {
    let node = node(10);
    let (mut other, _) = Client::join(&node).await;
    let (mut c, _) = Client::join(&node).await;
    let (mut patient, _) = Client::join(&node).await;
    c.send
        .write_all(&bytes(&[ClientControl::Leave, JOIN]).repeat(1000))
        .await
        .expect("send");
    let mut answers = Vec::new();
    while let Some(m) = c.next().await {
        answers.push(m);
    }
    let joined = |m: &&ServerControl| matches!(m, ServerControl::Joined { .. });
    assert_eq!(answers.iter().filter(joined).count(), 2, "{answers:?}");
    let refused = |reason| ServerControl::Refused { reason };
    // The leave after the refused join is out of order, which ends the connection.
    let last = [refused(Refusal::Denied), refused(Refusal::Protocol)];
    assert!(answers.ends_with(&last), "{answers:?}");
    let mut told = 0;
    while let Ok(m) = timeout(Duration::from_millis(500), other.next()).await {
        assert!(m.is_some(), "disconnected");
        told += 1;
    }
    // Both others joined, then the one in the loop left three times and joined twice.
    assert_eq!(told, 2 + 5);

    // Who is refused for it and asks again gets in before the time outside an instance is over.
    patient
        .send
        .write_all(&bytes(&[ClientControl::Leave, JOIN]).repeat(2))
        .await
        .expect("send");
    patient.send(ClientControl::Leave).await;
    let (mut joins, mut denials) = (0, 0);
    while joins < 3 {
        match patient.next().await {
            Some(ServerControl::Joined { .. }) => joins += 1,
            Some(ServerControl::Refused {
                reason: Refusal::Denied,
            }) => denials += 1,
            Some(_) => continue,
            None => panic!("disconnected after {joins} joins and {denials} denials"),
        }
        if joins == 2 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            patient.send(JOIN).await;
        }
    }
    assert!(denials > 10, "{denials} denials");
}

/// Connects someone who lets the node send nothing on the control stream, but keeps the connection alive, and who says
/// `messages`.
async fn deaf(node: &Node, messages: &[ClientControl]) -> (quinn::Connection, quinn::SendStream, quinn::RecvStream) {
    prioritise();
    let mut transport = quinn::TransportConfig::default();
    transport
        .stream_receive_window(0u32.into())
        .keep_alive_interval(Some(Duration::from_secs(1)));
    let mut config = dev::client_config(node.certificate.clone()).expect("client config");
    config.transport_config(Arc::new(transport));
    let mut endpoint = quinn::Endpoint::client("127.0.0.1:0".parse().expect("address")).expect("endpoint");
    endpoint.set_default_client_config(config);
    let connecting = endpoint.connect(node.addr, dev::SERVER_NAME).expect("connect");
    let conn = connecting.await.expect("handshake");
    let (mut send, recv) = conn.open_bi().await.expect("control stream");
    send.write_all(&bytes(messages)).await.expect("send");
    (conn, send, recv)
}

#[tokio::test]
async fn who_does_not_read_is_disconnected() {
    let node = node(10);
    // One breaks the protocol, one never joins (5 s, then 2 s for the goodbye), one is in the instance.
    let cases = [
        (vec![hello(), hello()], 1, 2),
        (vec![hello()], 1, 7),
        (vec![hello(), JOIN], 2, 10),
    ];
    let start = Instant::now();
    let mut clients = Vec::new();
    for (messages, code, seconds) in cases {
        clients.push((deaf(&node, &messages).await, code, seconds));
    }
    for ((conn, ..), code, seconds) in clients {
        let closed = timeout(Duration::from_secs(20), conn.closed()).await;
        let after = start.elapsed().as_secs_f32();
        println!("{closed:?} after {after} s, expected {seconds} s");
        let Ok(quinn::ConnectionError::ApplicationClosed(why)) = closed else {
            panic!("not closed by the node: {closed:?}");
        };
        assert_eq!(why.error_code, quinn::VarInt::from_u32(code));
        assert!(after < seconds as f32 + 3.0, "{after} s for {seconds} s");
    }
}

#[tokio::test]
async fn a_seat_is_free_once_its_player_is_thrown_out_even_if_it_does_not_read() {
    let node = node(1);
    let (_conn, mut send, _recv) = deaf(&node, &[hello(), JOIN]).await;
    let until = async |players: usize| {
        let there = timeout(WAIT, async {
            while node.manager.instances()[0].players != players {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        there.await.unwrap_or_else(|_| panic!("not {players} players"));
    };
    until(1).await;
    // A second join breaks the protocol.
    send.write_all(&bytes(&[JOIN])).await.expect("send");
    until(0).await;
    let mut c = Client::connect(&node).await;
    c.send(hello()).await;
    c.expect(ServerControl::Welcome { version: VERSION }).await;
    let start = Instant::now();
    loop {
        c.send(JOIN).await;
        match c.next().await {
            Some(ServerControl::Joined { .. }) => break,
            answer => assert!(start.elapsed() < WAIT, "{answer:?}"),
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn sharing(connections_per_address: usize) -> Node {
    limited(Limits {
        connections_per_address,
        ..Limits::default()
    })
}

async fn dial(node: &Node) -> Result<Client, quinn::ConnectionError> {
    Client::try_connect(node, node.addr, quinn::TransportConfig::default()).await
}

#[tokio::test]
async fn one_address_gets_only_its_share_of_connections() {
    let node = sharing(3);
    let mut inside = Vec::new();
    for _ in 0..3 {
        inside.push(Client::join(&node).await.0);
    }
    match dial(&node).await.err() {
        Some(quinn::ConnectionError::ConnectionClosed(why)) => {
            assert_eq!(why.error_code, quinn::TransportErrorCode::CONNECTION_REFUSED);
        }
        other => panic!("not refused: {other:?}"),
    }
    for c in &mut inside {
        c.send(ClientControl::Ping { time: 7 }).await;
        loop {
            match c.next().await {
                Some(ServerControl::Pong { time: 7, .. }) => break,
                Some(_) => continue,
                None => panic!("disconnected"),
            }
        }
    }
    inside.pop().expect("three").conn.close(0u32.into(), b"");
    let start = Instant::now();
    let newcomer = loop {
        match dial(&node).await {
            Ok(c) => break c,
            Err(e) => assert!(start.elapsed() < WAIT, "{e:?}"),
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    newcomer.enter().await;
}

#[tokio::test]
async fn connecting_anew_for_every_join_is_held_back() {
    const MOST: usize = 4;
    let node = sharing(MOST);
    let start = Instant::now();
    let (mut witness, _) = Client::join(&node).await;
    for _ in 0..40 {
        if let Ok(c) = dial(&node).await {
            let (c, _) = c.enter().await;
            c.conn.close(0u32.into(), b"");
        }
    }
    // The witness took one of the burst, and one more came with every second that passed.
    let most = MOST - 1 + start.elapsed().as_secs() as usize;
    let mut joins = 0;
    while let Ok(m) = timeout(Duration::from_millis(500), witness.next()).await {
        assert!(m.is_some(), "disconnected");
        joins += usize::from(matches!(m, Some(ServerControl::PlayerJoined { .. })));
    }
    assert!(joins >= 1 && joins <= most, "{joins} joins, {most} at most");
}

/// Every join is given an id by a Retry, which quinn does not compare with those in use (#366).
#[tokio::test]
async fn no_two_connections_are_given_the_same_id() {
    const IDS: usize = 20_000;
    let node = node(10);
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.expect("socket");
    // An Initial without a token; the node keeps nothing after its Retry, so it is sent again and again.
    let mut packet = [0u8; 1200];
    packet[..6].copy_from_slice(&[0xc0, 0, 0, 0, 1, 8]);
    packet[16..18].copy_from_slice(&(0x4000u16 | (1200 - 18)).to_be_bytes());
    let mut answer = [0u8; 1500];
    let mut ids = HashSet::new();
    let mut unanswered = 0;
    // One at a time: of several equal datagrams that wait, only the first is answered.
    while ids.len() < IDS {
        socket.send_to(&packet, node.addr).await.expect("send");
        let Ok(received) = timeout(Duration::from_millis(50), socket.recv(&mut answer)).await else {
            // Three of four client ids give reserved bits that quinn rejects.
            packet[6] = packet[6].wrapping_add(1);
            unanswered += 1;
            assert!(unanswered < 100, "no answer");
            continue;
        };
        unanswered = 0;
        let len = received.expect("recv");
        assert!(
            len >= 15 && answer[0] & 0xf0 == 0xf0 && answer[5..7] == [0, 8],
            "no Retry"
        );
        let id: [u8; 8] = answer[7..15].try_into().expect("8 bytes");
        assert!(ids.insert(id), "{id:02x?} given twice, after {} ids", ids.len());
    }
}
