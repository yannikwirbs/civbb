//! Touch on the player's hands (ADR 0136): the player's own hand senders pulse nothing; another avatar's sender on the
//! player's right hand pulses the right controller once, when the touch starts.

use civbb_client::Island;
use civbb_client::frame::Runtime;
use civbb_client::gamepad::Turning;
use civbb_client::package::Package;
use civbb_client::player::Player;
use civbb_client::touch::TOUCH_PULSE;
use civbb_client::vr::{Haptics, Steer, Vr};
use civbb_core::math::Pose;
use civbb_format::dynamics::{ContactSender, ContactShape, ContactVolume};
use civbb_format::hierarchy::HumanBone;

const DT: f32 = 1.0 / 60.0;

/// One frame: the pulses it asked for.
fn pulses(runtime: &mut Runtime) -> [Option<civbb_xr::Pulse>; 2] {
    runtime.world.resource_mut::<Haptics>().0 = [None; 2];
    runtime.step(DT);
    runtime.world.resource::<Haptics>().0
}

#[test]
fn another_avatars_contact_on_a_hand_pulses_that_hand() {
    let avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let right = (avatar.avatar().unwrap().humanoid.as_ref())
        .and_then(|h| h.node(HumanBone::RightHand))
        .unwrap();
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_headset(Vr::new(Turning::default(), Steer::Head));
    let player = runtime.spawn_package(&Package::new(avatar.clone(), Vec::new()), 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(player);
    // The lean avatar's senders sit on its own hands: they don't count.
    for _ in 0..3 {
        assert_eq!(pulses(&mut runtime), [None; 2]);
    }
    let island = runtime.world.get::<Island>(player).unwrap();
    assert_eq!(island.hands_touched(), Some([false; 2]));
    let hand = island.world()[right as usize].pos;

    // Another user's avatar whose only sender, a small hand on its root, sits on the player's right hand.
    let mut other = avatar;
    let root = other.hierarchy.nodes[0].rest.translation;
    other.contacts.senders = vec![ContactSender {
        volume: ContactVolume {
            node: 0,
            component: None,
            shape: ContactShape::Sphere { radius: 0.02 },
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        },
        tags: vec!["HandR".into(), "Hand".into()],
        local_only: false,
    }];
    let at = Pose {
        pos: std::array::from_fn(|k| hand[k] - root[k]),
        ..Pose::IDENTITY
    };
    runtime.spawn_package(&Package::new(other, Vec::new()), 1, false, at);
    assert_eq!(pulses(&mut runtime), [None, Some(TOUCH_PULSE)]);
    // Still touching: no new pulse.
    assert_eq!(pulses(&mut runtime), [None; 2]);
    let island = runtime.world.get::<Island>(player).unwrap();
    assert_eq!(island.hands_touched(), Some([false, true]));
}
