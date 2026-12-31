//! The controllers' talk button on the frame schedule (ADR 0170): it holds the microphone open or mutes and unmutes an
//! open one, walking or in the menu, and what the overlay shows is what the voice thread was told. No node: the
//! connection is never made.

use civbb_audio::mixer::mixer;
use civbb_client::extract::Snapshot;
use civbb_client::frame::Runtime;
use civbb_client::menu::{ExpressionMenu, Overlay};
use civbb_client::net::{Connect, Link, Network};
use civbb_client::package::Package;
use civbb_client::player::{Input, Player};
use civbb_client::voice::{Talk, Voice};
use civbb_client::vr::{HeadsetPoses, Vr};
use civbb_core::math::Pose;
use civbb_protocol::InstanceId;
use civbb_xr::{Poses, xr};

/// A VR player with the menu and `talk`, connected to nothing.
fn player(talk: Talk) -> Runtime {
    let mut link = Link::connect(Connect {
        addr: "127.0.0.1:9".parse().expect("address"),
        certificate: Vec::new(),
        place: InstanceId(1).into(),
    })
    .expect("network thread");
    let voice = Voice::start(link.voice().expect("a line"), mixer().0, None, talk).expect("a thread");
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.extract_to_snapshot();
    runtime.add_headset(Vr::default());
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.add_network(link);
    runtime.add_voice(voice);
    runtime
}

/// A frame with the talk button down or not and the left stick forward, the key up as the viewer writes it: what is
/// shown. The voice thread was told the same.
fn frame(runtime: &mut Runtime, talk: bool, menu: bool) -> Option<bool> {
    let mut input = runtime.world.resource_mut::<Input>();
    (input.forward, input.right, input.talk) = (0.0, 0.0, false);
    let mut head = xr::Posef::IDENTITY;
    head.position.y = 1.6;
    runtime.world.insert_resource(HeadsetPoses(Poses {
        head: Some(head),
        sticks: [[0.0, 1.0], [0.0; 2]],
        talk,
        menu,
        ..Poses::default()
    }));
    runtime.step(1.0 / 60.0);
    let shown = runtime.world.resource::<Overlay>().microphone;
    let open = runtime.world.resource::<Voice>().open();
    assert_eq!(shown.unwrap_or(false), open);
    // What other avatars' animators see of the player.
    assert_eq!(runtime.world.resource::<Player>().muted, !open);
    shown
}

/// What is shown after each frame of a press of two frames, twice.
fn presses(runtime: &mut Runtime) -> Vec<Option<bool>> {
    let talk = [false, true, true, false, true, true, false];
    talk.map(|t| frame(runtime, t, false)).to_vec()
}

#[test]
fn the_talk_button_holds_the_microphone_open() {
    let mut runtime = player(Talk::Push);
    let held = [false, true, true, false, true, true, false].map(Some);
    assert_eq!(presses(&mut runtime), held);
    assert!(runtime.world.resource::<Player>().pos[2] > 0.1, "it walks meanwhile");
    // The same with the menu open.
    frame(&mut runtime, false, true);
    assert!(runtime.world.resource::<ExpressionMenu>().radial.is_open());
    assert_eq!(presses(&mut runtime), held);
    assert!(runtime.world.resource::<ExpressionMenu>().radial.is_open());
}

#[test]
fn the_talk_button_mutes_and_unmutes_an_open_microphone() {
    let mut runtime = player(Talk::Open);
    let toggled = [true, false, false, false, true, true, true].map(Some);
    assert_eq!(presses(&mut runtime), toggled);
    // While no frames run nothing is sent; the next one goes back to what it was.
    runtime.world.resource::<Voice>().pause();
    assert!(!runtime.world.resource::<Voice>().open());
    assert_eq!(frame(&mut runtime, false, false), Some(true));
    assert_eq!(frame(&mut runtime, true, false), Some(false));
    runtime.world.resource::<Voice>().pause();
    assert_eq!(frame(&mut runtime, false, false), Some(false));
}

#[test]
fn a_microphone_that_is_never_opened_shows_nothing() {
    let mut runtime = player(Talk::Off);
    assert_eq!(presses(&mut runtime), [None; 7]);
}

/// A moderator has the player muted for everybody (ADR 0233): nothing is sent whatever is pressed, the icon and the menu say so, and when
/// it ends nobody but the player turns an open microphone on.
#[test]
fn a_muted_player_sends_nothing_and_an_open_microphone_stays_off_after_it() {
    let silence = |runtime: &mut Runtime, muted| runtime.world.resource_mut::<Network>().muted = muted;
    let silenced = |runtime: &Runtime| {
        let silenced = runtime.world.resource::<Overlay>().silenced;
        assert_eq!(runtime.world.resource::<Snapshot>().overlay.silenced, silenced, "drawn");
        silenced
    };
    for (talk, after) in [
        (Talk::Open, [false, true, true, true, false, false, false]),
        (Talk::Push, [false, true, true, false, true, true, false]),
    ] {
        let mut runtime = player(talk);
        assert_eq!(frame(&mut runtime, false, false), Some(talk == Talk::Open));
        assert!(!silenced(&runtime));
        silence(&mut runtime, true);
        assert_eq!(presses(&mut runtime), [Some(false); 7]);
        assert!(silenced(&runtime));
        // The menu's switch does no more than the key.
        runtime.world.resource_mut::<Voice>().mute(false);
        assert_eq!(frame(&mut runtime, false, false), Some(false));
        silence(&mut runtime, false);
        assert_eq!(presses(&mut runtime), after.map(Some));
        assert!(!silenced(&runtime));
    }
    let mut runtime = player(Talk::Off);
    silence(&mut runtime, true);
    assert_eq!(presses(&mut runtime), [None; 7]);
}
