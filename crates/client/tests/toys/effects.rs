//! Items that change the view (ADR 0255): only of who holds or wears them, not what another put on somebody, and every way out ends
//! it at once.

use civbb_client::effects::Effects;
use civbb_client::menu::Overlay;
use civbb_format::BlobId;
use civbb_format::item::{Effects as Does, Image};
use civbb_format::material::{ColorSpace, ImageFormat, Texture};

use super::dress::takes_a_hat;
use super::*;

/// The plain box as something to wear on the head that changes the view.
fn drugged() -> Document {
    let mut item = worn("Dream", For::Head);
    if let Role::Item(i) = &mut item.role {
        i.effects = Some(Does {
            hue: 0.3,
            hue_speed: 0.5,
            grey: 0.8,
            wobble: 0.5,
            blur: 0.5,
            blocks: 0.0,
            edges: 1.0,
            waves: 4.0,
            wobble_speed: 0.5,
            image: Some(Image {
                texture: 0,
                opacity: 1.0,
                size: 0.5,
                spin: 1.0,
                pulse: 0.5,
                zoom: 0.5,
                speed: 1.0,
            }),
        });
    }
    item.textures = vec![Texture {
        name: "stars".into(),
        format: ImageFormat::Png,
        color_space: ColorSpace::Srgb,
        blob: BlobId::of(TEXTURE),
    }];
    item
}

/// Whether the view is changed at all: the scene, or an image over it.
fn on(runtime: &Runtime) -> bool {
    !runtime.world.resource::<Effects>().0.is_none() || pictured(runtime)
}

fn pictured(runtime: &Runtime) -> bool {
    runtime.world.resource::<Overlay>().image.is_some()
}

fn toggle(runtime: &mut Runtime) {
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    runtime.step(DT);
}

/// Has the right hand take what lies there, and waits until the view has changed.
fn takes(runtime: &mut Runtime) {
    until(&mut [&mut *runtime], "it is the right hand's target", |r| {
        r[0].world.resource::<Toys>().targets()[1].is_some()
    });
    take(runtime, 1);
    pass(runtime, 0.5);
    assert!(matches!(things(runtime)[0].spot, Spot::Held { .. }));
    assert!(on(runtime), "held, it changes the view");
    assert!(pictured(runtime), "with its image");
}

/// Makes one, without the menu, and takes it.
fn gets_one(runtime: &mut Runtime) {
    runtime.world.resource_mut::<Toys>().make(0);
    until(&mut [&mut *runtime], "it is shown", |r| islands(r[0]) == 1);
    takes(runtime);
}

/// Puts down what the right hand holds and takes it again.
fn takes_again(runtime: &mut Runtime) {
    take(runtime, 1);
    pass(runtime, 2.0);
    assert!(!on(runtime), "let go of, it is over");
    takes(runtime);
}

/// Alone, in orbit view, which takes what is near.
fn alone(dir: &Dir) -> Runtime {
    let mut runtime = runtime(Some(&dir.0), None, false);
    until(&mut [&mut runtime], "the folder is read", |r| offered(r[0]) == 1);
    runtime.world.resource_mut::<Player>().view = View::Orbit;
    runtime.step(DT);
    runtime
}

/// Ends the effects the player's way and checks that they stay away while the thing is held.
fn stays_off(runtime: &mut Runtime) {
    pass(runtime, 3.0);
    assert!(!on(runtime), "stopped, it does not come back");
    assert!(
        matches!(things(runtime)[0].spot, Spot::Held { .. }),
        "and stays in hand"
    );
}

#[test]
fn what_is_held_changes_the_view_until_it_is_let_go_of_or_stopped() {
    let dir = Dir::new("effects", &[drugged()]);
    let mut runtime = alone(&dir);
    assert!(!on(&runtime));
    gets_one(&mut runtime);
    let early = runtime.world.resource::<Effects>().0;
    pass(&mut runtime, 1.5);
    let late = runtime.world.resource::<Effects>().0;
    assert!(late.grey > early.grey && late.edges > early.edges, "{early:?} {late:?}");
    takes_again(&mut runtime);

    runtime.world.resource_mut::<Toys>().stop_effects();
    runtime.step(DT);
    assert!(!on(&runtime));
    stays_off(&mut runtime);
    takes_again(&mut runtime);

    // Put away and made anew.
    open_items(&mut runtime);
    press(&mut runtime, 5, 0);
    toggle(&mut runtime);
    pass(&mut runtime, 2.0);
    assert!(!on(&runtime) && things(&runtime).is_empty());
    gets_one(&mut runtime);
}

#[test]
fn the_menus_button_and_dial_and_every_state_of_the_menu_leave_a_way_out() {
    let dir = Dir::new("effects-menu", &[drugged()]);
    let mut runtime = alone(&dir);
    gets_one(&mut runtime);
    // Closed, open at the root, on a page, and with the dial held.
    for state in 0..4 {
        match state {
            0 => {}
            1 => toggle(&mut runtime),
            _ => {
                open_items(&mut runtime);
                if state == 3 {
                    press(&mut runtime, 5, 2);
                    press(&mut runtime, 2, 0);
                }
            }
        }
        assert!(on(&runtime), "{state}");
        runtime.world.resource_mut::<Toys>().stop_effects();
        runtime.step(DT);
        assert!(!on(&runtime), "{state}");
        stays_off(&mut runtime);
        // A dial and two pages at most are left before the menu is closed.
        while runtime.world.resource::<ExpressionMenu>().radial.is_open() {
            runtime.world.resource_mut::<ExpressionMenu>().pointer.back = true;
            runtime.step(DT);
        }
        takes_again(&mut runtime);
    }

    open_items(&mut runtime);
    press(&mut runtime, 5, 2);
    press(&mut runtime, 2, 1);
    assert!(!on(&runtime), "the menu's button");
    stays_off(&mut runtime);

    let ring = Ring::new(SCREEN);
    for value in [0.75f32, 0.25] {
        press(&mut runtime, 2, 0);
        let pos = ring.at(ring.outer, value * std::f32::consts::TAU);
        runtime.world.resource_mut::<ExpressionMenu>().pointer = Pointer {
            pos,
            ..Pointer::default()
        };
        runtime.step(DT);
        let strength = runtime.world.resource::<Toys>().effect_strength();
        assert!((strength - value).abs() < 0.01, "{strength} for {value}");
        press(&mut runtime, 2, 0);
    }
}

#[test]
fn in_vr_the_right_sticks_click_ends_it_and_one_handed_that_hands() {
    let dir = Dir::new("effects-vr", &[drugged()]);
    // The headset's sticks only; what is taken is taken by the keys.
    let mut runtime = alone(&dir);
    gets_one(&mut runtime);
    for (one_handed, hand) in [(None, 1), (Some(0), 0), (Some(1), 1)] {
        let mut vr = Vr::default();
        vr.one_handed = one_handed;
        runtime.world.insert_resource(vr);
        let click = |runtime: &mut Runtime, hand: usize| {
            let mut poses = Poses::default();
            poses.clicks[hand] = true;
            runtime.world.insert_resource(HeadsetPoses(poses));
            runtime.step(DT);
            runtime.world.insert_resource(HeadsetPoses(Poses::default()));
            runtime.step(DT);
        };
        // The other stick's click is for other things.
        click(&mut runtime, 1 - hand);
        assert!(on(&runtime), "{one_handed:?}");
        click(&mut runtime, hand);
        assert!(!on(&runtime), "{one_handed:?}");
        stays_off(&mut runtime);
        // One-handed, the click opened the menu too.
        while runtime.world.resource::<ExpressionMenu>().radial.is_open() {
            toggle(&mut runtime);
        }
        runtime.world.remove_resource::<HeadsetPoses>();
        runtime.world.remove_resource::<Vr>();
        takes_again(&mut runtime);
    }
}

#[test]
fn only_the_holder_sees_it_and_what_another_put_on_one_waits_for_the_hand() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let dir = Dir::new("effects-node", &[drugged()]);
    let node = node(&rt, &dir.0);
    let avatars = [(1.0, 0.3), (1.2, 0.3)].map(|(size, width)| named(headed(size, width)));
    let folder = Some(dir.0.as_path());
    let mut a = runtime_as(&avatars[0], &avatars, folder, Some(link(&node)), false);
    let mut b = runtime_as(&avatars[1], &avatars, folder, Some(link(&node)), false);
    until(&mut [&mut a, &mut b], "both see each other and the items", |r| {
        r.iter_mut().all(|r| {
            let mut q = r.world.query::<&RemotePlayer>();
            let others = q.iter(&r.world).filter(|r| r.avatar.is_some()).count();
            offered(r) == 1 && others == 1 && r.world.resource::<Network>().sent > 0
        })
    });
    let (pa, pb) = (me(&a).expect("joined"), me(&b).expect("joined"));
    for r in [&mut a, &mut b] {
        r.world.resource_mut::<Player>().view = View::Orbit;
        r.step(DT);
    }
    takes_a_hat(&mut [&mut a, &mut b], pa);
    until(&mut [&mut a, &mut b], "A's view changes", |r| {
        on(r[0]) && pictured(r[0])
    });
    assert!(!on(&b));

    let who = b.world.resource::<Network>().players.get(&pa).expect("there").who;
    b.world.resource_mut::<Toys>().let_dress(pa, who, true);
    until(&mut [&mut a, &mut b], "A may", |r| {
        let dressing = &r[0].world.resource::<Network>().things.dressing;
        dressing.get(&pb).is_some_and(|d| d.lets)
    });
    a.world.resource_mut::<Toys>().dress(pb);
    until(&mut [&mut a, &mut b], "it is on B's head and over for A", |r| {
        let worn = |t: &Thing| matches!(t.spot, Spot::Worn { by, .. } if by == pb);
        r.iter().all(|r| things(r).iter().any(worn)) && !on(r[0])
    });
    pass(&mut b, 2.0);
    assert!(!on(&b), "put on by another");

    b.world.resource_mut::<Toys>().take_off(Part::Head);
    until(&mut [&mut a, &mut b], "B takes it off and can reach it", |r| {
        matches!(things(r[1])[0].spot, Spot::Lying(_)) && r[1].world.resource::<Toys>().targets()[1].is_some()
    });
    assert!(!on(&b));
    take(&mut b, 1);
    until(&mut [&mut a, &mut b], "in B's hand it changes B's view", |r| on(r[1]));
    assert!(!on(&a));
}
