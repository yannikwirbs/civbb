//! Blocking with a real hub and node (#326, ADR 0245): from the instance menu and a friend's page, and lifting it on the start
//! screen.

use std::sync::Arc;
use std::time::{Duration, Instant};

use civbb_audio::mixer::mixer;
use civbb_client::frame::Runtime;
use civbb_client::hearing::Hearing;
use civbb_client::menu::ExpressionMenu;
use civbb_client::net::names::{self as naming, Names};
use civbb_client::net::remote::Library;
use civbb_client::net::{Link, Network, Status, ticket};
use civbb_client::safety::{self, People};
use civbb_client::start::{Field, Page, files};
use civbb_format::expressions::{ControlKind, Menu};
use civbb_hub_client::{Hub, Kind, device_key};
use civbb_protocol::{Identity, InstanceId};

use super::{Folder, Player, WAIT, find, hub, read};
use crate::remote::{lean, remotes};
use crate::voice_controls::{SCREEN, player, walk};

/// A player of `hub`'s instance, with the menu, and the voice page on it that lists the others.
fn inside(hub: &Arc<Hub>, id: InstanceId) -> Runtime {
    let package = lean();
    let mut runtime = Runtime::default();
    player(&mut runtime, &package);
    runtime.add_menu();
    runtime.world.resource_mut::<ExpressionMenu>().screen = SCREEN;
    runtime.world.insert_resource(Hearing::new(mixer().0));
    let connect = ticket::connect(hub.ticket(id).expect("a ticket")).expect("the node");
    runtime.add_network(Link::renewing(connect, ticket::renewal(Arc::clone(hub), id)).expect("a network thread"));
    runtime.add_people(People {
        me: None,
        names: naming::from_hub(Arc::clone(hub), id),
        friends: safety::from_hub(Arc::clone(hub)),
        block: safety::blocker(Arc::clone(hub)),
    });
    runtime.add_remotes(Library::new(package, None));
    runtime
}

/// Steps both until `done`.
fn until(both: &mut [Runtime; 2], what: &str, done: impl Fn(&mut Runtime) -> bool) {
    let (start, mut last) = (Instant::now(), Instant::now());
    while !both.iter_mut().all(&done) {
        assert!(start.elapsed() < WAIT, "not {what} in time");
        std::thread::sleep(Duration::from_millis(5));
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        both.iter_mut().for_each(|r| _ = r.step(dt));
    }
}

/// Joined, the other one is there with an island and has a name.
fn sees_the_other(runtime: &mut Runtime) -> bool {
    let there = remotes(runtime).len() == 1;
    let names = runtime.world.resource::<Names>();
    let players = &runtime.world.resource::<Network>().players;
    there && players.len() == 1 && players.values().all(|r| names.of(r.who).is_some())
}

/// Walks the menu by how the controls' names begin.
fn menu(runtime: &mut Runtime, names: &[&str]) {
    walk(runtime, &[]);
    let mut page: &Menu = runtime.world.resource::<ExpressionMenu>().shown().expect("a menu");
    let mut way = Vec::new();
    for name in names {
        let found = page.controls.iter().position(|c| c.name.starts_with(name));
        let all: Vec<_> = page.controls.iter().map(|c| &c.name).collect();
        let i = found.unwrap_or_else(|| panic!("no {name:?} among {all:?}"));
        way.push((page.controls.len(), i));
        if let ControlKind::SubMenu(next) = &page.controls[i].kind {
            page = next;
        }
    }
    walk(runtime, &way);
}

#[test]
fn a_block_from_the_menu_parts_two_players_until_it_is_lifted() {
    let (server, _homes) = hub("start-block");
    let address = format!("http://{}", server.address);
    let folders = ["block-anna", "block-ben", "block-clara"].map(Folder::new);
    let [anna, ben, clara] = [(0, "Anna"), (1, "Ben"), (2, "Clara")].map(|(i, name)| {
        let key = files::key(&folders[i].0)
            .and_then(|path| device_key(&path))
            .expect("a key");
        let hub = Arc::new(Hub::new(&address, key).expect("a hub"));
        hub.register(name, &server.invite()).expect("an account");
        hub
    });
    // The instance is a third one's: from the own one the other would be put out.
    let id = clara.open_instance(Kind::Public).expect("opened").id;
    let mut both = [inside(&anna, id), inside(&ben, id)];
    until(&mut both, "both see each other", sees_the_other);
    let who: Identity = both[0]
        .world
        .resource::<Network>()
        .players
        .values()
        .next()
        .expect("Ben")
        .who;

    menu(&mut both[0], &["Voice", "Players", "Ben", "Block", "Yes, block"]);
    until(&mut both, "both lose the other", |r| {
        remotes(r).is_empty() && r.world.resource::<Network>().players.is_empty()
    });
    for runtime in &both {
        assert!(matches!(runtime.world.resource::<Network>().status, Status::Joined(_)));
    }
    assert!(!both[0].world.resource::<safety::Safety>().refused(who));

    files::keep_hub(&folders[0].0, &address);
    let mut screen = Player::new(&folders[0].0);
    screen.settle();
    screen.press("Friends");
    screen.press("Blocked");
    screen.press("Ben");
    screen.press("Lift the block of Ben");
    screen.says("You have blocked nobody at this hub.");
    until(&mut both, "both see each other again", sees_the_other);
}

#[test]
fn who_asks_to_be_friends_can_be_blocked_from_the_page() {
    let (server, _homes) = hub("start-block-asked");
    let address = format!("http://{}", server.address);
    let folders = ["asked-anna", "asked-ben"].map(Folder::new);
    let [mut anna, mut ben] = folders.each_ref().map(|f| Player::new(&f.0));
    anna.register(&address, "Anna", &server.invite());
    ben.register(&address, "Ben", &server.invite());
    ben.press("Friends");
    ben.write(Field::Friend, "Anna");
    ben.press("Ask to be friends");
    ben.says("You asked Anna.");

    anna.press("Friends");
    anna.press("Ben");
    anna.press("Block");
    anna.says("Ben is not told.");
    anna.press("Yes, block Ben");
    assert_eq!(anna.start.page(), Page::Friends, "{}", read(&anna.start));
    anna.says("You have no friends at this hub yet");
    anna.press("Blocked");
    anna.says("Ben: blocked");

    ben.write(Field::Friend, "Anna");
    let ask = find(&ben.start, "Ask to be friends");
    ben.start.act(ask);
    ben.settle();
    ben.says("The hub does not have it.");
    ben.press("Back");
    ben.press("Friends");
    ben.says("You have no friends at this hub yet");
    anna.press("Back");
    anna.press("Back");
    anna.press("Friends");
    anna.says("You have no friends at this hub yet");
}
