//! A world's scripts between players over the network (ADR 0298): who is told of owners, states and calls, and when. The
//! table's rules are tested in `src/world.rs`.

use std::time::Duration;

use civbb_protocol::script::{Owner, Request, SOMEBODY, Script, State, To};
use civbb_protocol::{ClientControl, PlayerId, ServerControl};
use tokio::time::timeout;

use crate::apart::{ANNA, BEN, CEM, block, enter, inside, open, told};
use crate::client::{Client, key};
use crate::grabs::{all_told, here, quiet};
use crate::seats::{frail, lost, steady};
use crate::things::node;
use crate::tokens;

const MODULE: [u8; 32] = [1; 32];

async fn say(c: &mut Client, module: [u8; 32]) {
    c.send(ClientControl::World { module }).await;
}

async fn ask(c: &mut Client, request: Request) {
    c.send(ClientControl::Script { request }).await;
}

fn script(object: u32) -> Script {
    Script { object, script: 0 }
}

fn state(object: u32, bytes: &[u8]) -> State {
    State {
        of: script(object),
        bytes: bytes.to_vec(),
    }
}

async fn write(c: &mut Client, object: u32, bytes: &[u8]) {
    ask(c, Request::State(state(object, bytes))).await;
}

async fn own(c: &mut Client, object: u32, player: PlayerId) {
    ask(c, Request::Own(Owner { object, player })).await;
}

async fn call(c: &mut Client, object: u32, to: To) {
    let (of, name) = (script(object), "ping".to_owned());
    ask(c, Request::Call { of, to, name }).await;
}

fn answer(master: PlayerId) -> ServerControl {
    ServerControl::World { shared: true, master }
}

fn owners(all: &[(u32, PlayerId)]) -> ServerControl {
    let owners = all.iter().map(|&(object, player)| Owner { object, player });
    ServerControl::Owners {
        owners: owners.collect(),
    }
}

fn states(all: &[State]) -> ServerControl {
    ServerControl::States { states: all.to_vec() }
}

fn called(object: u32) -> ServerControl {
    ServerControl::Called {
        of: script(object),
        name: "ping".to_owned(),
    }
}

/// Says `MODULE` and reads the answer of a table without owners and states.
async fn shares(c: &mut Client, master: PlayerId) {
    say(c, MODULE).await;
    c.expect(answer(master)).await;
}

/// `N` players who are all here, the first the master of the world they share.
async fn sharing<const N: usize>(node: &civbb_node::Node) -> [(Client, PlayerId); N] {
    let mut all = Vec::new();
    for _ in 0..N {
        all.push(steady(node).await);
    }
    let master = all[0].1;
    for (c, _) in &mut all {
        here(c, N - 1).await;
        shares(c, master).await;
    }
    all.try_into().ok().expect("N players")
}

#[tokio::test(flavor = "multi_thread")]
async fn states_and_owners_reach_all_and_who_comes_later() {
    let node = node(0);
    let [(mut a, pa), (mut b, pb)] = sharing(&node).await;
    own(&mut a, 1, pb).await;
    all_told(&mut [&mut a, &mut b], owners(&[(1, pb)])).await;
    write(&mut b, 1, b"one").await;
    a.expect(states(&[state(1, b"one")])).await;
    write(&mut a, 2, b"two").await;
    b.expect(states(&[state(2, b"two")])).await;

    let (mut late, _) = steady(&node).await;
    here(&mut late, 2).await;
    say(&mut late, MODULE).await;
    late.expect(owners(&[(1, pb)])).await;
    late.expect(answer(pa)).await;
    late.expect(states(&[state(1, b"one"), state(2, b"two")])).await;
    for other in [&mut a, &mut b] {
        here(other, 1).await;
        quiet(other).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn another_module_is_not_shared() {
    let node = node(0);
    let (mut a, pa) = steady(&node).await;
    let (mut b, pb) = steady(&node).await;
    here(&mut a, 1).await;
    here(&mut b, 1).await;
    shares(&mut a, pa).await;
    say(&mut b, [2; 32]).await;
    let (shared, master) = (false, SOMEBODY);
    b.expect(ServerControl::World { shared, master }).await;
    write(&mut b, 1, b"mine").await;
    call(&mut b, 1, To::Others).await;
    quiet(&mut b).await;
    // Who doesn't share the world can't be given anything.
    own(&mut a, 1, pb).await;
    a.expect(owners(&[(1, pa)])).await;
    quiet(&mut b).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn who_never_said_world_gets_and_changes_nothing() {
    let node = node(0);
    let (mut a, pa) = steady(&node).await;
    let (mut b, pb) = steady(&node).await;
    here(&mut a, 1).await;
    here(&mut b, 1).await;
    shares(&mut a, pa).await;
    own(&mut b, 1, pb).await;
    write(&mut b, 2, b"mine").await;
    call(&mut b, 1, To::Others).await;
    quiet(&mut b).await;
    own(&mut a, 3, pa).await;
    a.expect(owners(&[(3, pa)])).await;
    call(&mut a, 1, To::Others).await;
    quiet(&mut a).await;
    quiet(&mut b).await;

    let (mut c, _) = steady(&node).await;
    here(&mut c, 2).await;
    say(&mut c, MODULE).await;
    c.expect(owners(&[(3, pa)])).await;
    c.expect(answer(pa)).await;
    quiet(&mut c).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_state_from_somebody_else_is_corrected() {
    let node = node(0);
    let [(mut a, pa), (mut b, _), (mut c, _)] = sharing(&node).await;
    write(&mut a, 1, b"yes").await;
    all_told(&mut [&mut b, &mut c], states(&[state(1, b"yes")])).await;
    write(&mut b, 1, b"no").await;
    b.expect(owners(&[(1, pa)])).await;
    b.expect(states(&[state(1, b"yes")])).await;
    quiet(&mut a).await;
    quiet(&mut c).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_goes_to_the_others_or_the_owner() {
    let node = node(0);
    let [(mut a, _), (mut b, _), (mut c, _)] = sharing(&node).await;
    call(&mut b, 1, To::Others).await;
    all_told(&mut [&mut a, &mut c], called(1)).await;
    quiet(&mut b).await;
    call(&mut b, 2, To::Owner).await;
    a.expect(called(2)).await;
    quiet(&mut b).await;
    quiet(&mut c).await;
    // The owner's own call comes back to it.
    call(&mut a, 3, To::Owner).await;
    a.expect(called(3)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_comes_after_the_state_sent_before_it() {
    let node = node(0);
    let [(mut a, _), (mut b, pb)] = sharing(&node).await;
    own(&mut b, 1, pb).await;
    // A few rounds: a tick between the state and the call would put them in order anyway.
    for round in 0..5 {
        write(&mut b, 1, &[round]).await;
        call(&mut b, 1, To::Others).await;
        if round == 0 {
            b.expect(owners(&[(1, pb)])).await;
            a.expect(owners(&[(1, pb)])).await;
        }
        a.expect(states(&[state(1, &[round])])).await;
        a.expect(called(1)).await;
    }
    quiet(&mut a).await;
    quiet(&mut b).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn who_is_lost_stays_master_and_gets_all_again() {
    let node = node(0);
    let (mut a, pa) = frail(&node, key()).await.enter().await;
    let (mut b, pb) = steady(&node).await;
    here(&mut a, 1).await;
    here(&mut b, 1).await;
    shares(&mut a, pa).await;
    shares(&mut b, pa).await;
    write(&mut a, 1, b"kept").await;
    b.expect(states(&[state(1, b"kept")])).await;

    lost(&a).await;
    own(&mut b, 2, pb).await;
    b.expect(owners(&[(2, pb)])).await;
    quiet(&mut b).await;

    let (mut a, again) = frail(&node, a.key).await.enter().await;
    assert_eq!(again, pa);
    here(&mut a, 1).await;
    // Nothing until it says `World` again, and nothing it asks for counts.
    own(&mut b, 3, pb).await;
    b.expect(owners(&[(3, pb)])).await;
    write(&mut a, 1, b"early").await;
    quiet(&mut a).await;
    say(&mut a, MODULE).await;
    a.expect(owners(&[(2, pb), (3, pb)])).await;
    a.expect(answer(pa)).await;
    a.expect(states(&[state(1, b"kept")])).await;
    quiet(&mut b).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_master_is_told_when_the_old_one_leaves() {
    let node = node(0);
    let [(mut a, pa), (mut b, pb), (mut c, pc)] = sharing(&node).await;
    own(&mut a, 1, pa).await;
    all_told(&mut [&mut a, &mut b, &mut c], owners(&[(1, pa)])).await;
    a.send(ClientControl::Leave).await;
    for other in [&mut b, &mut c] {
        other.expect(ServerControl::PlayerLeft { player: pa }).await;
        other.expect(owners(&[(1, pb)])).await;
        other.expect(answer(pb)).await;
    }
    // With another module one leaves the world, not the instance: what it owned is told.
    own(&mut b, 2, pb).await;
    all_told(&mut [&mut b, &mut c], owners(&[(2, pb)])).await;
    say(&mut b, [2; 32]).await;
    c.expect(owners(&[(2, pc)])).await;
    c.expect(answer(pc)).await;
}

/// What of `all` the world's table said.
fn of_the_world(all: Vec<ServerControl>) -> Vec<ServerControl> {
    let world = |m: &ServerControl| {
        matches!(
            m,
            ServerControl::World { .. } | ServerControl::Owners { .. } | ServerControl::States { .. }
        )
    };
    all.into_iter().filter(world).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn who_is_apart_is_somebody() {
    let (hub, node) = (tokens::hub(), tokens::node(Some(&tokens::hub())));
    let api = tokens::api(&node).await;
    let ready = open(&node, &hub, &api).await;
    block(&api, ANNA, 1, &[BEN]).await;
    let join = async |account| inside(tokens::ask(&node, enter(&node, &ready, account, key())).await, 0.0).await;
    let (mut anna, mut ben, mut cem) = (join(ANNA).await, join(BEN).await, join(CEM).await);
    for s in [&mut anna, &mut ben, &mut cem] {
        told(&mut s.c).await;
    }
    say(&mut anna.c, MODULE).await;
    anna.c.expect(answer(anna.id)).await;
    say(&mut ben.c, MODULE).await;
    ben.c.expect(answer(SOMEBODY)).await;
    say(&mut cem.c, MODULE).await;
    cem.c.expect(answer(anna.id)).await;

    own(&mut anna.c, 1, anna.id).await;
    all_told(&mut [&mut anna.c, &mut cem.c], owners(&[(1, anna.id)])).await;
    ben.c.expect(owners(&[(1, SOMEBODY)])).await;
    write(&mut anna.c, 1, b"seen").await;
    all_told(&mut [&mut ben.c, &mut cem.c], states(&[state(1, b"seen")])).await;

    block(&api, ANNA, 2, &[]).await;
    let named = [owners(&[(1, anna.id)]), answer(anna.id)];
    assert_eq!(of_the_world(told(&mut ben.c).await), named);
    block(&api, ANNA, 3, &[BEN]).await;
    let unnamed = [owners(&[(1, SOMEBODY)]), answer(SOMEBODY)];
    assert_eq!(of_the_world(told(&mut ben.c).await), unnamed);
}

/// How many messages `c` is told that are `wanted`, until it is quiet.
async fn count(c: &mut Client, wanted: impl Fn(&ServerControl) -> usize) -> usize {
    let mut n = 0;
    while let Ok(Some(m)) = timeout(Duration::from_millis(500), c.next()).await {
        n += wanted(&m);
    }
    n
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_is_dropped_and_the_line_stays() {
    let node = node(0);
    let [(mut a, pa), (mut b, _)] = sharing(&node).await;
    for _ in 0..300 {
        call(&mut a, 1, To::Others).await;
    }
    let calls = count(&mut b, |m| usize::from(*m == called(1))).await;
    assert!((100..200).contains(&calls), "{calls} calls");
    // 128 KiB at once are 15 whole states, and a few more come with time.
    for object in 0..40 {
        write(&mut a, object, &[1; 8192]).await;
    }
    let got = count(&mut b, |m| match m {
        ServerControl::States { states } => states.len(),
        _ => 0,
    })
    .await;
    assert!((15..30).contains(&got), "{got} states");
    for _ in 0..30 {
        say(&mut a, MODULE).await;
    }
    let answers = count(&mut a, |m| usize::from(*m == answer(pa))).await;
    assert!((5..10).contains(&answers), "{answers} answers");
    quiet(&mut a).await;
    quiet(&mut b).await;
}
