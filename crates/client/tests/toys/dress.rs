//! Dressing another (ADR 0244), by the menu: one asks, the other allows and withdraws, and only meanwhile does a hat go onto it.

use civbb_format::expressions::{Control, ControlKind};

use super::*;

fn under(control: &Control) -> &[Control] {
    match &control.kind {
        ControlKind::SubMenu(menu) => &menu.controls,
        _ => &[],
    }
}

/// The root's control of the items.
fn items_entry(runtime: &Runtime) -> &Control {
    let menu = runtime.world.resource::<ExpressionMenu>().shown().expect("a menu");
    let items = menu.controls.iter().find(|c| c.name.starts_with("Items"));
    items.expect("items")
}

/// The page of the one other player, as last built.
fn their_page(runtime: &Runtime) -> &Control {
    let wear = &under(items_entry(runtime))[1];
    &under(&under(wear)[7])[0]
}

/// Opens the menu on the other player's page, presses button `button` there if any, and closes it. What the page said before.
pub(super) fn with_them(runtime: &mut Runtime, button: Option<usize>) -> Vec<String> {
    open_items(runtime);
    press(runtime, 5, 1);
    press(runtime, 8, 7);
    press(runtime, 1, 0);
    let page = their_page(runtime);
    let said = std::iter::once(page)
        .chain(under(page))
        .map(|c| c.name.clone())
        .collect();
    if let Some(button) = button {
        press(runtime, 4, button);
    }
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    runtime.step(DT);
    said
}

/// Makes a hat and takes it in the right hand.
pub(super) fn takes_a_hat(all: &mut [&mut Runtime], who: PlayerId) {
    let before = things(all[0]).len();
    open_items(all[0]);
    press(all[0], 5, 4);
    all[0].world.resource_mut::<ExpressionMenu>().toggle = true;
    all[0].step(DT);
    until(all, "both show it", |r| r.iter_mut().all(|r| islands(r) == before + 1));
    until(all, "it is the right hand's target", |r| {
        r[0].world.resource::<Toys>().targets()[1].is_some()
    });
    take(all[0], 1);
    until(all, "it is in the hand", |r| {
        let holds = |t: &Thing| matches!(t.spot, Spot::Held { by, .. } if by == who);
        r.iter().all(|r| things(r).iter().any(holds))
    });
}

fn wears_it(t: &Thing, who: PlayerId) -> bool {
    matches!(t.spot, Spot::Worn { by, part: Part::Head, .. } if by == who)
}

#[test]
fn a_hat_goes_onto_another_only_while_it_lets_one() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let dir = Dir::new("dress", &[hat()]);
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
    let lets = |r: &Runtime, who: PlayerId| {
        let dressing = &r.world.resource::<Network>().things.dressing;
        dressing.get(&who).is_some_and(|d| d.lets)
    };

    let said = with_them(&mut a, Some(1));
    assert_eq!(said[1], "Put on what I hold (they don't let you)", "{said:?}");
    until(&mut [&mut a, &mut b], "B is asked", |r| {
        items_entry(r[1]).name == "Items (somebody asks to dress you)"
    });
    let said = with_them(&mut b, Some(2));
    assert!(said[0].ends_with(", asks to dress you"), "{said:?}");
    assert_eq!(said[3..], ["Let them dress me", "Don't let them dress me"]);
    until(&mut [&mut a, &mut b], "A may", |r| {
        lets(r[0], pb) && items_entry(r[1]).name == "Items"
    });

    let said = with_them(&mut a, Some(0));
    assert_eq!(said[1], "Put on what I hold", "{said:?}");
    until(&mut [&mut a, &mut b], "both show it on B's head", |r| {
        r.iter().all(|r| things(r).iter().any(|t| wears_it(t, pb)))
    });

    takes_a_hat(&mut [&mut a, &mut b], pa);
    let said = with_them(&mut b, Some(3));
    assert!(said[0].ends_with(", may dress you"), "{said:?}");
    assert_eq!(said[3], "Let them dress me (as now)");
    until(&mut [&mut a, &mut b], "A may not", |r| !lets(r[0], pb));
    // B takes the first one off, so that its head is free.
    open_items(&mut b);
    press(&mut b, 5, 1);
    press(&mut b, 8, 1);
    press(&mut b, 8, 0);
    b.world.resource_mut::<ExpressionMenu>().toggle = true;
    b.step(DT);
    until(&mut [&mut a, &mut b], "B's head is free", |r| {
        r.iter().all(|r| !things(r).iter().any(|t| wears_it(t, pb)))
    });
    with_them(&mut a, Some(0));
    for _ in 0..30 {
        a.step(DT);
        b.step(DT);
        std::thread::sleep(Duration::from_millis(10));
    }
    let held = |t: &&Thing| matches!(t.spot, Spot::Held { by, .. } if by == pa);
    assert_eq!(things(&a).iter().filter(held).count(), 1, "{:?}", things(&a));
    assert!(!things(&b).iter().any(|t| wears_it(t, pb)));
}
