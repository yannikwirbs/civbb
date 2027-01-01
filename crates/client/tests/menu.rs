//! The expression menu on the frame schedule (ADR 0117): simulated mouse input opens the lean corpus avatar's menu,
//! enters its page of toggles and flips one, which the avatar's animator then applies; the extract step hands the
//! drawn menu to the renderer. A stick does the same (#158); the client's locomotion page sets floor poses and flight
//! (ADR 0121), and in VR one-handed mode and the comfort modes (ADR 0131).

use civbb_client::extract::Snapshot;
use civbb_client::frame::Runtime;
use civbb_client::menu::ExpressionMenu;
use civbb_client::package::Package;
use civbb_client::player::{Player, View};
use civbb_core::math::Pose;
use civbb_format::expressions::ControlKind;
use civbb_ui::draw::Texture;
use civbb_ui::radial::{Pointer, Ring};

const DT: f32 = 1.0 / 60.0;
const SCREEN: [f32; 2] = [1280.0, 720.0];

/// A press on sector `i` of `n`.
fn press_on(n: usize, i: usize) -> Pointer {
    let ring = Ring::new(SCREEN);
    Pointer {
        pos: ring.at((ring.inner + ring.outer) / 2.0, Ring::middle(n, i)),
        press: true,
        ..Default::default()
    }
}

/// A stick pushed 0.8 of the way towards sector `i` of `n`.
fn stick_to(n: usize, i: usize) -> [f32; 2] {
    let a = Ring::middle(n, i);
    [0.8 * a.sin(), 0.8 * a.cos()]
}

/// A frame with the stick at `stick`, pressing or not.
fn point(runtime: &mut Runtime, stick: [f32; 2], press: bool) {
    let mut m = runtime.world.resource_mut::<ExpressionMenu>();
    // The mouse sits elsewhere: the stick decides.
    m.pointer = Pointer {
        pos: [0.0; 2],
        press,
        ..Default::default()
    };
    m.stick = Some(stick);
    runtime.step(DT);
}

#[test]
fn in_orbit_view_the_menu_moves_aside_and_is_pressed_there() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<ExpressionMenu>().screen = SCREEN;
    runtime.step(DT);
    let shift = |runtime: &mut Runtime| runtime.world.resource_mut::<ExpressionMenu>().shift(1);
    assert!(closes(&mut runtime, View::Orbit, 0), "in the middle at first");
    shift(&mut runtime);
    shift(&mut runtime);
    let ring = Ring::beside(SCREEN, 1);
    assert!(ring.center[0] - ring.outer > SCREEN[0] / 2.0 && ring.center[0] + ring.outer < SCREEN[0]);
    assert!(closes(&mut runtime, View::Orbit, 1), "at the right edge");
    assert!(!closes(&mut runtime, View::Orbit, 0), "no longer in the middle");
    assert!(
        closes(&mut runtime, View::Third, 0),
        "other views keep it in the middle"
    );
}

/// Whether a press in the middle of the ring at `side` meets the centre disc, which closes the menu just opened.
fn closes(runtime: &mut Runtime, view: View, side: i8) -> bool {
    runtime.world.resource_mut::<Player>().view = view;
    let mut m = runtime.world.resource_mut::<ExpressionMenu>();
    m.radial = Default::default();
    m.toggle = true;
    m.pointer = Pointer {
        pos: Ring::beside(SCREEN, side).center,
        press: true,
        ..Default::default()
    };
    runtime.step(DT);
    !runtime.world.resource::<ExpressionMenu>().radial.is_open()
}

#[test]
fn a_stick_enters_a_page_and_flips_a_toggle() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let root = &package.avatar.avatar().unwrap().expressions.as_ref().unwrap().menu;
    let ControlKind::SubMenu(page) = &root.controls[0].kind else {
        panic!("the root holds pages of toggles")
    };
    // The client appends its locomotion page (ADR 0121).
    let (pages, toggles) = (root.controls.len() + 1, page.controls.len());
    let entry = page.controls[0].parameter.unwrap() as usize;
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<ExpressionMenu>().screen = SCREEN;
    runtime.step(DT);
    let before = runtime.islands()[0].params()[entry];
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    // Centred, a press hovers the centre disc: back, which on the root page closes the menu.
    point(&mut runtime, [0.0; 2], false);
    point(&mut runtime, [0.1, 0.0], true);
    assert!(!runtime.world.resource::<ExpressionMenu>().radial.is_open());
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    point(&mut runtime, stick_to(pages, 0), true);
    point(&mut runtime, stick_to(toggles, 0), false);
    assert_eq!(
        runtime.islands()[0].params()[entry],
        before,
        "pointing alone flips nothing"
    );
    point(&mut runtime, stick_to(toggles, 0), true);
    assert_eq!(runtime.islands()[0].params()[entry], 1.0 - before);
    assert!(runtime.world.resource::<ExpressionMenu>().radial.is_open());
}

#[test]
fn the_mouse_opens_the_menu_and_flips_a_toggle() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let avatar = &package.avatar;
    let root = &avatar
        .avatar()
        .unwrap()
        .expressions
        .as_ref()
        .expect("lean has a menu")
        .menu;
    let ControlKind::SubMenu(page) = &root.controls[0].kind else {
        panic!("the root holds pages of toggles")
    };
    let (toggle, pages, toggles) = (&page.controls[0], root.controls.len() + 1, page.controls.len());
    assert_eq!(toggle.kind, ControlKind::Toggle);
    let entry = toggle.parameter.unwrap() as usize;
    let node = (avatar.hierarchy.nodes.iter())
        .position(|n| n.name == avatar.state.entries[entry].name)
        .expect("each toggle is named after its node");

    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.extract_to_snapshot();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<ExpressionMenu>().screen = SCREEN;
    runtime.step(DT);
    let before = runtime.islands()[0].active()[node];
    assert!(
        runtime.world.resource::<Snapshot>().overlay.list.vertices.is_empty(),
        "closed"
    );

    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    runtime.step(DT);
    assert!(runtime.world.resource::<ExpressionMenu>().radial.is_open());
    runtime.world.resource_mut::<ExpressionMenu>().pointer = press_on(pages, 0);
    runtime.step(DT);
    runtime.world.resource_mut::<ExpressionMenu>().pointer = press_on(toggles, 0);
    for _ in 0..5 {
        runtime.step(DT);
    }
    let island = &runtime.islands()[0];
    assert_eq!(island.params()[entry], if before { 0.0 } else { 1.0 });
    assert_eq!(island.active()[node], !before, "the animator applied the toggle");
    let overlay = &runtime.world.resource::<Snapshot>().overlay;
    assert!(
        overlay.list.vertices.iter().any(|v| v.texture == Texture::None),
        "the ring is drawn"
    );
    assert_eq!(overlay.icons, Some(e.to_bits()));

    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    runtime.step(DT);
    assert!(!runtime.world.resource::<ExpressionMenu>().radial.is_open());
    assert!(runtime.world.resource::<Snapshot>().overlay.list.vertices.is_empty());
    assert_eq!(runtime.islands()[0].active()[node], !before, "toggles outlast the menu");
}

#[test]
fn the_locomotion_page_sets_floor_poses_and_flight() {
    use civbb_anim::defaults::POSE;
    use civbb_client::player::{FloorPose, WorldRules};
    use civbb_format::state::{Entry, EntryKind};
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    avatar.state.entries.push(Entry::new(POSE, EntryKind::Int, 0.0));
    let entry = avatar.state.find(POSE).unwrap() as usize;
    let pages = avatar
        .avatar()
        .unwrap()
        .expressions
        .as_ref()
        .unwrap()
        .menu
        .controls
        .len()
        + 1;
    let package = Package::new(avatar, Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.world.insert_resource(WorldRules {
        flight: true,
        ..Default::default()
    });
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<ExpressionMenu>().screen = SCREEN;
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    runtime.step(DT);
    // The locomotion page is the root's last: stand, sit, lie down, fly, the vignette (ADR 0131).
    let press = |runtime: &mut Runtime, n, i| {
        runtime.world.resource_mut::<ExpressionMenu>().pointer = press_on(n, i);
        runtime.step(DT);
    };
    press(&mut runtime, pages, pages - 1);
    for (i, want) in [(1, Some(FloorPose::Sitting)), (2, Some(FloorPose::Lying)), (0, None)] {
        press(&mut runtime, 7, i);
        assert_eq!(runtime.world.resource::<Player>().floor_pose, want);
        assert_eq!(
            runtime.islands()[0].params()[entry],
            FloorPose::value(want),
            "as the keys write it"
        );
    }
    // The menu ends a pose outside of `Player::step`: who looked aside stands facing there.
    press(&mut runtime, 7, 1);
    runtime.world.resource_mut::<Player>().aside = 0.8;
    press(&mut runtime, 7, 0);
    runtime.step(DT);
    let p = *runtime.world.resource::<Player>();
    assert!((p.yaw - 0.8).abs() < 1e-5 && p.aside == 0.0, "{} {}", p.yaw, p.aside);
    press(&mut runtime, 7, 3);
    assert!(runtime.world.resource::<Player>().flying);
    press(&mut runtime, 7, 3);
    assert!(!runtime.world.resource::<Player>().flying);
    // A world without flight drops Fly from the open page: four sectors left.
    runtime.world.insert_resource(WorldRules {
        flight: false,
        ..Default::default()
    });
    press(&mut runtime, 6, 2);
    assert_eq!(runtime.world.resource::<Player>().floor_pose, Some(FloorPose::Lying));
}

/// The locomotion page of a world with a mirror switches it with each press, held or not (ADR 0174).
#[test]
fn the_locomotion_page_switches_the_mirror() {
    use civbb_client::mirror::Mirror;
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let pages = package.avatar.avatar().unwrap().expressions.as_ref().unwrap();
    let pages = pages.menu.controls.len() + 1;
    let [center, right, up] = civbb_corpus::world::MIRROR;
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.world.insert_resource(Mirror {
        surface: civbb_render::Surface { center, right, up },
        on: false,
        faced: None,
    });
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<ExpressionMenu>().screen = SCREEN;
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    runtime.step(DT);
    let press = |runtime: &mut Runtime, n, i| {
        runtime.world.resource_mut::<ExpressionMenu>().pointer = press_on(n, i);
        for _ in 0..3 {
            runtime.step(DT);
        }
        runtime.world.resource_mut::<ExpressionMenu>().pointer.release = true;
        runtime.step(DT);
        runtime.world.resource::<Mirror>().on
    };
    assert!(!press(&mut runtime, pages, pages - 1));
    // The vignette, then the mirror.
    assert!(press(&mut runtime, 4, 1));
    assert!(!press(&mut runtime, 4, 1));
}

/// A play-space pose at `pos` turned by `rot`.
fn posef(pos: [f32; 3], rot: [f32; 4]) -> civbb_xr::xr::Posef {
    use civbb_xr::xr;
    xr::Posef {
        orientation: xr::Quaternionf {
            x: rot[0],
            y: rot[1],
            z: rot[2],
            w: rot[3],
        },
        position: xr::Vector3f {
            x: pos[0],
            y: pos[1],
            z: pos[2],
        },
    }
}

/// The pointing controller ticks when the ray moves onto another sector and pulses on a press (ADR 0133); the ray and
/// its hit are drawn (ADR 0145).
#[test]
fn in_vr_the_menu_opens_on_a_panel_and_a_ray_flips_a_toggle() {
    use civbb_client::menu::{HOVER_PULSE, PANEL, PANEL_DISTANCE, PANEL_WIDTH, PRESS_PULSE, RAY_LENGTH};
    use civbb_client::vr::{Haptics, HeadsetPoses, Vr};
    use civbb_core::math::{add, from_to, length, mul, normalize, rotate, scale, sub};
    use civbb_xr::{Fingers, Poses};

    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let root = &package.avatar.avatar().unwrap().expressions.as_ref().unwrap().menu;
    let ControlKind::SubMenu(page) = &root.controls[0].kind else {
        panic!("the root holds pages of toggles")
    };
    // The client appends its locomotion page (ADR 0121).
    let (pages, toggles) = (root.controls.len() + 1, page.controls.len());
    let entry = page.controls[0].parameter.unwrap() as usize;
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.add_headset(Vr::default());
    runtime.extract_to_snapshot();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.step(DT);
    let before = runtime.islands()[0].params()[entry];

    // The head turned left and looking down a little; the right controller lower and to the right.
    let (yaw, pitch) = (0.6f32, -0.3f32);
    let turn = mul(
        [0.0, (yaw / 2.0).sin(), 0.0, (yaw / 2.0).cos()],
        [(pitch / 2.0).sin(), 0.0, 0.0, (pitch / 2.0).cos()],
    );
    let head = posef([0.1, 1.6, 0.2], turn);
    let hand = [0.3, 1.2, 0.0];
    let frame = |runtime: &mut Runtime, menu: bool, at: Option<[f32; 2]>, trigger: f32| {
        let panel = runtime.world.resource::<ExpressionMenu>().panel();
        let aim = match (panel, at) {
            (Some(p), Some(px)) => from_to([0.0, 0.0, -1.0], normalize(sub(p.point(px), hand))),
            _ => [0.0, 0.0, 0.0, 1.0],
        };
        let fingers = Fingers {
            trigger,
            ..Fingers::default()
        };
        runtime.world.insert_resource(HeadsetPoses(Poses {
            head: Some(head),
            aims: [None, Some(posef(hand, aim))],
            fingers: [None, Some(fingers)],
            menu,
            ..Poses::default()
        }));
        runtime.step(DT);
        std::mem::take(&mut runtime.world.resource_mut::<Haptics>().0)
    };
    let ring = Ring::new([PANEL; 2]);
    let (tick, press) = ([None, Some(HOVER_PULSE)], [None, Some(PRESS_PULSE)]);
    let sector = |n, i| ring.at((ring.inner + ring.outer) / 2.0, Ring::middle(n, i));

    assert_eq!(frame(&mut runtime, true, None, 0.0), tick, "opening hovers");
    let menu = runtime.world.resource::<ExpressionMenu>();
    assert!(menu.radial.is_open());
    let panel = menu.panel().expect("placed in VR");
    // Its centre is where the head looks, at the panel's distance, and it faces the head.
    let look = rotate(turn, [0.0, 0.0, -1.0]);
    let centre = panel.point([PANEL / 2.0; 2]);
    let ahead = sub(centre, [0.1, 1.6, 0.2]);
    assert!((length(ahead) - PANEL_DISTANCE).abs() < 1e-4, "{ahead:?}");
    assert!(length(sub(normalize(ahead), look)) < 1e-4, "{ahead:?} {look:?}");
    let hit = panel.hit(&head).expect("the head's look meets the panel");
    assert!(
        (hit[0] - PANEL / 2.0).abs() < 0.01 && (hit[1] - PANEL / 2.0).abs() < 0.01,
        "{hit:?}"
    );
    // A ray from the hand through a point off the centre hits it, and a ray pointing away misses.
    let px = [300.0, 200.0];
    let aim = from_to([0.0, 0.0, -1.0], normalize(sub(panel.point(px), hand)));
    let got = panel.hit(&posef(hand, aim)).expect("aimed at the panel");
    assert!(
        (got[0] - px[0]).abs() < 0.05 && (got[1] - px[1]).abs() < 0.05,
        "{got:?}"
    );
    let away = from_to([0.0, 0.0, -1.0], normalize(sub(hand, panel.point(px))));
    assert_eq!(panel.hit(&posef(hand, away)), None);
    // The renderer's matrix takes a pixel where the play space, placed by a stage, puts the panel's point.
    let stage = Pose {
        pos: [2.0, 0.5, -1.0],
        rot: [0.0, (1.0f32).sin(), 0.0, (1.0f32).cos()],
        scale: 1.3,
    };
    let m = panel.matrix(&stage);
    let world: [f32; 3] = std::array::from_fn(|r| m[r] * px[0] + m[4 + r] * px[1] + m[12 + r]);
    assert!(length(sub(world, stage.point(panel.point(px)))) < 1e-4, "{world:?}");
    // Upright: the panel's top edge is level.
    let (left, right) = (panel.point([0.0, 0.0]), panel.point([PANEL, 0.0]));
    assert!((left[1] - right[1]).abs() < 1e-5, "{left:?} {right:?}");
    let overlay = &runtime.world.resource::<Snapshot>().overlay;
    assert_eq!(overlay.panel, Some(panel));
    assert!(!overlay.list.vertices.is_empty(), "the ring is drawn");

    // The ray on the first page's sector, the trigger pulled: the page opens.
    frame(&mut runtime, false, Some(sector(pages, 0)), 0.0);
    // The pointer (ADR 0145): a ray from the hand, standing off the panel by depth, to a dot at the hit.
    let ray = runtime
        .world
        .resource::<Snapshot>()
        .overlay
        .ray
        .expect("the right hand points");
    let (target, normal) = (sector(pages, 0), rotate(panel.0.rot, [0.0, 0.0, 1.0]));
    assert!(ray.hit && ray.to[2] == 0.0);
    assert!(length(sub(ray.to, [target[0], target[1], 0.0])) < 0.05, "{ray:?}");
    let off = |p: [f32; 3]| add(panel.point([p[0], p[1]]), scale(normal, p[2] * PANEL_WIDTH / PANEL));
    assert!(ray.from[2] > 0.0 && length(sub(off(ray.from), hand)) < 1e-4, "{ray:?}");
    assert!(length(sub(off(ray.eye), [0.1, 1.6, 0.2])) < 1e-4, "{ray:?}");
    let mut vertices = Vec::new();
    ray.draw(&mut vertices);
    assert_eq!(vertices.len(), 6 + 2 * 16 * 3, "a strip and a dot with its rim");
    assert!(vertices.iter().all(|v| v.space == 0));
    // The strip runs from the hand to the hit, and the dot is centred on the hit.
    let near = |v: &civbb_render::overlay::Vertex, p: [f32; 3]| length(sub([v.pos[0], v.pos[1], v.depth], p)) < 3.0;
    assert!(near(&vertices[0], ray.from) && near(&vertices[1], ray.to) && near(&vertices[6], ray.to));
    // Pointing away, it reaches RAY_LENGTH and fades out, with no dot.
    let away = from_to([0.0, 0.0, -1.0], normalize(sub(hand, panel.point(px))));
    let miss = panel.ray(&posef(hand, away), &head);
    assert!(
        !miss.hit && (length(sub(off(miss.to), hand)) - RAY_LENGTH).abs() < 1e-4,
        "{miss:?}"
    );
    vertices.clear();
    miss.draw(&mut vertices);
    assert_eq!(vertices.len(), 6);
    assert!(vertices[0].color[3] > 0.5 && vertices[1].color[3] == 0.0);
    assert_eq!(
        frame(&mut runtime, false, Some(sector(pages, 0)), 0.0),
        [None; 2],
        "resting on a sector ticks once"
    );
    assert_eq!(frame(&mut runtime, false, Some(sector(pages, 0)), 0.9), press);
    assert_eq!(
        frame(&mut runtime, false, Some(sector(toggles, 0)), 0.1),
        tick,
        "the new page's sector"
    );
    assert_eq!(
        runtime.islands()[0].params()[entry],
        before,
        "pointing alone flips nothing"
    );
    assert_eq!(frame(&mut runtime, false, Some(sector(toggles, 0)), 0.9), press);
    assert_eq!(runtime.islands()[0].params()[entry], 1.0 - before);
    // Held, the trigger presses once.
    assert_eq!(frame(&mut runtime, false, Some(sector(toggles, 0)), 1.0), [None; 2]);
    assert_eq!(runtime.islands()[0].params()[entry], 1.0 - before);
    assert!(toggles > 1);
    assert_eq!(frame(&mut runtime, false, Some(sector(toggles, 1)), 0.0), tick);

    // The menu button goes back to the root, then closes the menu.
    frame(&mut runtime, true, None, 0.0);
    assert!(runtime.world.resource::<ExpressionMenu>().radial.is_open());
    frame(&mut runtime, true, None, 0.0);
    let menu = runtime.world.resource::<ExpressionMenu>();
    assert!(!menu.radial.is_open() && menu.panel().is_none());
    let overlay = &runtime.world.resource::<Snapshot>().overlay;
    assert!(overlay.panel.is_none() && overlay.ray.is_none() && overlay.list.vertices.is_empty());
    assert_eq!(
        runtime.islands()[0].params()[entry],
        1.0 - before,
        "toggles outlast the menu"
    );
}

#[test]
fn in_vr_a_bare_hands_pinch_presses_in_the_menu() {
    use civbb_client::menu::PRESS_PULSE;
    use civbb_client::vr::{Haptics, HeadsetPoses, Vr};
    use civbb_xr::Poses;

    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.add_headset(Vr::default());
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.step(DT);

    // A right hand with open fingers and no controller, its thumb's tip `apart` metres from the index finger's.
    let mut frame = |menu: bool, apart: f32| {
        let ahead = [0.0, 0.0, 0.0, 1.0];
        let mut joints = [posef([0.3, 1.2, -0.3], ahead); 26];
        joints[10].position.x += apart;
        runtime.world.insert_resource(HeadsetPoses(Poses {
            head: Some(posef([0.0, 1.6, 0.0], ahead)),
            aims: [None, Some(posef([0.0, 1.6, 0.0], ahead))],
            hands: [None, Some(joints)],
            menu,
            ..Poses::default()
        }));
        runtime.step(DT);
        std::mem::take(&mut runtime.world.resource_mut::<Haptics>().0)[1] == Some(PRESS_PULSE)
    };
    assert!(!frame(true, 0.1), "opening");
    assert!(!frame(false, 0.1));
    assert!(frame(false, 0.01), "the pinch");
    assert!(!frame(false, 0.01), "held, it presses once");
}

/// One-handed on the left (ADR 0131): its stick's click opens the menu and its ray points, though the right controller
/// is there too; the locomotion page in VR sets seated and one-handed mode and the avatar's and user's sizes.
#[test]
fn in_vr_one_handed_the_hands_click_opens_the_menu_whose_page_sets_the_comfort_modes_and_sizes() {
    use civbb_client::menu::PANEL;
    use civbb_client::player::RESIZE;
    use civbb_client::vr::{HeadsetPoses, Vr};
    use civbb_core::math::{from_to, normalize, sub};
    use civbb_xr::{Fingers, Poses};

    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let pages = package
        .avatar
        .avatar()
        .unwrap()
        .expressions
        .as_ref()
        .unwrap()
        .menu
        .controls
        .len()
        + 1;
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    let mut vr = Vr::default();
    vr.one_handed = Some(0);
    runtime.add_headset(vr);
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.step(DT);

    let head = posef([0.0, 1.6, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let hand = [-0.2, 1.3, 0.0];
    let frame = |runtime: &mut Runtime, click: bool, at: Option<[f32; 2]>, trigger: f32| {
        let panel = runtime.world.resource::<ExpressionMenu>().panel();
        let aim = match (panel, at) {
            (Some(p), Some(px)) => from_to([0.0, 0.0, -1.0], normalize(sub(p.point(px), hand))),
            _ => [0.0, 0.0, 0.0, 1.0],
        };
        let fingers = Some(Fingers {
            trigger,
            ..Fingers::default()
        });
        // The right controller points straight ahead with its trigger pulled: ignored.
        let right = posef([0.3, 1.3, 0.0], [0.0, 0.0, 0.0, 1.0]);
        runtime.world.insert_resource(HeadsetPoses(Poses {
            head: Some(head),
            aims: [Some(posef(hand, aim)), Some(right)],
            fingers: [
                fingers,
                Some(Fingers {
                    trigger: 1.0,
                    ..Fingers::default()
                }),
            ],
            clicks: [click, false],
            ..Poses::default()
        }));
        runtime.step(DT);
    };
    let ring = Ring::new([PANEL; 2]);
    let sector = |n, i| ring.at((ring.inner + ring.outer) / 2.0, Ring::middle(n, i));
    let press = |runtime: &mut Runtime, at| {
        frame(runtime, false, Some(at), 0.0);
        frame(runtime, false, Some(at), 0.9);
    };
    frame(&mut runtime, true, None, 0.0);
    assert!(runtime.world.resource::<ExpressionMenu>().radial.is_open());
    // The locomotion page in VR without floor poses or flight: vignette, seated, left hand only, right hand only,
    // bigger, smaller, my height (ADR 0144), and a page for the sticks (ADR 0230).
    press(&mut runtime, sector(pages, pages - 1));
    press(&mut runtime, sector(9, 1));
    assert!(runtime.world.resource::<Vr>().seated);
    let own = package.avatar.avatar().unwrap().viewpoint[1];
    press(&mut runtime, sector(9, 4));
    let eye_height = runtime.world.resource::<Player>().eye_height.unwrap();
    assert!((eye_height - own * RESIZE).abs() < 1e-5, "{eye_height}");
    press(&mut runtime, sector(9, 5));
    let eye_height = runtime.world.resource::<Player>().eye_height.unwrap();
    assert!((eye_height - own).abs() < 1e-5, "{eye_height}");
    assert_eq!(runtime.world.resource::<Vr>().height, None);
    press(&mut runtime, sector(9, 6));
    assert_eq!(runtime.world.resource::<Vr>().height, Some(1.6));
    // Resetting the avatar, which asks again, forgets a chosen size too (ADR 0315).
    press(&mut runtime, sector(9, 4));
    assert!(runtime.world.resource::<Player>().eye_height.is_some());
    press(&mut runtime, sector(9, 8));
    press(&mut runtime, sector(1, 0));
    assert_eq!(runtime.world.resource::<Player>().eye_height, None);
    press(&mut runtime, ring.center);
    press(&mut runtime, sector(9, 3));
    assert_eq!(runtime.world.resource::<Vr>().one_handed, Some(1));
    // Now the right hand points: the left one's presses do nothing.
    press(&mut runtime, sector(9, 3));
    assert_eq!(runtime.world.resource::<Vr>().one_handed, Some(1));
}

/// The headset's page for the sticks (ADR 0230): snap turning and steering by the hand, on and off again.
#[test]
fn in_vr_a_page_sets_how_the_sticks_turn_and_steer() {
    use civbb_client::gamepad::{SMOOTH, SNAP, Turning};
    use civbb_client::menu::PANEL;
    use civbb_client::vr::{HeadsetPoses, Steer, Vr};
    use civbb_core::math::{from_to, normalize, sub};
    use civbb_xr::{Fingers, Poses};

    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let menu = &package.avatar.avatar().unwrap().expressions.as_ref().unwrap().menu;
    let pages = menu.controls.len() + 1;
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.add_headset(Vr::default());
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    let hand = [0.2, 1.3, 0.0];
    let mut seen = Vec::new();
    let ring = Ring::new([PANEL; 2]);
    let frame = |runtime: &mut Runtime, menu: bool, at: Option<(usize, usize)>, trigger: f32| {
        let panel = runtime.world.resource::<ExpressionMenu>().panel();
        let aim = panel.zip(at).map_or([0.0, 0.0, 0.0, 1.0], |(panel, (n, i))| {
            let at = ring.at((ring.inner + ring.outer) / 2.0, Ring::middle(n, i));
            from_to([0.0, 0.0, -1.0], normalize(sub(panel.point(at), hand)))
        });
        let fingers = Fingers {
            trigger,
            ..Fingers::default()
        };
        runtime.world.insert_resource(HeadsetPoses(Poses {
            head: Some(posef([0.0, 1.6, 0.0], [0.0, 0.0, 0.0, 1.0])),
            aims: [None, Some(posef(hand, aim))],
            fingers: [None, Some(fingers)],
            menu,
            ..Poses::default()
        }));
        runtime.step(DT);
    };
    frame(&mut runtime, true, None, 0.0);
    // Locomotion, sticks, then both on it twice.
    for at in [(pages, pages - 1), (9, 7), (2, 0), (2, 1), (2, 0), (2, 1)] {
        frame(&mut runtime, false, Some(at), 0.0);
        frame(&mut runtime, false, Some(at), 0.9);
        let vr = runtime.world.resource::<Vr>();
        seen.push((vr.pad.turning, vr.steer));
    }
    let (smooth, snap) = (Turning::Smooth(SMOOTH), Turning::Snap(SNAP));
    assert_eq!(
        seen[2..],
        [
            (snap, Steer::Head),
            (snap, Steer::Hand),
            (smooth, Steer::Hand),
            (smooth, Steer::Head)
        ]
    );
}
