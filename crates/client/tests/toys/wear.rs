//! Wearing things (ADR 0225): a hat fits every head for everybody, but isn't in its wearer's view; its wearer adjusts it, takes it off
//! by the menu or, in VR, by hand; what is not made to be worn stays in the hand.

use super::*;

/// Opens the menu and enters its page of what is worn.
fn open_wear(runtime: &mut Runtime, controls: usize) {
    open_items(runtime);
    press(runtime, controls, 1);
}

/// Opens or closes the menu.
fn toggle(runtime: &mut Runtime) {
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    runtime.step(DT);
}

fn view(runtime: &mut Runtime, view: View) {
    runtime.world.resource_mut::<Player>().view = view;
    runtime.step(DT);
}

/// Whether the box `at` stands as a [`hat`] on the ball that is the head of `island`, which is `width` wide on an avatar of `size`.
fn sits_on(island: &Island, avatar: &Document, at: Pose, width: f32, size: f32) -> bool {
    let humanoid = avatar.avatar().and_then(|a| a.humanoid.as_ref()).expect("a humanoid");
    let head = humanoid.node(HumanBone::Head).expect("a head");
    // In the head bone's space, in which the avatar's size is not.
    let top = island.place(head, [0.0, width / size, 0.0]);
    let now = length(sub(top, island.place(head, [0.0; 3])));
    let front = |q| rotate(q, [0.0, 0.0, 1.0]);
    let turned = length(sub(front(at.rot), front(island.world()[head as usize].rot)));
    close(at.pos, top, 0.07 * now) && (0.8..1.15).contains(&(0.1 * at.scale / now)) && turned < 0.05
}

/// Whether `runtime` shows the thing as a hat on the head of `who`.
fn on_head_of(runtime: &mut Runtime, thing: ThingId, who: PlayerId, avatar: &Handle, width: f32, size: f32) -> bool {
    let mut q = runtime.world.query::<(&Toy, &Island)>();
    let shown = q.iter(&runtime.world).find(|(t, _)| t.0 == thing);
    let Some(at) = shown.map(|(_, i)| i.origin) else {
        return false;
    };
    let mut q = runtime.world.query::<(&RemotePlayer, &Island)>();
    let other = (q.iter(&runtime.world)).find(|(r, _)| r.player == who && r.avatar == avatar.content);
    // A new island has not stepped yet.
    other.is_some_and(|(_, i)| !i.world().is_empty() && sits_on(i, &avatar.avatar, at, width, size))
}

/// One hat on a child with a huge head and a giant with a small one, for others who wear neither.
#[test]
fn one_hat_sits_on_a_small_and_on_a_large_head_for_others() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let dir = Dir::new("hat", &[hat()]);
    let node = node(&rt, &dir.0);
    let (small, large) = ((0.5, 0.5), (1.8, 0.2));
    let avatars = [small, large].map(|(size, width)| named(headed(size, width)));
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
    view(&mut a, View::Orbit);
    view(&mut b, View::Orbit);
    open_items(&mut a);
    press(&mut a, 4, 3);
    toggle(&mut a);
    until(&mut [&mut a, &mut b], "both show it", |r| {
        r.iter_mut().all(|r| islands(r) == 1)
    });
    let thing = things(&a)[0].id;
    let puts_on = |r: &mut [&mut Runtime], k: usize, who: PlayerId| {
        r[k].step(DT);
        take(r[k], 1);
        let holds = |r: &Runtime| matches!(things(r)[0].spot, Spot::Held { by, .. } if by == who);
        until(r, "it is in the hand", |r| holds(r[k]));
        open_wear(r[k], 4);
        press(r[k], 8, 0);
        toggle(r[k]);
        until(r, "it is worn", |r| {
            r.iter()
                .all(|r| matches!(things(r)[0].spot, Spot::Worn { by, part: Part::Head, .. } if by == who))
        });
    };
    puts_on(&mut [&mut a, &mut b], 0, pa);
    until(&mut [&mut a, &mut b], "it sits on the small one for B", |r| {
        on_head_of(r[1], thing, pa, &avatars[0], small.1, small.0)
    });
    // B cannot take it.
    b.step(DT);
    assert_eq!(b.world.resource::<Toys>().targets(), [None; 2]);

    // A takes it off: it lies in front of A as large as it was made, and B puts it on.
    open_wear(&mut a, 4);
    press(&mut a, 8, 1);
    press(&mut a, 8, 0);
    toggle(&mut a);
    until(&mut [&mut a, &mut b], "B could take it", |r| {
        b_scale(r[1], thing) == 1.0 && r[1].world.resource::<Toys>().targets()[1] == Some(thing)
    });
    puts_on(&mut [&mut a, &mut b], 1, pb);
    until(&mut [&mut a, &mut b], "it sits on the large one for A", |r| {
        on_head_of(r[0], thing, pb, &avatars[1], large.1, large.0)
    });
    // And for who joins later.
    let mut c = runtime_as(&lean(), &avatars, folder, Some(link(&node)), false);
    until(&mut [&mut a, &mut b, &mut c], "C sees it there", |r| {
        on_head_of(r[2], thing, pb, &avatars[1], large.1, large.0)
    });
    // B becomes the small one: the hat goes along, at once for everybody who has the avatar.
    let e = b.world.resource::<Player>().island.expect("an island");
    b.despawn(e);
    let e = b.spawn_package(&avatars[0], 0, true, Pose::IDENTITY);
    b.world.resource_mut::<Player>().island = Some(e);
    b.world
        .resource::<Network>()
        .set_avatar(avatars[0].content.expect("named"));
    until(&mut [&mut a, &mut b, &mut c], "it fits B's new head for both", |r| {
        [0, 2]
            .iter()
            .all(|&k| on_head_of(r[k], thing, pb, &avatars[0], small.1, small.0))
    });
    // Without B it is A's hat, on the ground.
    drop(b);
    until(&mut [&mut a, &mut c], "it lies there", |r| {
        r.iter()
            .all(|r| matches!(things(r)[..], [Thing { owner, spot: Spot::Lying(_), .. }] if owner == pa))
    });
}

fn b_scale(runtime: &mut Runtime, thing: ThingId) -> f32 {
    shown(runtime, thing).scale
}

/// What the player's own view shows of its things, and what the mirror does.
fn seen(runtime: &Runtime) -> [usize; 2] {
    let snapshot = runtime.world.resource::<Snapshot>();
    // The first is the player.
    let toys = snapshot.islands.iter().filter(|i| i.package.avatar.item().is_some());
    let shown = |of: Seen| {
        let shows = |i: &&civbb_client::extract::IslandSnapshot| {
            (i.seen == Seen::Everywhere || i.seen == of) && i.joints.iter().any(Option::is_some)
        };
        toys.clone().filter(shows).count()
    };
    [shown(Seen::Directly), shown(Seen::InMirror)]
}

#[test]
fn the_wearer_adjusts_a_hat_and_does_not_see_it_but_in_the_mirror() {
    let dir = Dir::new("wear", &[item("Box", 0.0), hat(), worn("Glove", For::Hand)]);
    let mut runtime = runtime(Some(&dir.0), None, false);
    runtime.world.insert_resource(Mirror {
        surface: civbb_render::Surface {
            center: [0.0, 1.5, 4.0],
            right: [-1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
        },
        on: false,
        faced: None,
    });
    until(&mut [&mut runtime], "the folder is read", |r| offered(r[0]) == 3);
    view(&mut runtime, View::Orbit);
    // Made one after the other, each taken with the hand of its own: hat, glove.
    for (i, hand) in [(4, 0), (5, 1)] {
        open_items(&mut runtime);
        press(&mut runtime, 6, i);
        toggle(&mut runtime);
        until(&mut [&mut runtime], "it is shown", |r| islands(r[0]) == hand + 1);
        runtime.step(DT);
        take(&mut runtime, hand);
        pass(&mut runtime, 0.5);
    }
    open_wear(&mut runtime, 6);
    press(&mut runtime, 8, 0);
    runtime.step(DT);
    let spots = |r: &Runtime| things(r).iter().map(|t| t.spot).collect::<Vec<_>>();
    let as_made = Adjust::default();
    let on = |part, adjust| Spot::Worn {
        by: PlayerId(0),
        part,
        adjust,
    };
    // What was in the right hand goes onto the left one.
    assert_eq!(spots(&runtime), [on(Part::Head, as_made), on(Part::LeftHand, as_made)]);
    // The hands are free at once: their keys take nothing off.
    take(&mut runtime, 0);
    take(&mut runtime, 1);
    assert!(spots(&runtime).iter().all(|s| matches!(s, Spot::Worn { .. })));
    pass(&mut runtime, 0.5);
    let [hat, glove] = [0, 1].map(|i| things(&runtime)[i].id);
    let own = |r: &Runtime, part| {
        let e = r.world.resource::<Player>().island.expect("an island");
        r.world.get::<Island>(e).expect("there").part(part)
    };
    let at = shown(&mut runtime, glove);
    let hand = own(&runtime, Part::LeftHand);
    assert!(close(at.pos, hand.pos, 1e-3) && (at.scale * 0.1 / hand.scale - 1.0).abs() < 1e-3);

    // The hat is where the others see it, but not in the first person's view; there the mirror has it, and the glove is in both.
    let mirror = |r: &mut Runtime, on| r.world.resource_mut::<Mirror>().on = on;
    for (v, on, want) in [
        (View::Third, false, [2, 2]),
        (View::First, false, [1, 1]),
        (View::First, true, [1, 2]),
        (View::Third, true, [2, 2]),
    ] {
        mirror(&mut runtime, on);
        view(&mut runtime, v);
        assert_eq!(seen(&runtime), want, "{v:?}, mirror {on}");
    }

    // The page of the head: off, sideways, up, forward, tilt, turn, lean, size. A dial follows the pointer until the next press.
    let before = shown(&mut runtime, hat);
    press(&mut runtime, 8, 1);
    let ring = Ring::new(SCREEN);
    let dial = |runtime: &mut Runtime, i: usize, value: f32| {
        press(runtime, 8, i);
        let pos = ring.at(ring.outer, value * std::f32::consts::TAU);
        for (seconds, press) in [(0.5, false), (0.0, true), (0.5, false)] {
            runtime.world.resource_mut::<ExpressionMenu>().pointer = Pointer {
                pos,
                press,
                ..Pointer::default()
            };
            runtime.step(DT);
            pass(runtime, seconds);
        }
    };
    dial(&mut runtime, 2, 0.75);
    dial(&mut runtime, 7, 0.25);
    let Spot::Worn { adjust, .. } = spots(&runtime)[0] else {
        panic!("{:?}", spots(&runtime))
    };
    let Adjust {
        shift: [0, up, 0],
        turn: [0, 0, 0],
        size,
    } = adjust
    else {
        panic!("{adjust:?}")
    };
    assert!((60..68).contains(&up) && (-68..-60).contains(&size), "{adjust:?}");
    let after = shown(&mut runtime, hat);
    // A quarter of the head's width up, and smaller by the square root of a half.
    let head = own(&runtime, Part::Head).scale;
    let moved = length(sub(after.pos, before.pos)) / head;
    assert!((moved - 0.25).abs() < 0.02, "{moved}: {before:?} {after:?}");
    assert!((after.scale / before.scale - 0.5f32.sqrt()).abs() < 0.02);

    // Another of that hat takes its place and sits as that one was dialled (#317); the first comes off.
    toggle(&mut runtime);
    open_items(&mut runtime);
    press(&mut runtime, 6, 4);
    toggle(&mut runtime);
    until(&mut [&mut runtime], "it is shown", |r| islands(r[0]) == 3);
    view(&mut runtime, View::Orbit);
    take(&mut runtime, 0);
    pass(&mut runtime, 0.5);
    open_wear(&mut runtime, 6);
    press(&mut runtime, 8, 0);
    runtime.step(DT);
    let now = spots(&runtime);
    assert!(matches!(now[0], Spot::Lying(_)), "{now:?}");
    let dialled = Adjust {
        shift: [0, 63, 0],
        size: -64,
        ..Adjust::default()
    };
    assert_eq!(now[2], on(Part::Head, dialled));
}

#[test]
fn what_is_not_made_to_be_worn_stays_in_the_hand() {
    let dir = Dir::new("held", &[item("Box", 0.0)]);
    let mut runtime = runtime(Some(&dir.0), None, false);
    until(&mut [&mut runtime], "the folder is read", |r| offered(r[0]) == 1);
    view(&mut runtime, View::Orbit);
    open_items(&mut runtime);
    press(&mut runtime, 4, 3);
    toggle(&mut runtime);
    until(&mut [&mut runtime], "it is shown", |r| islands(r[0]) == 1);
    runtime.step(DT);
    take(&mut runtime, 1);
    open_wear(&mut runtime, 4);
    press(&mut runtime, 8, 0);
    pass(&mut runtime, 1.5);
    assert!(matches!(things(&runtime)[0].spot, Spot::Held { .. }));
}

/// In VR a hand takes the hat off one's own head by touching it; what is worn elsewhere it only brushes against.
#[test]
fn in_vr_a_hand_takes_the_hat_off_the_head() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let dir = Dir::new("vr-hat", &[hat(), worn("Belt", For::Hips)]);
    let node = node(&rt, &dir.0);
    let mut a = runtime(Some(&dir.0), Some(link(&node)), true);
    let hand = |r: &mut Runtime, at: [f32; 3], squeeze: f32| {
        let level = [0.0, 0.0, 0.0, 1.0];
        r.world.insert_resource(HeadsetPoses(Poses {
            head: Some(posef([0.0, 1.6, 0.0], level)),
            grips: [Some(posef([-0.3, 1.1, -0.35], level)), Some(posef(at, level))],
            fingers: [
                Some(Fingers::default()),
                Some(Fingers {
                    squeeze,
                    ..Fingers::default()
                }),
            ],
            ..Poses::default()
        }));
    };
    let away = [0.3, 1.1, -0.35];
    hand(&mut a, away, 0.0);
    until(&mut [&mut a], "it has a place", |r| {
        offered(r[0]) == 2 && r[0].world.resource::<Network>().sent > POSES
    });
    let me = me(&a).expect("joined");
    let place = civbb_client::toys::shape::place(a.world.resource::<Player>().pos, 0.0);
    let ask = |r: &Runtime, request| assert!(r.world.resource::<Network>().ask(request));
    for (item, part) in [(0, Part::Head), (1, Part::Hips)] {
        ask(&a, Request::Spawn { item, place });
        let n = usize::from(item) + 1;
        until(&mut [&mut a], "it lies there", |r| islands(r[0]) == n);
        let thing = things(&a)[n - 1].id;
        let (grip, adjust) = (
            Shape::of(&Package::new(hat(), Vec::new())).grip(Hand::Left, 1.0),
            Adjust::default(),
        );
        ask(&a, Request::Take { thing, grip });
        ask(&a, Request::Wear { thing, part, adjust });
        let worn = Spot::Worn { by: me, part, adjust };
        until(&mut [&mut a], "it is worn", |r| things(r[0])[n - 1].spot == worn);
    }
    let [hat, belt] = [0, 1].map(|i| things(&a)[i].id);
    let start = Instant::now();
    until(&mut [&mut a], "a while", |_| {
        start.elapsed() > Duration::from_millis(1300)
    });
    assert!(
        things(&a).iter().all(|t| matches!(t.spot, Spot::Worn { .. })),
        "it stays on"
    );
    let target = |r: &Runtime| r.world.resource::<Toys>().targets()[1];
    for (at, want) in [(away, None), ([0.1, 0.95, 0.0], None), ([0.05, 1.75, 0.0], Some(hat))] {
        hand(&mut a, at, 0.0);
        pass(&mut a, 0.1);
        assert_eq!(target(&a), want, "{at:?}");
        // Around one's own head there is no ring.
        assert!(says(&a).is_empty());
    }
    hand(&mut a, [0.05, 1.75, 0.0], 1.0);
    until(
        &mut [&mut a],
        "it is in the right hand",
        |r| matches!(things(r[0])[0].spot, Spot::Held { by, grip, .. } if by == me && grip.hand == Hand::Right),
    );
    assert_eq!(things(&a)[1].id, belt);
    assert!(matches!(things(&a)[1].spot, Spot::Worn { .. }));
}
