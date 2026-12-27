//! Names over the other players (ADR 0247): who has a plate, and what it says.

use std::sync::{Arc, Mutex};

use civbb_client::menu::{ExpressionMenu, Overlay};
use civbb_client::nameplates::Nameplates;
use civbb_client::net::remote::Library;
use civbb_client::net::{Network, Remote};
use civbb_client::package::Package;
use civbb_client::safety::Safety;
use civbb_client::voice::Talk;
use civbb_protocol::pose::Pose;
use civbb_protocol::{Identity, PlayerId};

use crate::voice_controls::{walk, with_menu};

#[test]
fn names_over_heads_follow_what_is_shown() {
    let (mut runtime, _framer, root) = with_menu(Talk::Open);
    let who = |n: u8| Identity([n; 16]);
    for (n, metres) in [(3, 9.0), (5, 2.0)] {
        let mut remote = Remote {
            who: who(n),
            ..Remote::default()
        };
        let pose = Pose {
            root: Pose::root_from_metres([metres, 0.0, 0.0]),
            ..Pose::default()
        };
        remote.buffer.push(1, 1, Box::new(pose));
        let players = &mut runtime.world.resource_mut::<Network>().players;
        players.insert(PlayerId(n.into()), remote);
    }
    let placeholder = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    runtime.add_remotes(Library::new(placeholder, None));
    // Answers when told to, and knows one of the two.
    let (tell, told) = std::sync::mpsc::channel::<()>();
    let told = Mutex::new(told);
    runtime.add_names(Arc::new(move |_| {
        told.lock().expect("one question").recv().expect("told to");
        Ok(vec![(Identity([5; 16]), "Ben".into())])
    }));
    let named = |runtime: &mut civbb_client::frame::Runtime| {
        runtime.step(0.01);
        let plates = &runtime.world.resource::<Overlay>().plates;
        plates.iter().map(|p| p.name().to_owned()).collect::<Vec<_>>()
    };
    // From far to near.
    assert_eq!(named(&mut runtime), ["Player 3", "Player 5"]);
    tell.send(()).expect("it waits");
    let start = std::time::Instant::now();
    while named(&mut runtime) != ["Player 3", "Ben"] {
        assert!(start.elapsed().as_secs() < 20, "no name");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    runtime.world.resource_mut::<Safety>().friends_only = true;
    // The island goes between this frame and the next.
    named(&mut runtime);
    assert!(named(&mut runtime).is_empty(), "unseen");
    runtime.world.resource_mut::<Safety>().friends_only = false;
    named(&mut runtime);
    runtime.world.resource_mut::<Safety>().hide(who(5), true);
    named(&mut runtime);
    assert_eq!(named(&mut runtime), ["Player 3", "Ben"], "a stand-in keeps its name");

    // "Names", the third on the safety page.
    let names = [(root, root - 1), (4, 2)];
    walk(&mut runtime, &names);
    assert!(!runtime.world.resource::<Nameplates>().on);
    assert!(named(&mut runtime).is_empty(), "switched off");
    walk(&mut runtime, &names);
    assert_eq!(named(&mut runtime).len(), 2);

    runtime.world.resource_mut::<ExpressionMenu>().covered = true;
    assert!(named(&mut runtime).is_empty(), "under the start screen");
}
