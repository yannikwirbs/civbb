//! What a player does alone against others (ADR 0246): a hidden avatar, "Friends only" for voices, islands and things, the
//! personal space (ADR 0248), and the menu that sets it all.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use civbb_audio::capture::frames;
use civbb_audio::device::prioritise;
use civbb_audio::mixer::mixer;
use civbb_audio::{CHANNELS, RATE};
use civbb_client::extract::Snapshot;
use civbb_client::frame::Runtime;
use civbb_client::hearing::Hearing;
use civbb_client::island::Island;
use civbb_client::menu::{ExpressionMenu, Overlay};
use civbb_client::net::remote::{Library, RemotePlayer};
use civbb_client::net::{Connect, Event, Link, Network, Remote};
use civbb_client::package::{self, Handle, Package};
use civbb_client::player::{Player, View};
use civbb_client::safety::{Safety, Who};
use civbb_client::toys::{Toy, Toys};
use civbb_client::voice::{Talk, Voice};
use civbb_core::math::{Pose as Origin, add, length, scale, sub};
use civbb_format::expressions::ControlKind;
use civbb_node::Node;
use civbb_protocol::pose::Pose;
use civbb_protocol::thing::ThingId;
use civbb_protocol::{AvatarId, Identity, InstanceId, PlayerId};
use civbb_ui::radial::{Pointer, Ring};

use crate::remote::{lean, node, online, online_with, remotes};
use crate::toys;
use crate::voice_controls::{SCREEN, listed, player, point, vowel, walk, with_menu};

const DT: f32 = 1.0 / 90.0;
const WAIT: Duration = Duration::from_secs(20);
const BLOCK: usize = RATE as usize / 100;

/// Steps all until `done`.
fn until(all: &mut [&mut Runtime], what: &str, mut done: impl FnMut(&mut [&mut Runtime]) -> bool) {
    let (start, mut last) = (Instant::now(), Instant::now());
    while !done(all) {
        assert!(start.elapsed() < WAIT, "{what}");
        std::thread::sleep(Duration::from_millis(5));
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        all.iter_mut().for_each(|r| _ = r.step(dt));
    }
}

fn shown(runtime: &mut Runtime, player: PlayerId) -> Option<(Option<AvatarId>, Origin)> {
    let mut all = remotes(runtime).into_iter();
    all.find(|(r, _)| r.player == player).map(|(r, at)| (r.avatar, at))
}

/// The number and identity of the one that wears `avatar`, as `runtime` knows it.
fn wearer(runtime: &Runtime, avatar: AvatarId) -> Option<(PlayerId, Identity)> {
    let players = &runtime.world.resource::<Network>().players;
    let found = players.iter().find(|(_, r)| r.avatar == Some(avatar));
    found.map(|(&p, r)| (p, r.who))
}

#[test]
fn a_hidden_avatar_is_a_stand_in_until_shown_again() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let mine = lean();
    let id = mine.content.expect("named");
    let theirs = Package::named(
        civbb_corpus::generate(&civbb_corpus::lean()),
        Vec::new(),
        Some(AvatarId([9; 32])),
    );
    let other = AvatarId([9; 32]);
    // Only B wears `mine`.
    let mut a = online(&node, &theirs, &[&mine, &theirs]);
    let mut b = online(&node, &mine, &[&mine, &theirs]);
    let mut c = online(&node, &theirs, &[&mine, &theirs]);
    until(&mut [&mut a, &mut b, &mut c], "A shows both", |r| {
        let shown = remotes(r[0]);
        shown.iter().filter(|(r, _)| r.avatar.is_some()).count() == 2
    });
    let (pb, who) = wearer(&a, id).expect("B");
    let (pc, _) = wearer(&a, other).expect("C");

    a.world.resource_mut::<Safety>().hide(who, true);
    a.step(DT);
    let (avatar, then) = shown(&mut a, pb).expect("B stays");
    assert_eq!(avatar, None, "the stand-in");
    assert_eq!(shown(&mut a, pc).expect("C").0, Some(other));
    until(&mut [&mut a, &mut b, &mut c], "B walks on", |r| {
        let walked = r[1].islands()[0].origin.pos;
        shown(r[0], pb).is_some_and(|(avatar, at)| {
            avatar.is_none() && at.pos[2] > then.pos[2] + 0.5 && (at.pos[2] - walked[2]).abs() < 0.5
        })
    });

    // The same person under a new number.
    let again = PlayerId(999);
    let mut remote = Remote {
        who,
        avatar: Some(id),
        ..Remote::default()
    };
    remote.buffer.push(1, 1, Box::default());
    a.world.resource_mut::<Network>().players.insert(again, remote);
    a.step(DT);
    assert_eq!(shown(&mut a, again).expect("there").0, None);
    a.world.resource_mut::<Network>().players.remove(&again);

    a.world.resource_mut::<Safety>().hide(who, false);
    a.step(DT);
    assert_eq!(shown(&mut a, pb).expect("B").0, Some(id));

    // Hidden from the start: the loader never hears of it.
    let asked: Arc<Mutex<Vec<AvatarId>>> = Arc::default();
    let (log, found) = (Arc::clone(&asked), [Handle::clone(&mine), Handle::clone(&theirs)]);
    let loader = move |want: AvatarId| {
        log.lock().expect("log").push(want);
        let package = Handle::clone(found.iter().find(|p| p.content == Some(want))?);
        Some(package::spawn(move || Ok(package)))
    };
    let placeholder = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut d = online_with(&node, &theirs, Library::new(placeholder, Some(Box::new(loader))));
    d.world.resource_mut::<Safety>().hide(who, true);
    until(&mut [&mut a, &mut b, &mut c, &mut d], "D shows the three", |r| {
        let shown = remotes(r[3]);
        shown.len() == 3 && shown.iter().filter(|(r, _)| r.avatar.is_some()).count() == 2
    });
    assert_eq!(shown(&mut d, pb).expect("B").0, None);
    assert!(!asked.lock().expect("log").contains(&id), "{asked:?}");
}

#[test]
fn friends_only_leaves_friends_alone() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .on_thread_start(prioritise)
        .build()
        .expect("tokio");
    let node = node(&rt);
    let connect = || {
        Link::connect(Connect {
            addr: node.addr,
            certificate: node.certificate.as_ref().to_vec(),
            place: InstanceId(1).into(),
        })
        .expect("network thread")
    };
    let joined = |link: &mut Link| {
        let start = Instant::now();
        loop {
            if let Some(Event::Joined { you }) = link.poll() {
                return you;
            }
            assert!(start.elapsed() < WAIT, "no join in time");
            std::thread::sleep(Duration::from_millis(1));
        }
    };

    let package = lean();
    let mut a = Runtime::default();
    player(&mut a, &package);
    a.add_menu();
    let mut link = connect();
    let (control, mut mixer_of_a) = mixer();
    a.world.insert_resource(Hearing::new(control.clone()));
    let voice = Voice::start(link.voice().expect("a line"), control, None, Talk::Off).expect("a thread");
    a.add_network(link);
    a.add_voice(voice);
    a.add_remotes(Library::new(package, None));
    until(&mut [&mut a], "A has its place", |r| {
        r[0].world.resource::<Network>().sent > 0
    });
    let place = {
        let player = a.world.resource::<Player>();
        add(player.pos, scale(player.right(), 3.0))
    };

    let mut friend = connect();
    let pb = joined(&mut friend);
    let mut talker = connect();
    let pc = joined(&mut talker);
    let (mut framer, frames) = frames();
    let _talks = Voice::start(talker.voice().expect("a line"), mixer().0, Some(frames), Talk::Open).expect("a thread");

    // C talks all the time, and A's speaker plays: the loudness of each 10 ms.
    let stop = Arc::new(AtomicBool::new(false));
    let (heard, levels) = std::sync::mpsc::channel();
    let stopped = Arc::clone(&stop);
    let devices = std::thread::spawn(move || {
        prioritise();
        let said = vowel(RATE as usize);
        let start = Instant::now();
        let mut out = vec![0.0; BLOCK * CHANNELS];
        for i in 0.. {
            if stopped.load(Ordering::Relaxed) {
                break;
            }
            let at = start + Duration::from_millis(10) * i;
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            framer.push(&said[(i as usize % 100) * BLOCK..][..BLOCK], at);
            out.fill(0.0);
            mixer_of_a.render(&mut out);
            let rms = (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
            _ = heard.send(rms);
        }
    });
    let pose = || Pose {
        root: Pose::root_from_metres(place),
        ..Pose::default()
    };
    // Steps until the last 30 blocks are all loud, or all silent, and A is as `done` says.
    let late = std::cell::RefCell::new(None);
    let mut wait = |a: &mut Runtime, loud: bool, what: &str, done: &dyn Fn(&mut Runtime) -> bool| {
        let (start, mut last, mut run) = (Instant::now(), Instant::now(), 0);
        levels.try_iter().for_each(drop);
        while run < 30 || !done(a) {
            assert!(start.elapsed() < WAIT, "{what}: {run}");
            for link in [&mut friend, &mut talker]
                .into_iter()
                .chain(late.borrow_mut().iter_mut())
            {
                link.send(pose());
                while link.poll().is_some() {}
            }
            a.step(last.elapsed().as_secs_f32());
            last = Instant::now();
            std::thread::sleep(Duration::from_millis(15));
            for rms in levels.try_iter() {
                let as_wanted = if loud { rms > 1e-3 } else { rms < 1e-5 };
                run = if as_wanted { run + 1 } else { 0 };
            }
        }
    };
    let talks = |a: &mut Runtime| !a.world.resource::<Overlay>().talkers.is_empty();

    wait(&mut a, true, "C is heard", &|a| talks(a) && shown(a, pb).is_some());
    let b_is = a.world.resource::<Network>().players[&pb].who;
    a.add_friends(Arc::new(move || Ok(vec![b_is])));
    a.world.resource_mut::<Hearing>().other_mut(pc).volume = 0.5;
    a.world.resource_mut::<Safety>().friends_only = true;
    wait(&mut a, false, "C is gone", &|a| {
        !talks(a) && shown(a, pc).is_none() && shown(a, pb).is_some()
    });

    let mut stranger = connect();
    let pd = joined(&mut stranger);
    *late.borrow_mut() = Some(stranger);
    wait(&mut a, false, "nor is who joins", &|a| {
        let there = a.world.resource::<Network>().players.get(&pd);
        there.is_some_and(|r| r.buffer.newest().is_some()) && shown(a, pd).is_none() && shown(a, pb).is_some()
    });

    a.world.resource_mut::<Safety>().friends_only = false;
    wait(&mut a, true, "back", &|a| {
        talks(a) && shown(a, pc).is_some() && shown(a, pd).is_some()
    });
    let other = a.world.resource::<Hearing>().other(pc);
    assert_eq!((other.volume, other.muted), (0.5, false));
    stop.store(true, Ordering::Relaxed);
    devices.join().expect("the devices");
}

/// Two runtimes at `node` with the items of `dir`, the second holding a thing that it made: both, the thing and who holds it.
fn holding(node: &Node, dir: &toys::Dir) -> (Runtime, Runtime, ThingId, PlayerId) {
    let mut a = toys::runtime(Some(&dir.0), Some(toys::link(node)), false);
    let mut c = toys::runtime(Some(&dir.0), Some(toys::link(node)), false);
    toys::until(&mut [&mut a, &mut c], "both see each other and the items", |r| {
        r.iter_mut()
            .all(|r| toys::offered(r) == 1 && !remotes(r).is_empty() && r.world.resource::<Network>().sent > 0)
    });
    c.world.resource_mut::<Player>().view = View::Orbit;
    c.world.resource_mut::<ExpressionMenu>().toggle = true;
    c.step(DT);
    let pages = toys::pages();
    toys::press(&mut c, pages + 1, pages - 1);
    toys::press(&mut c, 4, 3);
    c.world.resource_mut::<ExpressionMenu>().toggle = true;
    c.step(DT);
    toys::until(&mut [&mut a, &mut c], "both show it", |r| {
        r.iter_mut().all(|r| toys::islands(r) == 1)
    });
    c.step(DT);
    assert!(c.world.resource::<Toys>().targets()[1].is_some());
    toys::take(&mut c, 1);
    let thing = toys::things(&c)[0].id;
    let pc = toys::me(&c).expect("joined");
    toys::until(&mut [&mut a, &mut c], "C holds it for both", |r| {
        r.iter_mut().all(|r| toys::in_hand_of(r, thing, pc))
    });
    (a, c, thing, pc)
}

#[test]
fn what_a_stranger_holds_is_not_drawn() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let dir = toys::Dir::new("safety", &[toys::item("Low", 0.0)]);
    let node = toys::node(&rt, &dir.0);
    let (mut a, mut c, thing, pc) = holding(&node, &dir);
    assert_eq!(toys::islands(&mut a), 1);
    a.world.resource_mut::<Safety>().friends_only = true;
    // C's island goes after one frame, and after the next the thing has no hand to be in.
    a.step(DT);
    a.step(DT);
    assert_eq!((remotes(&mut a).len(), toys::islands(&mut a)), (0, 0));
    a.world.resource_mut::<Safety>().friends_only = false;
    toys::until(&mut [&mut a, &mut c], "drawn again", |r| {
        toys::in_hand_of(r[0], thing, pc)
    });
}

/// How much `runtime`'s snapshot leaves out of the island at `at`.
fn left_out(runtime: &Runtime, at: [f32; 3]) -> f32 {
    let snapshot = runtime.world.resource::<Snapshot>();
    let entry = snapshot.islands.iter().find(|i| i.origin == at);
    entry.expect("in the snapshot").faded
}

/// How far the other one is from one's own root as `runtime` shows them, and what is left out of it, of its thing and of
/// the own avatar.
fn seen(runtime: &mut Runtime) -> (f32, [f32; 3]) {
    let own = runtime.world.resource::<Player>().island.expect("an island");
    let own = runtime.world.get::<Island>(own).expect("it is there").origin.pos;
    let mut others = runtime.world.query::<(&RemotePlayer, &Island)>();
    let other = others
        .iter(&runtime.world)
        .map(|(_, i)| i.origin.pos)
        .next()
        .expect("the other");
    let mut things = runtime.world.query::<(&Toy, &Island)>();
    let thing = things
        .iter(&runtime.world)
        .map(|(_, i)| i.origin.pos)
        .next()
        .expect("the thing");
    let all = [other, thing, own].map(|at| left_out(runtime, at));
    (length(sub(other, own)), all)
}

/// Walks `walker` towards `to`, a little with every step of all, until `done` with what the first one sees.
fn walk_to(all: [&mut Runtime; 2], to: [f32; 3], what: &str, done: impl Fn(f32, [f32; 3]) -> bool) {
    let [a, c] = all;
    toys::until(&mut [a, c], what, |r| {
        let pos = &mut r[1].world.resource_mut::<Player>().pos;
        let way = sub(to, *pos);
        *pos = add(*pos, scale(way, (0.02 / length(way).max(0.02)).min(1.0)));
        let (distance, faded) = seen(r[0]);
        assert_eq!(faded[2], 0.0, "one's own avatar");
        done(distance, faded)
    });
}

#[test]
fn who_comes_too_close_fades_out_with_what_is_held() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let dir = toys::Dir::new("space", &[toys::item("Low", 0.0)]);
    let node = toys::node(&rt, &dir.0);
    let (mut a, mut c, ..) = holding(&node, &dir);
    let own = a.world.resource::<Player>().pos;
    let (far, near) = (add(own, [3.0, 0.0, 0.0]), add(own, [0.1, 0.0, 0.0]));
    walk_to([&mut a, &mut c], far, "C is away", |distance, _| distance > 2.9);
    a.world.resource_mut::<Safety>().space = 1.0;
    a.step(DT);
    assert_eq!(seen(&mut a).1, [0.0; 3]);
    walk_to([&mut a, &mut c], near, "C and its thing are gone", |_, f| {
        f[0] == 1.0 && f[1] == 1.0
    });
    walk_to([&mut a, &mut c], far, "both are back", |distance, f| {
        distance > 2.9 && f == [0.0; 3]
    });
    // Switched off, whoever is near is drawn whole.
    walk_to([&mut a, &mut c], near, "gone again", |_, f| f[0] == 1.0);
    a.world.resource_mut::<Safety>().space = 0.0;
    a.step(DT);
    a.step(DT);
    assert_eq!(seen(&mut a).1, [0.0; 3]);
}

/// The names of the controls of the page that `way` leads to from the root, by how their names begin.
fn page(runtime: &Runtime, way: &[&str]) -> Vec<String> {
    let mut menu = runtime.world.resource::<ExpressionMenu>().shown().expect("a menu");
    for name in way {
        let control = menu.controls.iter().find(|c| c.name.starts_with(name)).expect(name);
        let ControlKind::SubMenu(next) = &control.kind else {
            panic!("{name} opens nothing")
        };
        menu = next;
    }
    menu.controls.iter().map(|c| c.name.clone()).collect()
}

#[test]
fn a_players_page_blocks_by_a_second_press_where_there_is_a_hub() {
    let (mut runtime, _framer, root) = with_menu(Talk::Open);
    for n in [3, 5] {
        let remote = Remote {
            who: Identity([n; 16]),
            ..Remote::default()
        };
        let players = &mut runtime.world.resource_mut::<Network>().players;
        players.insert(PlayerId(n.into()), remote);
    }
    let voice = (root, root - 2);
    let theirs = ["Voice", "Players", "Player 5"];
    walk(&mut runtime, &[voice, (7, 0), (2, 0)]);
    assert_eq!(page(&runtime, &theirs), ["Mute", "Volume", "Hide avatar"]);

    let (answer, answers) = std::sync::mpsc::channel::<Result<(), String>>();
    let (answers, asked) = (Mutex::new(answers), Arc::new(AtomicBool::new(false)));
    let sent = Arc::clone(&asked);
    let block = move |_| {
        sent.store(true, Ordering::Relaxed);
        answers.lock().expect("one at a time").recv().expect("an answer")
    };
    runtime.world.resource_mut::<Safety>().blocks_with(Arc::new(block));
    walk(&mut runtime, &[voice, (7, 0), (2, 0), (4, 3)]);
    assert_eq!(page(&runtime, &theirs), ["Mute", "Volume", "Hide avatar", "Block"]);
    let who = Identity([5; 16]);
    assert!(
        !runtime.world.resource::<Safety>().blocking(who),
        "one press asks nothing"
    );

    point(&mut runtime, 1, 0, true);
    point(&mut runtime, 1, 0, false);
    assert!(runtime.world.resource::<Safety>().blocking(who));
    assert_eq!(page(&runtime, &theirs)[3], "Blocking ...");

    answer.send(Err("no".into())).expect("asked");
    until(&mut [&mut runtime], "it failed", |r| {
        r[0].world.resource::<Safety>().refused(who)
    });
    runtime.step(DT);
    assert_eq!(page(&runtime, &theirs)[3], "Block (failed)");
    assert!(asked.load(Ordering::Relaxed));

    // Who is gone stays listed, and says so.
    runtime.world.resource_mut::<Network>().players.remove(&PlayerId(5));
    runtime.step(DT);
    assert_eq!(listed(&runtime), ["Player 5, 2 m, gone", "Player 3, 9 m"]);
}

#[test]
fn the_safety_page_sets_it_all_and_the_unseen_stay_listed() {
    let (mut runtime, _framer, root) = with_menu(Talk::Open);
    let who = |n: u8| Identity([n; 16]);
    for n in [3, 5, 7] {
        let mut remote = Remote {
            who: who(n),
            ..Remote::default()
        };
        // The third has no island.
        let far = Pose {
            root: Pose::root_from_metres([20.0, 0.0, 0.0]),
            ..Pose::default()
        };
        remote.buffer.push(1, 1, Box::new(far));
        let players = &mut runtime.world.resource_mut::<Network>().players;
        players.insert(PlayerId(n.into()), remote);
    }
    runtime.step(0.01);
    let safety = (root, root - 1);
    walk(&mut runtime, &[safety, (4, 0)]);
    walk(&mut runtime, &[safety, (4, 1), (3, 1)]);
    // Pressing the marked one again keeps it.
    point(&mut runtime, 3, 1, true);
    point(&mut runtime, 3, 1, false);
    let set = runtime.world.resource::<Safety>();
    assert!(set.friends_only && set.unseen(PlayerId(7)));
    assert_eq!(set.contacts, Who::Friends);

    let voice = (root, root - 2);
    walk(&mut runtime, &[voice, (7, 0)]);
    let all = [
        "Player 5, 2 m, hidden",
        "Player 3, 9 m, hidden",
        "Player 7, 20 m, hidden",
    ];
    assert_eq!(listed(&runtime), all);
    walk(&mut runtime, &[safety, (4, 0)]);
    assert!(!runtime.world.resource::<Safety>().friends_only);
    walk(&mut runtime, &[voice, (7, 0), (2, 0), (3, 2)]);
    let set = runtime.world.resource::<Safety>();
    assert!(set.hides(who(5)) && !set.hides(who(3)));
    walk(&mut runtime, &[voice, (7, 0)]);
    assert_eq!(listed(&runtime), ["Player 5, 2 m, hidden", "Player 3, 9 m"]);
    walk(&mut runtime, &[voice, (7, 0), (2, 0), (3, 2)]);
    assert!(!runtime.world.resource::<Safety>().hides(who(5)));

    // The personal space: its dial, straight down half of the way, and "Friends too".
    walk(&mut runtime, &[safety, (4, 3), (2, 0)]);
    let ring = Ring::new(SCREEN);
    runtime.world.resource_mut::<ExpressionMenu>().pointer = Pointer {
        pos: ring.at((ring.inner + ring.outer) / 2.0, std::f32::consts::PI),
        ..Pointer::default()
    };
    runtime.step(DT);
    let space = runtime.world.resource::<Safety>().space;
    assert!((space - 1.0).abs() < 0.02, "{space}");
    walk(&mut runtime, &[safety, (4, 3), (2, 1)]);
    let set = runtime.world.resource::<Safety>();
    assert!(set.friends_too);
    assert_eq!(set.space, space, "the dial keeps it");

    // Without a network there is nobody to be safe from.
    let mut alone = Runtime::default();
    player(&mut alone, &lean());
    alone.add_menu();
    alone.step(0.01);
    let menu = alone.world.resource::<ExpressionMenu>().shown().expect("a menu");
    assert!(menu.controls.iter().all(|c| c.name != "Safety"));
}
