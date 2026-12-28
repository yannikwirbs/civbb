//! Two accounts of which one has blocked the other get nothing of each other from a node, and everybody else gets everything
//! (#324, ADR 0245): no join, pose, voice or thing, from when the node is told until the block ends.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::time::Duration;

use civbb_node::admin::Ready;
use civbb_node::{Config, Node};
use civbb_protocol::grab::Request as GrabRequest;
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::thing::{Grip, Hand, Part, Request, Spot, ThingId};
use civbb_protocol::token::{Claims, LIFE, SigningKey};
use civbb_protocol::{
    AccountId, AvatarId, ClientControl, ClientDatagram, Identity, InstanceId, Message, NodeId, PlayerId, SeatKey,
    ServerControl, ServerDatagram, hex,
};
use tokio::time::timeout;

use crate::client::{Client, WAIT, key};
use crate::grabs::{ask as ask_hand, bone, grab, grabbed, let_go};
use crate::seats::{frail, lost};
use crate::things::{GRIP, ask, held, items, place, stands, thing};
use crate::tokens::{api, ask as join, ask_as, host, hub, node};
use crate::voice::{Someone, talk};

pub const ANNA: AccountId = AccountId([0xa; 16]);
pub const BEN: AccountId = AccountId([0xb; 16]);
pub const CEM: AccountId = AccountId([0xc; 16]);
const DEE: AccountId = AccountId([0xd; 16]);

/// Tells the node whom `account` has blocked.
pub async fn block(
    api: &impl AsyncFn(&'static str, &str, String) -> (u16, String),
    account: AccountId,
    changes: u64,
    blocked: &[AccountId],
) {
    let accounts: Vec<_> = blocked.iter().map(|a| hex::encode(&a.0)).collect();
    let body = format!(r#"{{"changes":{changes},"accounts":{accounts:?}}}"#);
    let path = format!("/accounts/{}/blocks", hex::encode(&account.0));
    assert_eq!(api("PUT", &path, body).await, (204, String::new()));
}

pub async fn open(
    node: &Node,
    hub: &SigningKey,
    api: &impl AsyncFn(&'static str, &str, String) -> (u16, String),
) -> Ready {
    let (status, answer) = api("PUT", "/instances/5", host(node, hub)).await;
    assert_eq!(status, 200, "{answer}");
    serde_json::from_str(&answer).expect("JSON")
}

pub fn enter(node: &Node, at: &Ready, account: AccountId, key: SeatKey) -> ClientControl {
    static ID: AtomicU8 = AtomicU8::new(1);
    let claims = Claims {
        node: NodeId::of(&node.certificate),
        run: at.run,
        instance: InstanceId(5),
        account,
        id: [ID.fetch_add(1, Relaxed); 16],
        expires: at.clock + LIFE.as_micros() as u64,
    };
    ClientControl::Enter {
        token: claims.sign(&hub()),
        key,
    }
}

/// Who was answered with a seat, standing `x` metres along.
pub async fn inside((c, answer): (Client, ServerControl), x: f32) -> Someone {
    let ServerControl::Joined { you: id, .. } = answer else {
        panic!("{answer:?}");
    };
    let mut s = Someone {
        c,
        id,
        poses: pose::Sender::default(),
    };
    s.go(x).await;
    s
}

/// Everything `c` is told until 300 ms pass without anything.
pub async fn told(c: &mut Client) -> Vec<ServerControl> {
    let mut all = Vec::new();
    while let Ok(Some(m)) = timeout(Duration::from_millis(300), c.next()).await {
        all.push(m);
    }
    all
}

async fn told_nothing(c: &mut Client) {
    assert_eq!(told(c).await, []);
}

/// Who `c` is told of as joined, of what it is told until it is quiet.
async fn joined(c: &mut Client) -> BTreeSet<PlayerId> {
    let all = told(c).await;
    let joined = all.iter().map(|m| match m {
        ServerControl::PlayerJoined { player, .. } => *player,
        other => panic!("{other:?}"),
    });
    joined.collect()
}

fn at(x: f32) -> Pose {
    Pose {
        root: Pose::root_from_metres([x, 0.0, 0.0]),
        ..Pose::default()
    }
}

/// All move and talk; whose poses and whose voices each of them gets then.
async fn flow(all: &mut [&mut Someone]) -> Vec<[BTreeSet<PlayerId>; 2]> {
    for s in all.iter() {
        s.received().await;
    }
    static STEP: AtomicU8 = AtomicU8::new(0);
    let step = f32::from(STEP.fetch_add(1, Relaxed)) * 0.01;
    for (i, s) in all.iter_mut().enumerate() {
        let update = s.poses.update(&at(i as f32 + step));
        s.c.pose(update);
    }
    talk(all.iter().map(|s| &**s), 0..10);
    for (i, s) in all.iter_mut().enumerate() {
        let update = s.poses.update(&at(i as f32 + step + 0.005));
        s.c.pose(update);
    }
    let mut got = Vec::new();
    for s in all.iter() {
        let [mut poses, mut voices] = [BTreeSet::new(), BTreeSet::new()];
        for m in s.received().await {
            match m {
                ServerDatagram::Pose { player, .. } => poses.insert(player),
                ServerDatagram::Voice { player, .. } => voices.insert(player),
                _ => false,
            };
        }
        got.push([poses, voices]);
    }
    got
}

fn both(ids: &[PlayerId]) -> [BTreeSet<PlayerId>; 2] {
    let ids: BTreeSet<_> = ids.iter().copied().collect();
    [ids.clone(), ids]
}

#[tokio::test(flavor = "multi_thread")]
async fn who_is_blocked_and_who_blocked_get_nothing_of_each_other() {
    for order in [[ANNA, BEN], [BEN, ANNA]] {
        let (hub, node) = (hub(), node(Some(&hub())));
        let api = api(&node).await;
        let ready = open(&node, &hub, &api).await;
        block(&api, BEN, 1, &[ANNA]).await;
        let mut first = inside(join(&node, enter(&node, &ready, order[0], key())).await, 0.0).await;
        let mut second = inside(join(&node, enter(&node, &ready, order[1], key())).await, 1.0).await;
        let mut cem = inside(join(&node, enter(&node, &ready, CEM, key())).await, 2.0).await;
        assert_eq!(joined(&mut first.c).await, BTreeSet::from([cem.id]));
        assert_eq!(joined(&mut second.c).await, BTreeSet::from([cem.id]));
        assert_eq!(joined(&mut cem.c).await, BTreeSet::from([first.id, second.id]));

        let avatar = AvatarId([7; 32]);
        first.c.send(ClientControl::Avatar { avatar }).await;
        let player = first.id;
        cem.c.expect(ServerControl::Avatar { player, avatar }).await;
        told_nothing(&mut second.c).await;

        let got = flow(&mut [&mut first, &mut second, &mut cem]).await;
        assert_eq!(got, [both(&[cem.id]), both(&[cem.id]), both(&[first.id, second.id])]);

        first.c.send(ClientControl::Leave).await;
        cem.c.expect(ServerControl::PlayerLeft { player }).await;
        told_nothing(&mut second.c).await;
    }
}

/// The pose that `c` is told `player` has, as it joins, into `rx`.
async fn meets(c: &mut Client, rx: &mut pose::Receiver, player: PlayerId, who: AccountId, wears: Option<AvatarId>) {
    match c.next().await {
        Some(ServerControl::PlayerJoined {
            player: p,
            who: identity,
            avatar,
            pose: Some((_, update)),
        }) => {
            assert_eq!((p, identity, avatar), (player, Identity(who.0), wears));
            assert!(rx.receive(&update).is_some());
        }
        other => panic!("expected a player, got {other:?}"),
    }
}

/// Reads what `c` is sent of `player` until it has `want`, and says so as a client does; every update builds on what it has.
async fn sees(c: &Client, rx: &mut pose::Receiver, player: PlayerId, want: &Pose) {
    let read = timeout(WAIT, async {
        while rx.newest() != Some(want) {
            let d = c.conn.read_datagram().await.expect("connected");
            if let Ok(ServerDatagram::Pose { player: p, update, .. }) = ServerDatagram::decode(&d)
                && p == player
            {
                assert!(rx.receive(&update).is_some(), "built on what it has thrown away");
                let acks = vec![(player, update.seq)];
                c.conn
                    .send_datagram(ClientDatagram::Ack { acks }.encode().into())
                    .expect("datagram");
            }
        }
    });
    read.await.expect("the pose in time");
}

/// `s` moves twice and `other` gets both, saying so.
async fn settle(s: &mut Someone, other: &Someone, x: f32) {
    let mut rx = pose::Receiver::default();
    for x in [x, x + 0.01] {
        s.go(x).await;
        sees(&other.c, &mut rx, s.id, &at(x)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_during_a_stay_and_its_end() {
    let (hub, node) = (hub(), node(Some(&hub())));
    let api = api(&node).await;
    let ready = open(&node, &hub, &api).await;
    let mut anna = inside(join(&node, enter(&node, &ready, ANNA, key())).await, 0.0).await;
    let mut ben = inside(join(&node, enter(&node, &ready, BEN, key())).await, 1.0).await;
    let mut cem = inside(join(&node, enter(&node, &ready, CEM, key())).await, 2.0).await;
    let avatar = AvatarId([7; 32]);
    ben.c.send(ClientControl::Avatar { avatar }).await;
    for s in [&mut anna, &mut ben, &mut cem] {
        told(&mut s.c).await;
    }
    let ids = [anna.id, ben.id, cem.id];
    let all = [
        both(&[ids[1], ids[2]]),
        both(&[ids[0], ids[2]]),
        both(&[ids[0], ids[1]]),
    ];
    assert_eq!(flow(&mut [&mut anna, &mut ben, &mut cem]).await, all);
    // Both have said what they got of the other, so the node sends what builds on that.
    settle(&mut ben, &anna, 1.1).await;
    settle(&mut anna, &ben, 0.1).await;

    block(&api, BEN, 2, &[ANNA]).await;
    anna.c.expect(ServerControl::PlayerLeft { player: ben.id }).await;
    ben.c.expect(ServerControl::PlayerLeft { player: anna.id }).await;
    let apart = [both(&[ids[2]]), both(&[ids[2]]), both(&[ids[0], ids[1]])];
    assert_eq!(flow(&mut [&mut anna, &mut ben, &mut cem]).await, apart);
    // What the hub said earlier and arrives later, and the same once more.
    block(&api, BEN, 1, &[]).await;
    block(&api, BEN, 2, &[]).await;
    for s in [&mut anna, &mut ben, &mut cem] {
        told_nothing(&mut s.c).await;
    }

    ben.go(1.5).await;
    block(&api, BEN, 3, &[]).await;
    let [mut of_ben, mut of_anna] = [pose::Receiver::default(), pose::Receiver::default()];
    meets(&mut anna.c, &mut of_ben, ben.id, BEN, Some(avatar)).await;
    meets(&mut ben.c, &mut of_anna, anna.id, ANNA, None).await;
    assert_eq!(of_ben.newest(), Some(&at(1.5)));
    told_nothing(&mut cem.c).await;
    ben.go(1.6).await;
    sees(&anna.c, &mut of_ben, ben.id, &at(1.6)).await;
    anna.go(0.6).await;
    sees(&ben.c, &mut of_anna, anna.id, &at(0.6)).await;
    assert_eq!(flow(&mut [&mut anna, &mut ben, &mut cem]).await, all);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_holds_over_a_lost_line_and_for_who_comes_with_a_token() {
    let (hub, node) = (hub(), node(Some(&hub())));
    let api = api(&node).await;
    // Before the instance is there.
    block(&api, BEN, 1, &[ANNA]).await;
    let ready = open(&node, &hub, &api).await;
    let mut ben = inside(join(&node, enter(&node, &ready, BEN, key())).await, 1.0).await;
    let mut cem = inside(join(&node, enter(&node, &ready, CEM, key())).await, 2.0).await;
    let secret = key();
    let asked = enter(&node, &ready, ANNA, secret);
    let anna = inside(ask_as(frail(&node, secret).await, asked).await, 0.0).await;
    lost(&anna.c).await;
    let back = ClientControl::Join {
        instance: InstanceId(5),
        key: secret,
    };
    let asked = back.clone();
    let mut there = inside(ask_as(frail(&node, secret).await, asked).await, 0.0).await;
    assert_eq!(there.id, anna.id);
    assert_eq!(told(&mut there.c).await.len(), 1, "Cem and nobody else");
    assert_eq!(joined(&mut ben.c).await, BTreeSet::from([cem.id]));
    told(&mut cem.c).await;

    // A block that begins while her line is lost, and the end of one.
    lost(&there.c).await;
    block(&api, CEM, 1, &[ANNA]).await;
    cem.c.expect(ServerControl::PlayerLeft { player: anna.id }).await;
    block(&api, BEN, 2, &[]).await;
    let player = anna.id;
    let met =
        |m: Option<ServerControl>| matches!(m, Some(ServerControl::PlayerJoined { player: p, .. }) if p == player);
    assert!(met(ben.c.next().await));
    let mut there = inside(join(&node, back).await, 0.0).await;
    assert_eq!(joined(&mut there.c).await, BTreeSet::from([ben.id]));
    told_nothing(&mut cem.c).await;
    let ids = [there.id, ben.id, cem.id];
    let got = flow(&mut [&mut there, &mut ben, &mut cem]).await;
    let want = [both(&[ids[1]]), both(&[ids[0], ids[2]]), both(&[ids[1]])];
    assert_eq!(got, want);
}

async fn gone(c: &mut Client, things: &[ThingId]) {
    let things = things.to_vec();
    c.expect(ServerControl::ThingsGone { things }).await;
}

/// Waits until the node has seen all that `c` asked for, which must have brought it nothing: the answer about a thing that
/// isn't there.
async fn seen(c: &mut Client) {
    let none = ThingId(7777);
    ask(c, Request::PutAway { thing: none }).await;
    gone(c, &[none]).await;
}

/// Spawns a thing; `all` are told of it.
async fn spawns(all: &mut [&mut Someone], who: usize) -> ThingId {
    let (item, place) = (0, place(1.0));
    ask(&mut all[who].c, Request::Spawn { item, place }).await;
    let mut id = None;
    for s in all {
        id = Some(thing(&mut s.c).await.id);
    }
    id.expect("somebody to tell")
}

async fn does(all: &mut [&mut Someone], who: usize, request: Request) -> Spot {
    ask(&mut all[who].c, request).await;
    let mut spot = None;
    for s in all {
        spot = Some(thing(&mut s.c).await.spot);
    }
    spot.expect("somebody to tell")
}

#[tokio::test(flavor = "multi_thread")]
async fn things_of_who_is_apart_are_not_there() {
    let hub = hub();
    let node = Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        items: items(1),
        hub: Some(hub.verifying_key()),
        ..Config::default()
    })
    .expect("node starts");
    let api = api(&node).await;
    let ready = open(&node, &hub, &api).await;
    let mut anna = inside(join(&node, enter(&node, &ready, ANNA, key())).await, 0.0).await;
    let mut ben = inside(join(&node, enter(&node, &ready, BEN, key())).await, 1.0).await;
    let mut cem = inside(join(&node, enter(&node, &ready, CEM, key())).await, 2.0).await;
    for (s, x) in [(&mut anna, 0.0), (&mut ben, 1.0), (&mut cem, 2.0)] {
        stands(&s.c, x).await;
        told(&mut s.c).await;
    }
    let left = Grip {
        hand: Hand::Left,
        ..GRIP
    };
    // Anna holds one, wears one and left one lying; Ben holds one and waits for hers; he lets her dress him.
    let mut all = [&mut anna, &mut ben, &mut cem];
    let in_hand = spawns(&mut all, 0).await;
    let take = |thing, grip| Request::Take { thing, grip };
    does(&mut all, 0, take(in_hand, GRIP)).await;
    let on_head = spawns(&mut all, 0).await;
    does(&mut all, 0, take(on_head, left)).await;
    let wear = Request::Wear {
        thing: on_head,
        part: Part::Head,
        adjust: Default::default(),
    };
    does(&mut all, 0, wear).await;
    let lying = spawns(&mut all, 0).await;
    let bens = spawns(&mut all, 1).await;
    does(&mut all, 1, take(bens, GRIP)).await;
    does(&mut all, 1, take(in_hand, left)).await;
    let (a, b) = (anna.id, ben.id);
    let may = Request::MayDress { who: a, may: true };
    ask(&mut ben.c, may).await;
    for s in [&mut anna, &mut ben] {
        told(&mut s.c).await;
    }

    block(&api, BEN, 1, &[ANNA]).await;
    gone(&mut anna.c, &[bens]).await;
    anna.c.expect(ServerControl::PlayerLeft { player: b }).await;
    gone(&mut ben.c, &[in_hand, on_head, lying]).await;
    ben.c.expect(ServerControl::PlayerLeft { player: a }).await;
    // He waits for it no more; to him it is still not there.
    for c in [&mut anna.c, &mut cem.c] {
        assert_eq!(thing(c).await.spot, held(a, None));
    }
    gone(&mut ben.c, &[in_hand]).await;

    for request in [take(lying, left), Request::PutAway { thing: lying }] {
        ask(&mut ben.c, request).await;
        gone(&mut ben.c, &[lying]).await;
    }
    for c in [&mut anna.c, &mut cem.c] {
        seen(c).await;
    }
    // In Cem's hands he sees it, and lying there it is gone for him again.
    let mut all = [&mut anna, &mut ben, &mut cem];
    assert_eq!(does(&mut all, 2, take(lying, GRIP)).await, held(all[2].id, None));
    let down = Request::PutDown {
        thing: lying,
        place: place(2.0),
    };
    ask(&mut cem.c, down).await;
    for c in [&mut anna.c, &mut cem.c] {
        assert_eq!(thing(c).await.spot, Spot::Lying(place(2.0)));
    }
    gone(&mut ben.c, &[lying]).await;

    // Asking to dress him does nothing, and what he let her do has ended.
    ask(&mut anna.c, Request::AskToDress { who: b }).await;
    seen(&mut anna.c).await;
    ask(&mut ben.c, Request::MayDress { who: a, may: true }).await;
    seen(&mut ben.c).await;
    let dress = Request::Dress {
        thing: in_hand,
        who: b,
        part: Part::Head,
    };
    ask(&mut anna.c, dress).await;
    assert_eq!(thing(&mut anna.c).await.spot, held(a, None));
    told_nothing(&mut ben.c).await;

    block(&api, BEN, 2, &[]).await;
    for (c, other) in [(&mut anna.c, b), (&mut ben.c, a)] {
        let m = c.next().await;
        assert!(
            matches!(m, Some(ServerControl::PlayerJoined { player, .. }) if player == other),
            "{m:?}"
        );
    }
    assert_eq!(thing(&mut anna.c).await.id, bens);
    let back: Vec<_> = crate::things::things(&mut ben.c).await.iter().map(|t| t.id).collect();
    assert_eq!(back, [in_hand, on_head, lying]);
    ask(&mut anna.c, dress).await;
    assert_eq!(thing(&mut anna.c).await.spot, held(a, None));
    ask(&mut anna.c, Request::AskToDress { who: b }).await;
    let dressing = |who, asks| ServerControl::Dressing {
        who,
        asks,
        lets: false,
        may: false,
    };
    anna.c.expect(dressing(b, false)).await;
    ben.c.expect(dressing(a, true)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_with_something_that_is_no_account_is_refused() {
    let node = node(Some(&hub()));
    let api = api(&node).await;
    let anna = "0a".repeat(16);
    for (account, blocked) in [("0a", anna.as_str()), (anna.as_str(), "0a")] {
        let body = format!(r#"{{"changes":1,"accounts":["{blocked}"]}}"#);
        let answer = api("PUT", &format!("/accounts/{account}/blocks"), body).await;
        assert_eq!(answer, (400, "account".into()));
    }
}

/// What each of `all` is told until it is quiet is `want`.
async fn each_told(all: &mut [&mut Someone], want: &[ServerControl]) {
    for s in all {
        assert_eq!(told(&mut s.c).await, want, "player {:?}", s.id);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn holds_of_who_is_apart_are_not_there() {
    let (hub, node) = (hub(), node(Some(&hub())));
    let api = api(&node).await;
    let ready = open(&node, &hub, &api).await;
    block(&api, DEE, 1, &[ANNA]).await;
    let mut anna = inside(join(&node, enter(&node, &ready, ANNA, key())).await, 0.0).await;
    let mut ben = inside(join(&node, enter(&node, &ready, BEN, key())).await, 0.5).await;
    let mut cem = inside(join(&node, enter(&node, &ready, CEM, key())).await, 1.0).await;
    for s in [&mut anna, &mut ben, &mut cem] {
        told(&mut s.c).await;
    }
    let (a, b, c) = (anna.id, ben.id, cem.id);
    let (l, r) = (Hand::Left, Hand::Right);
    let cem_holds_anna = grabbed(c, l, bone(a, 0));
    let ben_holds_cem = grabbed(b, l, bone(c, 0));
    for (s, hold) in [(&mut anna, bone(b, 0)), (&mut cem, bone(a, 0)), (&mut ben, bone(c, 0))] {
        grab(&mut s.c, l, hold).await;
    }
    for s in [&mut anna, &mut ben, &mut cem] {
        assert_eq!(told(&mut s.c).await.len(), 3);
    }

    // Who comes in apart from Anna hears of the one hold that she has no part in.
    let mut dee = inside(join(&node, enter(&node, &ready, DEE, key())).await, 1.5).await;
    let snapshot = told(&mut dee.c).await;
    assert_eq!(snapshot.len(), 3, "{snapshot:?}");
    assert_eq!(snapshot[2], ben_holds_cem);
    for s in [&mut anna, &mut ben, &mut cem] {
        told(&mut s.c).await;
    }
    let d = dee.id;

    // A hand that goes from what Dee sees to what it doesn't is open, for all Dee knows.
    grab(&mut ben.c, l, bone(a, 1)).await;
    each_told(&mut [&mut anna, &mut ben, &mut cem], &[grabbed(b, l, bone(a, 1))]).await;
    each_told(&mut [&mut dee], &[let_go(b, l, false)]).await;
    grab(&mut ben.c, l, bone(c, 0)).await;
    each_told(
        &mut [&mut anna, &mut ben, &mut cem, &mut dee],
        std::slice::from_ref(&ben_holds_cem),
    )
    .await;
    grab(&mut dee.c, l, bone(a, 2)).await;
    each_told(&mut [&mut dee], &[let_go(d, l, false)]).await;
    grab(&mut ben.c, r, bone(a, 1)).await;
    each_told(&mut [&mut anna, &mut ben, &mut cem], &[grabbed(b, r, bone(a, 1))]).await;
    each_told(&mut [&mut dee], &[]).await;

    block(&api, BEN, 1, &[ANNA]).await;
    let ended = [let_go(a, l, false), let_go(b, r, false)];
    let [left_a, left_b] = [a, b].map(|player| ServerControl::PlayerLeft { player });
    each_told(&mut [&mut anna], &[ended[0].clone(), ended[1].clone(), left_b]).await;
    each_told(&mut [&mut ben], &[ended[0].clone(), ended[1].clone(), left_a]).await;
    each_told(&mut [&mut cem], &ended).await;
    each_told(&mut [&mut dee], &[]).await;
    ask_hand(&mut ben.c, GrabRequest::ShakeOff { by: c, hand: l }).await;
    each_told(&mut [&mut anna, &mut ben, &mut cem, &mut dee], &[]).await;

    block(&api, BEN, 2, &[]).await;
    for (s, other, hold) in [(&mut anna, b, &ben_holds_cem), (&mut ben, a, &cem_holds_anna)] {
        let got = told(&mut s.c).await;
        let joins = matches!(got.first(), Some(ServerControl::PlayerJoined { player, .. }) if *player == other);
        assert!(joins && got.len() == 2 && got[1] == *hold, "{got:?}");
    }
    each_told(&mut [&mut cem, &mut dee], &[]).await;
}
