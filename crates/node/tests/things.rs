//! The toy box over the network (ADR 0217): what one player does with a thing every other is told, who joins late or comes back
//! finds things as they are, who leaves takes its own along, and requests that are out of order, too many or hopeless change
//! nothing. The rules themselves are tested in `src/things.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use civbb_node::manager::Limits;
use civbb_node::{Config, Node};
use civbb_protocol::pose::{self, Goal, Point, Pose};
use civbb_protocol::thing::{
    Adjust, Grip, Hand, Item, MAX_ITEM_NAME, MAX_ITEMS, MAX_THINGS, Part, Place, Request, Spot, Thing, ThingId,
};
use civbb_protocol::{ClientControl, InstanceId, PlayerId, Refusal, ServerControl, VERSION};
use tokio::time::timeout;

use crate::client::{Client, WAIT, key, send_until_acked};
use crate::seats::{frail, lost, steady};

pub fn items(n: usize) -> Vec<Item> {
    let item = |i| Item {
        package: [i as u8; 32],
        name: "x".repeat(MAX_ITEM_NAME),
    };
    (0..n).map(item).collect()
}

pub fn node(n: usize) -> Node {
    Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        items: items(n),
        // One test has 33 clients at this address.
        limits: Limits {
            connections_per_address: 64,
            ..Limits::default()
        },
        ..Config::default()
    })
    .expect("node starts")
}

pub fn place(x: f32) -> Place {
    Place {
        pos: Pose::root_from_metres([x, 0.0, 0.0]),
        rot: 5,
    }
}

pub const GRIP: Grip = Grip {
    hand: Hand::Right,
    offset: Goal {
        pos: Point([10, -20, 30]),
        rot: 6,
    },
};

pub fn held(by: PlayerId, waits: Option<PlayerId>) -> Spot {
    Spot::Held { by, grip: GRIP, waits }
}

pub async fn ask(c: &mut Client, request: Request) {
    c.send(ClientControl::Thing { request }).await;
}

/// The next message about things; players may come and go meanwhile.
pub async fn things(c: &mut Client) -> Vec<Thing> {
    loop {
        match c.next().await {
            Some(ServerControl::Things { things }) => return things,
            Some(ServerControl::PlayerJoined { .. }) => {}
            other => panic!("expected things, got {other:?}"),
        }
    }
}

/// The next message about things, which is about one.
pub async fn thing(c: &mut Client) -> Thing {
    let all = things(c).await;
    assert_eq!(all.len(), 1, "{all:?}");
    all[0]
}

/// Says where `c` stands, at `x`.
pub async fn stands(c: &Client, x: f32) {
    let pose = Pose {
        root: Pose::root_from_metres([x, 0.0, 0.0]),
        ..Pose::default()
    };
    send_until_acked(c, &mut pose::Sender::default(), &pose).await;
}

/// Reads the join snapshot up to the items.
pub async fn snapshot(c: &mut Client, players: usize, n: usize) {
    for _ in 0..players {
        let m = c.next().await;
        assert!(matches!(m, Some(ServerControl::PlayerJoined { .. })), "{m:?}");
    }
    let (host, items) = (true, items(n));
    c.expect(ServerControl::Items { host, items }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thing_goes_from_hand_to_hand_and_all_are_told() {
    let node = node(2);
    let (mut a, pa) = steady(&node).await;
    snapshot(&mut a, 0, 2).await;
    let (mut b, pb) = steady(&node).await;
    snapshot(&mut b, 1, 2).await;
    stands(&a, 0.0).await;
    stands(&b, 1.0).await;

    ask(
        &mut a,
        Request::Spawn {
            item: 1,
            place: place(1.0),
        },
    )
    .await;
    let made = thing(&mut a).await;
    assert_eq!((made.item, made.owner, made.spot), (1, pa, Spot::Lying(place(1.0))));
    assert_eq!(thing(&mut b).await, made);
    let id = made.id;
    // Both reach for it: who was first has it, the other waits.
    let take = Request::Take { thing: id, grip: GRIP };
    ask(&mut b, take).await;
    assert_eq!(thing(&mut a).await.spot, held(pb, None));
    ask(&mut a, take).await;
    for spot in [held(pb, None), held(pb, Some(pa))] {
        assert_eq!(thing(&mut b).await.spot, spot);
    }
    assert_eq!(thing(&mut a).await.spot, held(pb, Some(pa)));

    // Who joins now finds the thing in the hand, after the players; it cannot have it, and only it is told so.
    let (mut c, _) = steady(&node).await;
    snapshot(&mut c, 2, 2).await;
    assert_eq!(thing(&mut c).await.spot, held(pb, Some(pa)));
    stands(&c, 2.0).await;
    ask(&mut c, take).await;
    assert_eq!(thing(&mut c).await.spot, held(pb, Some(pa)));

    let down = Request::PutDown {
        thing: id,
        place: place(3.0),
    };
    ask(&mut b, down).await;
    for c in [&mut a, &mut b, &mut c] {
        assert_eq!(thing(c).await.spot, held(pa, None));
    }
    ask(&mut a, down).await;
    for c in [&mut a, &mut b, &mut c] {
        assert_eq!(thing(c).await.spot, Spot::Lying(place(3.0)));
    }
    ask(
        &mut b,
        Request::Spawn {
            item: 0,
            place: place(1.0),
        },
    )
    .await;
    let other = thing(&mut b).await.id;
    // All of them are on the node's own PC.
    ask(&mut c, Request::Clear).await;
    for c in [&mut a, &mut c] {
        assert_eq!(thing(c).await.id, other);
    }
    for c in [&mut a, &mut b, &mut c] {
        let things = vec![id, other];
        c.expect(ServerControl::ThingsGone { things }).await;
    }
    // One too late learns that it is gone.
    ask(&mut b, take).await;
    b.expect(ServerControl::ThingsGone { things: vec![id] }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn who_is_lost_keeps_what_it_holds_until_it_leaves() {
    let node = node(1);
    let (mut a, pa) = steady(&node).await;
    snapshot(&mut a, 0, 1).await;
    let (mut b, pb) = frail(&node, key()).await.enter().await;
    snapshot(&mut b, 1, 1).await;
    stands(&a, 0.0).await;
    stands(&b, 1.0).await;
    // One of each: B's own in its left hand, A's in its right.
    ask(
        &mut b,
        Request::Spawn {
            item: 0,
            place: place(1.0),
        },
    )
    .await;
    let own = thing(&mut a).await.id;
    ask(
        &mut a,
        Request::Spawn {
            item: 0,
            place: place(1.0),
        },
    )
    .await;
    let lent = thing(&mut a).await.id;
    let left = Grip {
        hand: Hand::Left,
        ..GRIP
    };
    for (thing, grip) in [(own, left), (lent, GRIP)] {
        ask(&mut b, Request::Take { thing, grip }).await;
        assert!(matches!(self::thing(&mut a).await.spot, Spot::Held { by, .. } if by == pb));
    }

    lost(&b).await;
    let (mut b, again) = frail(&node, b.key).await.enter().await;
    assert_eq!(again, pb);
    snapshot(&mut b, 1, 1).await;
    let there: Vec<_> = things(&mut b).await.iter().map(|t| (t.id, t.owner, t.spot)).collect();
    let mine = Spot::Held {
        by: pb,
        grip: left,
        waits: None,
    };
    assert_eq!(there, [(own, pb, mine), (lent, pa, held(pb, None))]);

    // It stands where it stood, so it can go on at once. When it leaves, A gets what it waits for and B's own is gone; that is
    // told before the player is.
    ask(
        &mut a,
        Request::Take {
            thing: lent,
            grip: GRIP,
        },
    )
    .await;
    assert_eq!(thing(&mut a).await.spot, held(pb, Some(pa)));
    b.send(ClientControl::Leave).await;
    a.expect(ServerControl::ThingsGone { things: vec![own] }).await;
    assert_eq!(thing(&mut a).await.spot, held(pa, None));
    a.expect(ServerControl::PlayerLeft { player: pb }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_somebody_wears_is_there_for_who_joins_and_after_a_loss() {
    let node = node(1);
    let (mut a, pa) = frail(&node, key()).await.enter().await;
    snapshot(&mut a, 0, 1).await;
    let (mut b, pb) = steady(&node).await;
    snapshot(&mut b, 1, 1).await;
    stands(&a, 0.0).await;
    stands(&b, 1.0).await;
    let (item, place) = (0, place(1.0));
    ask(&mut a, Request::Spawn { item, place }).await;
    let thing = thing(&mut b).await.id;
    ask(&mut a, Request::Take { thing, grip: GRIP }).await;
    assert_eq!(self::thing(&mut b).await.spot, held(pa, None));
    let (part, adjust) = (
        Part::Head,
        Adjust {
            shift: [0, 127, -128],
            ..Adjust::default()
        },
    );
    // Not by another, and the wearer's own way.
    ask(&mut b, Request::Wear { thing, part, adjust }).await;
    assert_eq!(self::thing(&mut b).await.spot, held(pa, None));
    ask(&mut a, Request::Wear { thing, part, adjust }).await;
    let worn = Spot::Worn { by: pa, part, adjust };
    assert_eq!(self::thing(&mut b).await.spot, worn);

    let (mut c, _) = steady(&node).await;
    snapshot(&mut c, 2, 1).await;
    assert_eq!(self::thing(&mut c).await.spot, worn);
    // A's line breaks: it still wears it, for the others and for itself when it is back, and can take it off.
    lost(&a).await;
    let (mut a, again) = frail(&node, a.key).await.enter().await;
    assert_eq!(again, pa);
    snapshot(&mut a, 2, 1).await;
    assert_eq!(self::thing(&mut a).await.spot, worn);
    ask(&mut a, Request::PutDown { thing, place }).await;
    for c in [&mut a, &mut b, &mut c] {
        assert_eq!(self::thing(c).await.spot, Spot::Lying(place));
    }
    // One that belongs to another lies there when its wearer leaves, before that is told.
    ask(&mut b, Request::Take { thing, grip: GRIP }).await;
    ask(&mut b, Request::Wear { thing, part, adjust }).await;
    while self::thing(&mut c).await.spot != (Spot::Worn { by: pb, part, adjust }) {}
    b.send(ClientControl::Leave).await;
    assert!(matches!(self::thing(&mut c).await.spot, Spot::Lying(_)));
    c.expect(ServerControl::PlayerLeft { player: pb }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_toy_box_reaches_who_joins() {
    let node = node(MAX_ITEMS);
    let mut all = Vec::new();
    for i in 0..MAX_THINGS / 8 {
        let (mut c, _) = Client::join(&node).await;
        snapshot(&mut c, i, MAX_ITEMS).await;
        stands(&c, 0.0).await;
        for _ in 0..8 {
            ask(
                &mut c,
                Request::Spawn {
                    item: 63,
                    place: place(0.0),
                },
            )
            .await;
        }
        all.push(c);
    }
    // The last one is told of its own after what was there.
    let last = all.last_mut().expect("somebody");
    while things(last).await.last().expect("some").id != ThingId(MAX_THINGS as u16 - 1) {}
    let (mut late, _) = Client::join(&node).await;
    snapshot(&mut late, MAX_THINGS / 8, MAX_ITEMS).await;
    assert_eq!(things(&mut late).await.len(), MAX_THINGS);
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_too_early_too_many_or_from_nowhere_change_nothing() {
    let node = node(1);
    let spawn = Request::Spawn {
        item: 0,
        place: place(0.0),
    };
    let mut early = Client::connect(&node).await;
    let (version, build) = (VERSION, "test".into());
    early.send(ClientControl::Hello { version, build }).await;
    early.expect(ServerControl::Welcome { version }).await;
    ask(&mut early, spawn).await;
    let reason = Refusal::Protocol;
    early.expect(ServerControl::Refused { reason }).await;

    let (mut other, _) = Client::join(&node).await;
    snapshot(&mut other, 0, 1).await;
    let (mut c, _) = Client::join(&node).await;
    snapshot(&mut c, 1, 1).await;
    // It has sent no pose.
    ask(&mut c, spawn).await;
    ask(&mut c, Request::Clear).await;
    // Poses are datagrams and can overtake requests: only the answer to one about a thing shows that all before it were seen.
    let none = ThingId(7);
    ask(&mut c, Request::PutAway { thing: none }).await;
    c.expect(ServerControl::ThingsGone { things: vec![none] }).await;
    stands(&c, 0.0).await;
    // Far over the rate: some are done, most are dropped, and it stays connected.
    for _ in 0..200 {
        ask(
            &mut c,
            Request::Spawn {
                item: 0,
                place: place(1e6),
            },
        )
        .await;
    }
    let dropped = timeout(WAIT, async {
        while node.dropped().rate < 150 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    dropped.await.expect("dropped in time");
    // When the rate allows it again, it can do what is right.
    tokio::time::sleep(Duration::from_millis(600)).await;
    ask(&mut c, spawn).await;
    assert_eq!(thing(&mut other).await.id, ThingId(0));
    assert_eq!(thing(&mut c).await.id, ThingId(0));
}

/// Forwards one client's packets to `node` and back, but nothing while `stalled`: then the sockets keep what they have room for, and
/// the rest is lost. Ends when nobody else has `stalled`.
fn line(node: SocketAddr, stalled: &Arc<AtomicBool>) -> SocketAddr {
    let stalled = stalled.clone();
    let line = UdpSocket::bind("127.0.0.1:0").expect("socket");
    let addr = line.local_addr().expect("address");
    let up = UdpSocket::bind("127.0.0.1:0").expect("socket");
    line.set_nonblocking(true).expect("non-blocking");
    up.set_nonblocking(true).expect("non-blocking");
    std::thread::spawn(move || {
        let (mut buf, mut client) = ([0; 2048], None);
        while Arc::strong_count(&stalled) > 1 {
            if !stalled.load(Relaxed) {
                while let Ok((n, from)) = line.recv_from(&mut buf) {
                    client = Some(from);
                    let _ = up.send_to(&buf[..n], node);
                }
                while let Ok((n, _)) = up.recv_from(&mut buf) {
                    let _ = client.map(|to| line.send_to(&buf[..n], to));
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    addr
}

/// Players who change things, each as fast as it may.
const BUSY: usize = 32;
/// What the one who stalls lets the node have under way to it on the control stream: little, so that the node's queue has to do.
const ROOM: u32 = 8 * 1024;

#[tokio::test(flavor = "multi_thread")]
async fn who_stalls_stays_whatever_others_do_with_things() {
    let node = node(1);
    let stalled = Arc::new(AtomicBool::new(false));
    let mut transport = quinn::TransportConfig::default();
    transport
        .stream_receive_window(ROOM.into())
        .keep_alive_interval(Some(Duration::from_secs(1)));
    let slow = Client::connect_with(&node, line(node.addr, &stalled), transport).await;
    let (mut slow, _) = slow.enter().await;
    let mut busy = Vec::new();
    for i in 0..BUSY {
        let (mut c, me) = steady(&node).await;
        stands(&c, 0.0).await;
        let place = place(i as f32 / 10.0);
        ask(&mut c, Request::Spawn { item: 0, place }).await;
        let thing = loop {
            if let Some(ServerControl::Things { things }) = c.next().await
                && let Some(own) = things.iter().find(|t| t.owner == me)
            {
                break own.id;
            }
        };
        busy.push((c, thing));
    }

    stalled.store(true, Relaxed);
    let end = Instant::now() + Duration::from_secs(4);
    let busy = busy.into_iter().map(|(mut c, thing)| {
        tokio::spawn(async move {
            // What it may at once, and from then on whenever the rate allows it again. The last request puts the thing down.
            let mut n = 0;
            loop {
                n += 1;
                ask(&mut c, Request::Take { thing, grip: GRIP }).await;
                let place = place(1.0 + n as f32 / 10.0);
                ask(&mut c, Request::PutDown { thing, place }).await;
                if Instant::now() > end {
                    return (c, thing, Spot::Lying(place));
                }
                if n >= 4 {
                    tokio::time::sleep(Duration::from_millis(520)).await;
                }
            }
        })
    });
    let busy: Vec<_> = busy.collect();
    let (mut players, mut last) = (Vec::new(), BTreeMap::new());
    for b in busy {
        let (c, thing, spot) = b.await.expect("a player");
        players.push(c);
        last.insert(thing, spot);
    }
    assert_eq!(node.dropped().rate, 0);
    stalled.store(false, Relaxed);

    // It is told how things are now, and never of a hand of somebody it doesn't know.
    let (mut there, mut known) = (BTreeSet::new(), BTreeMap::new());
    while known != last {
        match slow.next().await {
            Some(ServerControl::PlayerJoined { player, .. }) => _ = there.insert(player),
            Some(ServerControl::Things { things }) => {
                for t in things {
                    assert!(
                        !matches!(t.spot, Spot::Held { by, .. } if !there.contains(&by)),
                        "{t:?}"
                    );
                    known.insert(t.id, t.spot);
                }
            }
            Some(ServerControl::Items { .. }) => {}
            other => panic!("{other:?}, {:?}", slow.conn.close_reason()),
        }
    }
}
