//! A node that lies (#249): whatever it announces or says the time is, the client ends the connection and keeps running.

use std::time::{Duration, Instant};

use bevy_ecs::entity::Entity;
use civbb_client::Island;
use civbb_client::extract::{IslandSnapshot, Snapshot};
use civbb_client::frame::Runtime;
use civbb_client::net::things::Things;
use civbb_client::net::{Connect, Event, Link, Network};
use civbb_client::package::Package;
use civbb_client::player::{Player, View};
use civbb_client::toys::Toy;
use civbb_core::math::{Pose, length, sub};
use civbb_protocol::thing::{Adjust, Item, Part, Place, Spot, Thing, ThingId};
use civbb_protocol::{ClientControl, Identity, InstanceId, PlayerId, ServerControl, frame};

/// What the lying node says: its clock at each ping, and what follows a join.
pub(crate) struct Lies {
    pub(crate) clock: fn(usize) -> u64,
    pub(crate) then: Vec<ServerControl>,
}

/// A client's link to a node on `rt` telling `lies`.
pub(crate) fn link(rt: &tokio::runtime::Runtime, lies: Lies) -> Link {
    let _guard = rt.enter();
    let (certificate, config) = civbb_node::dev::server_config(None).expect("a certificate");
    let endpoint = quinn::Endpoint::server(config, "127.0.0.1:0".parse().expect("address")).expect("a socket");
    let addr = endpoint.local_addr().expect("bound");
    rt.spawn(async move {
        let conn = endpoint.accept().await.expect("a client").await.expect("connected");
        let (mut send, mut recv) = conn.accept_bi().await.expect("the control stream");
        let (mut buf, mut pings) = (Vec::new(), 0);
        let mut chunk = [0; 1024];
        while let Ok(Some(n)) = recv.read(&mut chunk).await {
            buf.extend_from_slice(&chunk[..n]);
            while let Some((m, used)) = frame::decode::<ClientControl>(&buf).expect("honest clients") {
                buf.drain(..used);
                let answer = match m {
                    ClientControl::Hello { version, .. } => ServerControl::Welcome { version },
                    ClientControl::Ping { time } => {
                        pings += 1;
                        let server = (lies.clock)(pings);
                        ServerControl::Pong { time, server }
                    }
                    ClientControl::Join { instance, .. } => ServerControl::Joined {
                        instance,
                        you: PlayerId(0),
                    },
                    _ => continue,
                };
                let joined = matches!(answer, ServerControl::Joined { .. });
                let mut bytes = frame::encode(&answer);
                if joined {
                    lies.then.iter().for_each(|m| bytes.extend(frame::encode(m)));
                }
                // Fails once the client has had enough.
                let _ = send.write_all(&bytes).await;
            }
        }
        // The client is gone.
        drop(endpoint);
    });
    Link::connect(Connect {
        addr,
        certificate: certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    })
    .expect("network thread")
}

/// What a client of a node telling `lies` hears, up to the end of the connection.
fn hear(clock: fn(usize) -> u64, then: Vec<ServerControl>) -> Vec<Event> {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let mut link = link(&rt, Lies { clock, then });
    let (start, mut events) = (Instant::now(), Vec::new());
    while !matches!(events.last(), Some(Event::Ended(_))) {
        assert!(start.elapsed() < Duration::from_secs(10), "{} events", events.len());
        match link.poll() {
            Some(e) => events.push(e),
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    events
}

#[test]
fn a_node_that_announces_everyone_there_can_be_ends_the_connection() {
    let joined = |player| ServerControl::PlayerJoined {
        player,
        who: Identity::default(),
        avatar: None,
        pose: None,
    };
    let events = hear(|_| 0, (1..=u16::MAX).map(PlayerId).map(joined).collect());
    let players = events
        .iter()
        .filter(|e| matches!(e, Event::PlayerJoined { .. }))
        .count();
    assert_eq!(players, 512);
    assert_eq!(
        events.last(),
        Some(&Event::Ended("the node announced too many players".into()))
    );
}

#[test]
fn a_node_that_announces_things_without_end_ends_the_connection() {
    let thing = |id| Thing {
        id,
        item: u8::MAX,
        owner: PlayerId(1),
        spot: Spot::Lying(Place { pos: [0; 3], rot: 0 }),
    };
    let one = |id| ServerControl::Things {
        things: vec![thing(id)],
    };
    let events = hear(|_| 0, (0..=u16::MAX).map(ThingId).map(one).collect());
    let things = events.iter().filter(|e| matches!(e, Event::Things(_))).count();
    assert!((64..=128).contains(&things), "{things}");
    assert_eq!(
        events.last(),
        Some(&Event::Ended("the node announced too many things".into()))
    );
}

#[test]
fn a_node_whose_clock_cannot_be_ends_the_connection() {
    let ended = Some(Event::Ended("the node sent an impossible time".into()));
    // Before the join, and after it.
    for (clock, joins) in [
        ((|_| 1 << 63) as fn(usize) -> u64, false),
        (|n| if n < 2 { 0 } else { u64::MAX }, true),
    ] {
        let events = hear(clock, Vec::new());
        assert_eq!(events.last(), ended.as_ref());
        assert_eq!(events.contains(&Event::Joined { you: PlayerId(0) }), joins);
    }
}

/// Whatever a node dresses this player in (ADR 0225), it stays near the body and out of its view, and what somebody wears who
/// isn't there is not shown.
#[test]
fn a_node_that_dresses_the_player_does_not_blind_it() {
    let most = |n| Adjust {
        shift: [n; 3],
        turn: [n; 3],
        size: n,
    };
    let me = PlayerId(0);
    let worn = |id, item, by, part, adjust| Thing {
        id: ThingId(id),
        item,
        owner: PlayerId(9),
        spot: Spot::Worn { by, part, adjust },
    };
    // Two on one head, items there are not, and somebody nobody knows.
    let things = vec![
        worn(0, 0, me, Part::Head, most(i8::MAX)),
        worn(1, 0, me, Part::Head, most(i8::MIN)),
        worn(2, u8::MAX, me, Part::Face, most(i8::MAX)),
        worn(3, 0, me, Part::Back, most(i8::MIN)),
        worn(4, 0, me, Part::LeftHand, most(i8::MAX)),
        worn(5, 0, PlayerId(9), Part::Head, most(0)),
    ];
    let item = Item {
        package: [1; 32],
        name: "Hat".into(),
    };
    let then = vec![
        ServerControl::Items {
            host: false,
            items: vec![item],
        },
        ServerControl::Things { things },
    ];
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.add_network(link(&rt, Lies { clock: |_| 0, then }));
    runtime.add_toys(None);
    let avatar = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let e = runtime.spawn_package(&avatar, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<Player>().view = View::First;
    runtime.extract_to_snapshot();
    // What the player's view shows of each toy, by its thing.
    let shown = |runtime: &mut Runtime| {
        let mut q = runtime.world.query::<(Entity, &Toy)>();
        let toys: Vec<_> = q.iter(&runtime.world).map(|(e, t)| (e.to_bits(), t.0.0)).collect();
        let snapshot = runtime.world.resource::<Snapshot>();
        let drawn = |i: &&IslandSnapshot| i.joints.iter().any(Option::is_some);
        let thing = |i: &IslandSnapshot| toys.iter().find(|t| t.0 == i.key).map(|t| t.1);
        snapshot
            .islands
            .iter()
            .filter(drawn)
            .filter_map(thing)
            .collect::<Vec<_>>()
    };
    // One frame, after which no toy on head or face is drawn.
    let step = |runtime: &mut Runtime| {
        runtime.step(0.01);
        let drawn = shown(runtime);
        assert!(drawn.iter().all(|&t| t > 2), "{drawn:?}");
        drawn
    };
    let count = |runtime: &mut Runtime| runtime.world.query::<&Toy>().iter(&runtime.world).count();
    let start = Instant::now();
    while count(&mut runtime) < 5 {
        let things: &Things = &runtime.world.resource::<Network>().things;
        assert!(start.elapsed() < Duration::from_secs(10), "{things:?}");
        std::thread::sleep(Duration::from_millis(2));
        step(&mut runtime);
    }
    // A toy gets its hiding in the frame after the one that spawned it.
    let drawn = step(&mut runtime);
    assert!(drawn.contains(&3) && drawn.contains(&4), "{drawn:?}");
    let mut q = runtime.world.query::<(&Toy, &Island)>();
    let mut toys: Vec<_> = q
        .iter(&runtime.world)
        .map(|(t, i)| (t.0.0, i.origin, i.hide_all))
        .collect();
    toys.sort_by_key(|t| t.0);
    assert_eq!(toys.iter().map(|t| t.0).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
    let body = runtime.world.get::<Island>(e).expect("the player");
    for ((_, at, hidden), part) in toys
        .iter()
        .zip([Part::Head, Part::Head, Part::Face, Part::Back, Part::LeftHand])
    {
        let part_at = body.part(part);
        // As wide as the part, twice at most, and off it by half of that along each axis.
        let away = length(sub(at.pos, part_at.pos)) / part_at.scale;
        assert!(away < 1.0, "{part:?}: {away} widths off, {at:?} on {part_at:?}");
        assert!(
            (0.0..=2.0).contains(&(0.1 * at.scale / part_at.scale)),
            "{part:?}: {at:?}"
        );
        assert_eq!(*hidden, matches!(part, Part::Head | Part::Face), "{part:?}");
    }
}
