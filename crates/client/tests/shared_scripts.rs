//! A world's scripts between two clients of a node (ADR 0298).

use std::collections::VecDeque;
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use civbb_client::frame::Runtime;
use civbb_client::net::{Connect, Link, Network, Status};
use civbb_client::player::{Input, Player};
use civbb_client::scripts::Scripts;
use civbb_core::math::Pose;
use civbb_node::Node;
use civbb_protocol::{InstanceId, PlayerId};
use civbb_script_host::Limits;

use crate::node_lies::{Lies, link};
use crate::pickups::lone;
use crate::press::{module, put, runtime, settle};
use crate::reconnect::line;
use crate::remote::node as server;
use crate::scripts::{DT, node, scripts, world_of};
use crate::toys::lean;

/// One manual script on object 0, which counts a score at each press (`compiled.rs` of the script host).
const WASM: &[u8] = include_bytes!("../../script-host/tests/data/shared.wasm");

/// A player of the world with `wasm` on `link`.
fn player(wasm: &[u8], link: Link) -> Runtime {
    let limits = Limits {
        start_time: Duration::from_secs(60),
        update_time: Duration::from_secs(60),
        ..Limits::default()
    };
    let world = world_of(vec![node([0.0, 1.0, 0.0], 0)], wasm.to_vec(), limits);
    let mut runtime = Runtime::default();
    runtime.add_world(&world);
    runtime.add_player();
    runtime.add_network(link);
    runtime
}

fn to(node: &Node, addr: SocketAddr) -> Link {
    let link = Link::connect(Connect {
        addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    });
    link.expect("network thread")
}

/// Steps all until `done`.
fn together(all: &mut [&mut Runtime], mut done: impl FnMut(&[&mut Runtime]) -> bool) {
    let start = Instant::now();
    loop {
        for runtime in all.iter_mut() {
            runtime.step(DT);
        }
        if done(all) {
            break;
        }
        let logs: Vec<_> = all.iter().map(|r| lines(r)).collect();
        assert!(start.elapsed() < Duration::from_secs(20), "not in time: {logs:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Steps all for a while, for what should not come.
fn a_while(all: &mut [&mut Runtime]) {
    let start = Instant::now();
    together(all, |_| start.elapsed() > Duration::from_millis(500));
}

fn net(runtime: &Runtime) -> &Network {
    runtime.world.resource::<Network>()
}

fn lines(runtime: &Runtime) -> &[String] {
    scripts(runtime).lines()
}

fn said(runtime: &Runtime, line: &str) -> bool {
    lines(runtime).iter().any(|l| l == line)
}

/// The score `runtime`'s script logged last.
fn score(runtime: &Runtime) -> Option<&str> {
    lines(runtime).iter().rev().find_map(|l| l.strip_prefix("score "))
}

/// How often `runtime`'s script was called.
fn dings(runtime: &Runtime) -> usize {
    lines(runtime).iter().filter(|l| l.starts_with("ding ")).count()
}

fn press(runtime: &mut Runtime) {
    runtime.world.resource_mut::<Scripts>().press(0);
}

fn name(runtime: &Runtime) -> String {
    match net(runtime).status {
        Status::Joined(you) => format!("Player {}", you.0 + 1),
        _ => panic!("not joined"),
    }
}

/// Both have loaded, have the node's answer and know each other.
fn met(all: &[&mut Runtime]) -> bool {
    all.iter()
        .all(|r| scripts(r).ready() && net(r).shared.answer().is_some() && net(r).players.len() == 1)
}

/// Two players of the world in `node`'s instance, the second one through `addr`; the first is the master.
fn two(node: &Node, addr: SocketAddr) -> (Runtime, Runtime) {
    let mut a = player(WASM, to(node, node.addr));
    together(&mut [&mut a], |all| {
        scripts(all[0]).ready() && net(all[0]).shared.answer().is_some()
    });
    let mut b = player(WASM, to(node, addr));
    together(&mut [&mut a, &mut b], met);
    // So that both scripts have run their `Start`.
    a_while(&mut [&mut a, &mut b]);
    (a, b)
}

#[test]
fn two_clients_keep_a_script_in_step() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = server(&rt);
    let (mut a, mut b) = two(&node, node.addr);

    // Not the master, so the press gives it the object.
    press(&mut b);
    let owner = format!("owner {}", name(&b));
    together(&mut [&mut a, &mut b], |all| {
        said(all[1], "ding 1") && said(all[1], &owner) && dings(all[0]) == 1 && said(all[0], "got 1 turn 1 2 1")
    });
    assert_eq!(lines(&b), ["score 2", "saving", owner.as_str(), "ding 1"]);
    // The call brings the state sent before it (ADR 0310), so `Ding` runs behind it.
    assert_eq!(lines(&a), [owner.as_str(), "score 2", "got 1 turn 1 2 1", "ding 1"]);

    press(&mut a);
    together(&mut [&mut a, &mut b], |all| {
        all.iter().all(|r| score(r) == Some("4") && dings(r) == 2)
    });
    assert!(said(&b, &format!("owner {}", name(&a))), "{:?}", lines(&b));
    assert!(lines(&b).iter().any(|l| l.contains("turn 2")), "{:?}", lines(&b));
}

#[test]
fn who_comes_later_gets_the_state() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = server(&rt);
    let mut a = player(WASM, to(&node, node.addr));
    together(&mut [&mut a], |all| {
        scripts(all[0]).ready() && net(all[0]).shared.answer().is_some()
    });
    press(&mut a);
    together(&mut [&mut a], |all| said(all[0], "saving"));
    a_while(&mut [&mut a]);
    let mut b = player(WASM, to(&node, node.addr));
    together(&mut [&mut a, &mut b], |all| score(all[1]) == Some("2"));
}

/// Both are in step after a press; then the second one's line is cut and the second (`cut_side`) or the first presses,
/// once the loss is noticed or `at_once`. The score both end with.
fn lost_line(cut_side: bool, at_once: bool) -> String {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = server(&rt);
    let cut = Arc::new(AtomicBool::new(false));
    let (mut a, mut b) = two(&node, line(node.addr, cut.clone()));
    press(&mut a);
    together(&mut [&mut a, &mut b], |all| all.iter().all(|r| score(r) == Some("2")));

    cut.store(true, Relaxed);
    let lost = |all: &[&mut Runtime]| matches!(net(all[1]).status, Status::Lost(_));
    if !at_once {
        together(&mut [&mut a, &mut b], lost);
    }
    press(if cut_side { &mut b } else { &mut a });
    together(&mut [&mut a, &mut b], |all| {
        lost(all) && score(all[usize::from(cut_side)]) == Some("4")
    });
    cut.store(false, Relaxed);
    together(&mut [&mut a, &mut b], |all| {
        matches!(net(all[1]).status, Status::Joined(_)) && net(all[1]).shared.answer().is_some()
    });
    together(&mut [&mut a, &mut b], |all| score(all[0]) == score(all[1]));
    a_while(&mut [&mut a, &mut b]);
    assert_eq!(score(&a), score(&b), "{:?} {:?}", lines(&a), lines(&b));
    score(&a).expect("a score").to_owned()
}

#[test]
fn a_lost_line_ends_in_step() {
    assert_eq!(lost_line(true, false), "4");
    assert_eq!(lost_line(false, false), "4");
    // Pressed into the dead line before the loss showed: the owner and its state go out again after the rejoin.
    assert_eq!(lost_line(true, true), "4");
}

#[test]
fn another_module_runs_alone() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = server(&rt);
    let mut a = player(WASM, to(&node, node.addr));
    together(&mut [&mut a], |all| net(all[0]).shared.answer().is_some());
    // A custom section more: another hash.
    let other = [WASM, &[0, 2, 1, b'x']].concat();
    let mut b = player(&other, to(&node, node.addr));
    together(&mut [&mut a, &mut b], met);
    assert!(!net(&b).shared.answer().expect("an answer").shared);
    press(&mut b);
    together(&mut [&mut a, &mut b], |all| {
        score(all[1]) == Some("2") && said(all[1], "ding 1")
    });
    a_while(&mut [&mut a, &mut b]);
    assert_eq!(lines(&a), [""; 0]);
    press(&mut a);
    together(&mut [&mut a, &mut b], |all| score(all[0]) == Some("2"));
    a_while(&mut [&mut a, &mut b]);
    assert!(!said(&b, "score 4"), "{:?}", lines(&b));
}

#[test]
fn without_an_answer_the_scripts_start_alone_after_a_while() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    // One node joins and says nothing of the world, one is not there at all.
    let silent = Lies {
        clock: |_| 0,
        then: Vec::new(),
    };
    let mut a = player(WASM, link(&rt, silent));
    let nobody = UdpSocket::bind("127.0.0.1:0").expect("socket");
    let node = server(&rt);
    let mut b = player(WASM, to(&node, nobody.local_addr().expect("address")));
    let start = Instant::now();
    press(&mut a);
    press(&mut b);
    together(&mut [&mut a, &mut b], |all| all.iter().all(|r| score(r) == Some("2")));
    assert!(start.elapsed() >= Duration::from_secs(5), "{:?}", start.elapsed());
}

/// The pickup of [`lone`], node 2 and the scripts' handle 3.
const THING: u32 = 2;

/// Logs each event of the pickup as its number and the owner's, and each new owner as `o` and the number; `on_event`
/// is what else an event does.
fn owning(on_event: &str) -> Vec<u8> {
    module(
        &["owner", "set_owner", "log", "drop", "set_local_position"],
        &format!(
            r#"(func (export "scripts") (result i32) (i32.const 1))
            (func (export "object_of") (param i32) (result i32) (i32.const 3))
            (func (export "wants") (param i32) (result i32) (i32.const 0))
            (func $say (param i32 i32)
              i32.const 0 local.get 0 i32.store16
              i32.const 2 local.get 1 i32.const 48 i32.add i32.store16
              i32.const 0 i32.const 2 call $log)
            (func (export "event") (param $e i32) (param $o i32)
              (call $say (i32.add (local.get $e) (i32.const 48)) (call $owner (local.get $o)))
              {on_event})
            (func (export "owned") (param i32) (param $p i32) (call $say (i32.const 111) (local.get $p)))
            (func (export "update"))"#
        ),
    )
}

/// A player with hands before the pickup of [`lone`], on `link`.
fn handed(wasm: &[u8], link: Link) -> Runtime {
    let limits = Limits {
        start_time: Duration::from_secs(60),
        update_time: Duration::from_secs(60),
        ..Limits::default()
    };
    let mut runtime = runtime(lone(), wasm.to_vec(), limits);
    runtime.add_toys(None);
    runtime.extract_to_snapshot();
    let avatar = runtime.spawn_package(&lean(), 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(avatar);
    settle(&mut runtime);
    runtime.add_network(link);
    runtime
}

/// A player for each of `addrs` in `node`'s instance, joined in their order: the first is the master.
fn holders(wasm: &[u8], node: &Node, addrs: &[SocketAddr]) -> Vec<Runtime> {
    let mut all: Vec<Runtime> = Vec::new();
    for &addr in addrs {
        all.push(handed(wasm, to(node, addr)));
        let others = all.len() - 1;
        together(&mut all.iter_mut().collect::<Vec<_>>(), |all| {
            (all.iter()).all(|r| net(r).shared.answer().is_some() && net(r).players.len() == others)
        });
    }
    // The node has each come in at a place of its own, which may come late; then all go back before the pickup.
    seconds(&mut all);
    for runtime in &mut all {
        put(runtime, [0.0; 3], 0.0);
    }
    seconds(&mut all);
    all
}

/// Two seconds of the players' time, in steps small enough that the second a hand waits for the node is long enough
/// on a busy PC.
fn seconds(all: &mut [Runtime]) {
    for _ in 0..200 {
        for runtime in all.iter_mut() {
            runtime.step(0.01);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Runs the players until `done`, for as long as a busy PC may take to bring the node's word.
fn until(all: &mut [Runtime], what: &str, done: impl Fn(&[Runtime]) -> bool) {
    let start = Instant::now();
    while !done(all) {
        let said: Vec<_> = all.iter().map(lines).collect();
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{what}: not in time, {said:?}"
        );
        for runtime in all.iter_mut() {
            runtime.step(0.01);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether each of `all` has `player` as the pickup's owner.
fn owned_by(all: &[Runtime], player: PlayerId) -> bool {
    all.iter().all(|r| net(r).shared.owner(THING) == Some(player))
}

/// The right hand's key.
fn take(runtime: &mut Runtime) {
    runtime.world.resource_mut::<Input>().take[1] = true;
}

fn holding(runtime: &Runtime) -> bool {
    scripts(runtime).holds(1) == Some(THING)
}

fn me(runtime: &Runtime) -> PlayerId {
    match net(runtime).status {
        Status::Joined(you) => you,
        _ => panic!("not joined"),
    }
}

/// The owner of the pickup by the node, as each of `all` has it.
fn owners(all: &[Runtime]) -> Vec<PlayerId> {
    all.iter()
        .map(|r| net(r).shared.owner(THING).expect("an owner"))
        .collect()
}

fn pair(on_event: &str) -> (Node, tokio::runtime::Runtime, Vec<Runtime>) {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = server(&rt);
    let all = holders(&owning(on_event), &node, &[node.addr; 2]);
    (node, rt, all)
}

#[test]
fn taking_a_thing_makes_the_player_its_owner_everywhere() {
    let (_node, _rt, mut all) = pair("");
    take(&mut all[1]);
    let b = me(&all[1]);
    until(&mut all, "taken", |all| {
        holding(&all[1]) && owned_by(all, b) && said(&all[0], &format!("o{}", b.0 + 1))
    });
    assert_eq!(owners(&all), [b, b]);
    assert!(holding(&all[1]));
    assert!(said(&all[1], &format!("1{}", b.0 + 1)), "{:?}", lines(&all[1]));
    assert!(said(&all[0], &format!("o{}", b.0 + 1)), "{:?}", lines(&all[0]));
}

#[test]
fn who_takes_it_from_another_gets_it() {
    let (_node, _rt, mut all) = pair("");
    take(&mut all[1]);
    let (a, b) = (me(&all[0]), me(&all[1]));
    until(&mut all, "taken", |all| holding(&all[1]) && owned_by(all, b));
    take(&mut all[0]);
    until(&mut all, "taken over", |all| {
        holding(&all[0]) && !holding(&all[1]) && owned_by(all, a) && lines(&all[1]).iter().any(|l| l.starts_with('2'))
    });
    assert!(holding(&all[0]) && !holding(&all[1]));
    assert_eq!(owners(&all), [a, a]);
    assert!(
        lines(&all[1]).iter().any(|l| l.starts_with('2')),
        "{:?}",
        lines(&all[1])
    );
}

#[test]
fn two_who_take_at_once_end_with_one_holder() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = server(&rt);
    // Neither of the two is the master, so that both tell the node.
    let mut all = holders(&owning(""), &node, &[node.addr; 3]);
    take(&mut all[1]);
    take(&mut all[2]);
    until(&mut all, "one holds", |all| {
        let held = [holding(&all[1]), holding(&all[2])];
        held[0] != held[1] && owned_by(all, me(&all[1 + usize::from(held[1])]))
    });
    let held = [holding(&all[1]), holding(&all[2])];
    assert_ne!(held[0], held[1], "{:?} {:?}", lines(&all[1]), lines(&all[2]));
    let owner = me(&all[1 + usize::from(held[1])]);
    assert_eq!(owners(&all), [owner; 3]);
}

/// Like [`line`], but what the node says reaches the client `by` later.
fn late_line(node: SocketAddr, by: Duration) -> SocketAddr {
    let line = UdpSocket::bind("127.0.0.1:0").expect("socket");
    let addr = line.local_addr().expect("address");
    let up = UdpSocket::bind("127.0.0.1:0").expect("socket");
    line.set_nonblocking(true).expect("non-blocking");
    up.set_nonblocking(true).expect("non-blocking");
    std::thread::spawn(move || {
        let (mut buf, mut client) = ([0; 2048], None);
        let mut down = VecDeque::new();
        loop {
            while let Ok((n, from)) = line.recv_from(&mut buf) {
                client = Some(from);
                let _ = up.send_to(&buf[..n], node);
            }
            while let Ok((n, _)) = up.recv_from(&mut buf) {
                down.push_back((Instant::now() + by, buf[..n].to_vec()));
            }
            while let Some((_, packet)) = down.front().filter(|(due, _)| *due <= Instant::now()) {
                if let Some(client) = client {
                    let _ = line.send_to(packet, client);
                }
                down.pop_front();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    addr
}

#[test]
fn what_the_node_said_before_it_had_our_word_does_not_end_a_hold() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = server(&rt);
    let late = late_line(node.addr, Duration::from_millis(200));
    let mut all = holders(&owning(""), &node, &[node.addr, node.addr, late]);
    // The third takes it too, before it has heard that the second did.
    let start = Instant::now();
    take(&mut all[1]);
    let mut second = false;
    // Small steps: the news of the second's take comes well within the third's first second.
    while start.elapsed() < Duration::from_millis(600) {
        if !second && start.elapsed() >= Duration::from_millis(100) {
            take(&mut all[2]);
            second = true;
        }
        for runtime in &mut all {
            runtime.step(0.001);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let third = me(&all[2]);
    until(&mut all, "the third holds", |all| {
        !holding(&all[1]) && holding(&all[2]) && owned_by(all, third)
    });
    // And keeps it.
    seconds(&mut all);
    assert!(!holding(&all[1]) && holding(&all[2]), "{:?}", lines(&all[2]));
    assert_eq!(owners(&all), [me(&all[2]); 3]);
}

#[test]
fn who_gives_it_away_can_put_it_somewhere() {
    for drop in ["", "(call $drop (local.get $o))"] {
        // The one who takes it gives it to player 1 and puts it somewhere in the same event.
        let give = format!(
            "(if (i32.eq (local.get $e) (i32.const 1)) (then {drop}
              (call $set_owner (local.get $o) (i32.const 1))
              (call $set_local_position (local.get $o) (f32.const 0.5) (f32.const 1) (f32.const 1))))"
        );
        let (_node, _rt, mut all) = pair(&give);
        take(&mut all[1]);
        // The scripts' x is mirrored.
        let put = [-0.5, 1.0, 1.0];
        until(&mut all, "put", |all| {
            !holding(&all[1]) && all[1].islands()[0].matrix(2)[12..15] == put
        });
        seconds(&mut all);
        assert!(!holding(&all[1]));
        assert_eq!(all[1].islands()[0].matrix(2)[12..15], put, "drop: {drop:?}");
    }
}

#[test]
fn giving_it_away_lets_go() {
    // The one who takes it gives it to player 1.
    let give = "(if (i32.eq (local.get $e) (i32.const 1)) (then (call $set_owner (local.get $o) (i32.const 1))))";
    let (_node, _rt, mut all) = pair(give);
    take(&mut all[1]);
    // Well within the second a hand waits for the node's word: what the script said ends the hold.
    let mut at_once = false;
    for _ in 0..400 {
        for runtime in &mut all {
            runtime.step(0.001);
        }
        std::thread::sleep(Duration::from_millis(2));
        at_once = !holding(&all[1]) && lines(&all[1]).iter().any(|l| l.starts_with('1'));
        if at_once {
            break;
        }
    }
    assert!(at_once, "{:?}", lines(&all[1]));
    let a = me(&all[0]);
    until(&mut all, "given", |all| {
        owned_by(all, a) && lines(&all[1]).iter().any(|l| l.starts_with('2'))
    });
    assert_eq!(a.0, 0);
    assert!(!holding(&all[1]));
    assert_eq!(owners(&all), [a, a]);
    assert!(
        lines(&all[1]).iter().any(|l| l.starts_with('2')),
        "{:?}",
        lines(&all[1])
    );
}

#[test]
fn a_lost_line_keeps_what_is_held() {
    for while_lost in [false, true] {
        let rt = tokio::runtime::Runtime::new().expect("tokio");
        let node = server(&rt);
        let cut = Arc::new(AtomicBool::new(false));
        let addrs = [node.addr, line(node.addr, cut.clone())];
        let mut all = holders(&owning(""), &node, &addrs);
        if !while_lost {
            take(&mut all[1]);
            let b = me(&all[1]);
            until(&mut all, "taken", |all| holding(&all[1]) && owned_by(all, b));
        }
        cut.store(true, Relaxed);
        together(&mut all.iter_mut().collect::<Vec<_>>(), |all| {
            matches!(net(all[1]).status, Status::Lost(_))
        });
        if while_lost {
            take(&mut all[1]);
        }
        seconds(&mut all);
        assert!(holding(&all[1]), "while lost: {while_lost}");
        cut.store(false, Relaxed);
        together(&mut all.iter_mut().collect::<Vec<_>>(), |all| {
            matches!(net(all[1]).status, Status::Joined(_)) && net(all[1]).shared.answer().is_some()
        });
        let b = me(&all[1]);
        until(&mut all, "agreed", |all| {
            let owner = net(&all[0]).shared.owner(THING);
            owner == net(&all[1]).shared.owner(THING) && (owner == Some(b)) == holding(&all[1])
        });
        seconds(&mut all);
        let (b, held) = (me(&all[1]), holding(&all[1]));
        let both = owners(&all);
        assert_eq!(both[0], both[1], "while lost: {while_lost}");
        assert_eq!(both[0] == b, held, "while lost: {while_lost}, {:?}", lines(&all[1]));
    }
}

#[test]
fn scripts_that_share_nothing_leave_the_module_to_others() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = server(&rt);
    let mut a = player(&module(&[], r#"(func (export "update"))"#), to(&node, node.addr));
    together(&mut [&mut a], |all| {
        scripts(all[0]).ready() && net(all[0]).shared.answer().is_some()
    });
    let alone = civbb_client::net::shared::Answer {
        shared: false,
        master: civbb_protocol::script::SOMEBODY,
    };
    assert_eq!(net(&a).shared.answer(), Some(alone));
    let mut b = player(WASM, to(&node, node.addr));
    together(&mut [&mut a, &mut b], met);
    let answer = net(&b).shared.answer().expect("an answer");
    assert!(answer.shared);
    assert_eq!(net(&b).status, Status::Joined(answer.master));
    assert_eq!(net(&a).shared.answer(), Some(alone));
}
