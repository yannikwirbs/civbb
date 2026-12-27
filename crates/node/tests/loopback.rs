//! A node on loopback with test clients: joins and leaves announced, poses relayed, refusals for wrong versions,
//! unknown instances, full instances and out-of-order messages.

use std::time::Duration;

use civbb_node::manager::Limits;
use civbb_node::{Config, Node};
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::{
    AvatarId, ClientControl, ClientDatagram, InstanceId, Message, PlayerId, Refusal, ServerControl, ServerDatagram,
    VERSION,
};
use tokio::time::timeout;

use crate::client::{Client, WAIT, send_until_acked};

fn node(max_players: usize) -> Node {
    Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        max_players,
        flight: false,
        // They all come from this address, up to 60 of them.
        limits: Limits {
            connections_per_address: 80,
            ..Limits::default()
        },
        ..Config::default()
    })
    .expect("node starts")
}

#[tokio::test]
async fn two_clients_see_each_other_join_relay_and_leave() {
    let node = node(80);
    let (mut a, pa) = Client::join(&node).await;
    let (mut b, pb) = Client::join(&node).await;
    assert_ne!(pa, pb);
    b.expect(joined(&a, pa)).await;
    a.expect(joined(&b, pb)).await;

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
        a.pose(update);
        tokio::time::sleep(Duration::from_millis(5)).await;
        while let Ok(Ok(d)) = timeout(Duration::from_millis(1), a.conn.read_datagram()).await {
            match ServerDatagram::decode(&d).expect("valid datagram") {
                ServerDatagram::Ack { seq } => tx.ack(seq),
                other => panic!("the sender hears only acks, got {other:?}"),
            }
        }
        while let Ok(Ok(d)) = timeout(Duration::from_millis(1), b.conn.read_datagram()).await {
            let ServerDatagram::Pose { player, update, .. } = ServerDatagram::decode(&d).expect("valid datagram")
            else {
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
            a.pose(update);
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
    a.expect(joined(&c, pc)).await;
    c.conn.close(0u32.into(), b"bye");
    a.expect(ServerControl::PlayerLeft { player: pc }).await;
}

/// A live join's announcement: no avatar named yet, no pose.
fn joined(c: &Client, player: PlayerId) -> ServerControl {
    ServerControl::PlayerJoined {
        player,
        who: c.key.identity(),
        avatar: None,
        pose: None,
    }
}

#[tokio::test]
async fn late_joiners_get_avatars_and_poses_and_avatar_changes_reach_everyone() {
    let node = node(80);
    let (mut a, pa) = Client::join(&node).await;
    let (mut b, pb) = Client::join(&node).await;
    b.expect(joined(&a, pa)).await;
    a.expect(joined(&b, pb)).await;
    let (avatar_a, avatar_b) = (AvatarId([1; 32]), AvatarId([2; 32]));
    a.send(ClientControl::Avatar { avatar: avatar_a }).await;
    b.expect(ServerControl::Avatar {
        player: pa,
        avatar: avatar_a,
    })
    .await;
    b.send(ClientControl::Avatar { avatar: avatar_b }).await;
    a.expect(ServerControl::Avatar {
        player: pb,
        avatar: avatar_b,
    })
    .await;

    // Both move: several poses each, the last acknowledged by the node.
    let (mut ta, mut tb) = (pose::Sender::default(), pose::Sender::default());
    let pose_of = |heading: u16, param: u8| Pose {
        heading,
        root: [i32::from(heading), 0, -7],
        params: vec![param],
        ..Pose::default()
    };
    for i in 0..5 {
        send_until_acked(&a, &mut ta, &pose_of(100 + i, 1)).await;
        send_until_acked(&b, &mut tb, &pose_of(200 + i, 2)).await;
    }

    // A third client joins: the snapshot names both players with their avatars and newest poses.
    let (mut c, pc) = Client::join(&node).await;
    let mut seen = Vec::new();
    for _ in 0..2 {
        let Some(ServerControl::PlayerJoined {
            player, avatar, pose, ..
        }) = c.next().await
        else {
            panic!("the snapshot holds a PlayerJoined per player");
        };
        let (time, update) = pose.expect("the snapshot holds the pose");
        assert!(time > 0, "the snapshot pose keeps its time");
        assert_eq!(update.back, 0, "a snapshot pose is a full state");
        let mut rx = pose::Receiver::default();
        let applied = rx.receive(&update).cloned();
        seen.push((player, avatar, applied));
    }
    seen.sort_by_key(|(p, ..)| *p);
    let mut want = vec![
        (pa, Some(avatar_a), Some(pose_of(104, 1))),
        (pb, Some(avatar_b), Some(pose_of(204, 2))),
    ];
    want.sort_by_key(|(p, ..)| *p);
    assert_eq!(seen, want);
    a.expect(joined(&c, pc)).await;
    b.expect(joined(&c, pc)).await;

    // A changes avatar: both others hear it.
    let avatar_a2 = AvatarId([3; 32]);
    a.send(ClientControl::Avatar { avatar: avatar_a2 }).await;
    for other in [&mut b, &mut c] {
        other
            .expect(ServerControl::Avatar {
                player: pa,
                avatar: avatar_a2,
            })
            .await;
    }
}

/// Players 5, 15 and 40 m from a receiver send at 30 Hz: it hears them at 30, 15 and 5 Hz (ADR 0156), and one that
/// comes near at the full rate from then on. A loaded PC sends the poses late and bunched, so the counts are held
/// against the times at which they were sent, not against three seconds.
#[tokio::test(flavor = "multi_thread")]
async fn receivers_hear_senders_at_rates_by_distance() {
    const POSES: u32 = 90;
    let node = node(80);
    let clock = node.clock();
    let (listener, _) = Client::join(&node).await;
    send_until_acked(&listener, &mut pose::Sender::default(), &Pose::default()).await;
    let mut senders = Vec::new();
    for _ in 0..3 {
        let (c, id) = Client::join(&node).await;
        senders.push((c, id, pose::Sender::default()));
    }
    for (round, metres) in [[5.0, 15.0, 40.0], [15.0, 40.0, 5.0]].into_iter().enumerate() {
        let begin = clock.now();
        let mut sent = Vec::new();
        let start = std::time::Instant::now();
        for i in 0..POSES {
            sent.push(clock.now());
            for ((c, _, tx), x) in senders.iter_mut().zip(metres) {
                c.pose(tx.update(&Pose {
                    root: Pose::root_from_metres([x, 0.0, i as f32 * 0.01]),
                    ..Pose::default()
                }));
            }
            // Not Tokio's timer, which is too coarse for 30 Hz on Windows.
            let next = start + Duration::from_secs(1) * (i + 1) / 30;
            std::thread::sleep(next.saturating_duration_since(std::time::Instant::now()));
        }
        // The connection kept what came meanwhile. Per sender: how many poses of this round, and when the last was read.
        let mut heard = std::collections::HashMap::<PlayerId, (usize, u64)>::new();
        while let Ok(Ok(d)) = timeout(Duration::from_millis(500), listener.conn.read_datagram()).await {
            if let Ok(ServerDatagram::Pose { player, time, .. }) = ServerDatagram::decode(&d)
                && u64::from(time) >= begin
            {
                let (count, last) = heard.entry(player).or_default();
                *count += 1;
                *last = clock.now();
            }
        }
        for ((_, id, _), x) in senders.iter().zip(metres) {
            // At the full rate every tick may send.
            let hz = match x {
                5.0 => 60,
                15.0 => 15,
                _ => 5,
            };
            let period = |at: u64| at * hz / 1_000_000;
            let (count, last) = heard[id];
            // Each period in which poses were sent brings one, but for a few that a late thread bunched; and no
            // period brings two, whatever the load.
            let mut periods: Vec<_> = sent.iter().map(|&at| period(at)).collect();
            periods.dedup();
            let want = (periods.len() * 9).div_ceil(10)..=period(last - begin) as usize + 2;
            assert!(want.contains(&count), "round {round}: {count} from {x} m, not {want:?}");
        }
    }
}

/// A certificate handed out by hand stays right over restarts (ADR 0181), and a damaged file is not replaced in silence.
#[tokio::test]
async fn the_certificate_is_kept_in_its_file() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("identity");
    let _ = std::fs::remove_dir_all(&dir);
    let start = |file: &str| {
        Node::start(Config {
            listen: "127.0.0.1:0".parse().expect("address"),
            instances: vec![InstanceId(1)],
            identity: Some(dir.join(file)),
            ..Config::default()
        })
    };
    let first = start("node.pem").expect("starts").certificate.clone();
    let again = start("node.pem").expect("starts");
    assert_eq!(first, again.certificate);
    Client::join(&again).await;
    assert_ne!(first, start("other.pem").expect("starts").certificate);

    std::fs::write(dir.join("node.pem"), "").expect("written");
    let error = start("node.pem").err().expect("no certificate in it").to_string();
    assert!(error.contains("node.pem"), "{error}");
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
        key: c.key,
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
        key: c.key,
    })
    .await;
    c.expect(ServerControl::Refused {
        reason: Refusal::NoInstance,
    })
    .await;
    c.send(ClientControl::Join {
        instance: InstanceId(1),
        key: c.key,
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

/// Whoever is still connected when the node closes hears of nobody's leaving: clients let the others stand still until the
/// node is back (ADR 0190). With this many clients the announcements got through in one run of nine.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_closing_node_announces_no_leaves() {
    for _ in 0..5 {
        let node = node(80);
        let mut clients = Vec::new();
        for _ in 0..60 {
            clients.push(Client::join(&node).await.0);
        }
        node.close();
        for c in &mut clients {
            while let Some(m) = c.next().await {
                assert!(!matches!(m, ServerControl::PlayerLeft { .. }), "{m:?}");
            }
        }
    }
}
