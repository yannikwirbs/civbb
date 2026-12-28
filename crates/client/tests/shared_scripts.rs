//! A world's scripts between two clients of a node (ADR 0298).

use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use civbb_client::frame::Runtime;
use civbb_client::net::{Connect, Link, Network, Status};
use civbb_client::scripts::Scripts;
use civbb_node::Node;
use civbb_protocol::InstanceId;
use civbb_script_host::Limits;

use crate::node_lies::{Lies, link};
use crate::reconnect::line;
use crate::remote::node as server;
use crate::scripts::{DT, node, scripts, world_of};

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
    // The call goes at once, the state with the node's next tick (ADR 0298): which comes first is open, and so is what
    // `Ding` counts.
    let others: Vec<_> = lines(&a).iter().filter(|l| !l.starts_with("ding ")).collect();
    assert_eq!(others, [owner.as_str(), "score 2", "got 1 turn 1 2 1"]);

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
