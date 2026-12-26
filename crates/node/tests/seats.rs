//! A player whose line was lost (#267, ADR 0213) stands still for the others and goes on under the same number when its client
//! is back in time; nothing says that it left or joined. Then its seat is free. Nobody else gets the seat, and coming back wins
//! nothing that staying would not have.

use std::time::{Duration, Instant};

use civbb_node::manager::Limits;
use civbb_node::{Config, GRACE, Node};
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::{
    AvatarId, ClientControl, InstanceId, Message, PlayerId, Refusal, SeatKey, ServerControl, ServerDatagram, VERSION,
};
use quinn::{ConnectionError, IdleTimeout, TransportConfig, VarInt};
use tokio::time::timeout;

use crate::client::{Client, WAIT, key, send_until_acked};

/// Silence after which the line of a [`frail`] client is lost, on both sides.
const SILENCE: u32 = 1000;

fn node(players: usize) -> Node {
    Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        limits: Limits {
            players,
            ..Limits::default()
        },
        ..Config::default()
    })
    .expect("node starts")
}

/// A client that stays however long nothing happens.
pub async fn steady(node: &Node) -> (Client, PlayerId) {
    let mut transport = TransportConfig::default();
    transport.keep_alive_interval(Some(Duration::from_millis(500)));
    Client::connect_with(node, node.addr, transport).await.enter().await
}

/// A client whose line is lost once it is silent for [`SILENCE`], with this key.
pub async fn frail(node: &Node, key: SeatKey) -> Client {
    let mut transport = TransportConfig::default();
    transport.max_idle_timeout(Some(IdleTimeout::from(VarInt::from_u32(SILENCE))));
    let mut c = Client::connect_with(node, node.addr, transport).await;
    c.key = key;
    c
}

/// Says nothing until the line is lost.
pub async fn lost(c: &Client) -> Instant {
    let why = timeout(WAIT, c.conn.closed()).await;
    assert!(matches!(why, Ok(ConnectionError::TimedOut)), "{why:?}");
    Instant::now()
}

/// `c` is told nothing for this long.
async fn told_nothing(c: &mut Client, time: Duration) {
    let end = Instant::now() + time;
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        if let Ok(m) = timeout(left.min(Duration::from_secs(1)), c.next()).await {
            panic!("{m:?}");
        }
    }
}

fn at(x: f32, y: f32) -> Pose {
    Pose {
        root: Pose::root_from_metres([x, y, 0.0]),
        ..Pose::default()
    }
}

/// Who `c` is told of next as somebody in the instance.
async fn announced(c: &mut Client) -> (PlayerId, Option<AvatarId>, Option<Pose>) {
    match c.next().await {
        Some(ServerControl::PlayerJoined {
            player, avatar, pose, ..
        }) => {
            let pose = pose.and_then(|(_, update)| pose::Receiver::default().receive(&update).cloned());
            (player, avatar, pose)
        }
        other => panic!("expected a player, got {other:?}"),
    }
}

/// Reads the poses `c` is sent of `player` until it has `want`; whether every one built on those before.
async fn sees(c: &Client, rx: &mut pose::Receiver, player: PlayerId, want: &Pose) -> bool {
    let mut whole = true;
    let read = timeout(WAIT, async {
        while rx.newest() != Some(want) {
            let d = c.conn.read_datagram().await.expect("connected");
            if let Ok(ServerDatagram::Pose { player: p, update, .. }) = ServerDatagram::decode(&d) {
                assert_eq!(p, player);
                whole &= rx.receive(&update).is_some();
            }
        }
    });
    read.await.expect("the pose in time");
    whole
}

#[tokio::test(flavor = "multi_thread")]
async fn who_comes_back_in_time_goes_on_as_the_same_player() {
    // No room for anybody else once the late one is here: coming back takes none.
    let node = node(3);
    let (mut other, a) = steady(&node).await;
    let (mut b, id) = frail(&node, key()).await.enter().await;
    assert_eq!(announced(&mut other).await, (id, None, None));
    assert_eq!(announced(&mut b).await.0, a);
    let avatar = AvatarId([7; 32]);
    b.send(ClientControl::Avatar { avatar }).await;
    other.expect(ServerControl::Avatar { player: id, avatar }).await;
    let mut rx = pose::Receiver::default();
    send_until_acked(&b, &mut pose::Sender::default(), &at(3.0, 0.0)).await;
    assert!(sees(&other, &mut rx, id, &at(3.0, 0.0)).await);

    lost(&b).await;
    told_nothing(&mut other, Duration::from_millis(500)).await;
    // Whoever joins meanwhile finds it where it stands.
    let (mut late, c) = steady(&node).await;
    let there = [announced(&mut late).await, announced(&mut late).await];
    assert_eq!(there, [(a, None, None), (id, Some(avatar), Some(at(3.0, 0.0)))]);
    assert_eq!(announced(&mut other).await.0, c);

    let (mut b, again) = frail(&node, b.key).await.enter().await;
    assert_eq!(again, id);
    // Everybody but itself.
    assert_eq!([announced(&mut b).await.0, announced(&mut b).await.0], [a, c]);
    b.send(ClientControl::Avatar { avatar }).await;
    send_until_acked(&b, &mut pose::Sender::default(), &at(5.0, 0.0)).await;
    assert!(sees(&other, &mut rx, id, &at(5.0, 0.0)).await, "its poses go on");

    // Its client is back before the node has noticed that the line is lost: what the old one still says is for nobody.
    let (mut now, again) = frail(&node, b.key).await.enter().await;
    assert_eq!(again, id);
    let reason = Refusal::Elsewhere;
    b.expect(ServerControl::Refused { reason }).await;
    assert_eq!(b.next().await, None);
    for c in [&mut other, &mut late] {
        told_nothing(c, Duration::from_millis(300)).await;
    }
    now.send(ClientControl::Leave).await;
    other.expect(ServerControl::PlayerLeft { player: id }).await;
    // Who left is gone, whatever its key.
    let (_now, new) = frail(&node, now.key).await.enter().await;
    assert_ne!(new, id);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_seat_is_kept_for_a_while_and_then_free() {
    let node = node(2);
    let (mut other, _) = steady(&node).await;
    let (b, id) = frail(&node, key()).await.enter().await;
    assert_eq!(announced(&mut other).await.0, id);
    let first = lost(&b).await;
    // Back, and lost again: its time counts from then on.
    let (b, again) = frail(&node, b.key).await.enter().await;
    assert_eq!(again, id);
    for _ in 0..4 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        send_until_acked(&b, &mut pose::Sender::default(), &at(0.0, 0.0)).await;
    }
    let second = lost(&b).await;
    assert!(second - first > Duration::from_secs(2));

    let mut stranger = Client::connect(&node).await;
    let build = "test".into();
    let version = VERSION;
    stranger.send(ClientControl::Hello { version, build }).await;
    stranger.expect(ServerControl::Welcome { version }).await;
    let instance = InstanceId(1);
    let ask = ClientControl::Join {
        instance,
        key: stranger.key,
    };
    stranger.send(ask.clone()).await;
    let reason = Refusal::Full;
    stranger.expect(ServerControl::Refused { reason }).await;

    told_nothing(&mut other, GRACE - second.elapsed() - Duration::from_secs(1)).await;
    other.expect(ServerControl::PlayerLeft { player: id }).await;
    let kept = second.elapsed();
    assert!(kept > GRACE - Duration::from_millis(500), "{kept:?}");
    // Its key means nothing any more.
    let (_b, new) = frail(&node, b.key).await.enter().await;
    assert_ne!(new, id);
}

#[tokio::test(flavor = "multi_thread")]
async fn coming_back_takes_a_teleport_at_most() {
    let node = node(2);
    let (b, id) = frail(&node, key()).await.enter().await;
    let place = |x, y| (pose::Sender::default(), at(x, y));
    let (mut tx, pose) = place(0.0, 0.0);
    send_until_acked(&b, &mut tx, &pose).await;
    lost(&b).await;

    // It went up a stair meanwhile, which takes one of three.
    let (b, _) = frail(&node, b.key).await.enter().await;
    let (mut tx, pose) = place(0.0, 9.0);
    send_until_acked(&b, &mut tx, &pose).await;
    assert_eq!((node.dropped().flight, node.dropped().speed), (0, 0));
    b.pose(tx.update(&at(0.0, 10.9)));
    let until = async |count: &dyn Fn() -> u64| {
        let counted = timeout(WAIT, async {
            while count() == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        counted.await.expect("dropped in time");
    };
    until(&|| node.dropped().flight).await;

    // Two more jumps, and another way in brings no new ones.
    for x in [1000.0, 2000.0] {
        send_until_acked(&b, &mut tx, &at(x, 0.0)).await;
    }
    let (c, again) = frail(&node, b.key).await.enter().await;
    assert_eq!(again, id);
    c.pose(pose::Sender::default().update(&at(4000.0, 0.0)));
    until(&|| node.dropped().speed).await;
}
