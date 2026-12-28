//! Hands grab and pose bones (ADR 0266): in VR and at a desktop, one's own and others', who is let, and who wins.

use std::net::SocketAddr;

use civbb_client::frame::Runtime;
use civbb_client::grabs::Grabs;
use civbb_client::net::link::{Connect, Link};
use civbb_client::net::remote::Library;
use civbb_client::net::{Network, Status};
use civbb_client::package::{self, Handle, Package};
use civbb_client::player::{Input, Player, View};
use civbb_client::safety::{Safety, Who};
use civbb_client::toys::Toys;
use civbb_client::toys::shape::{TALL, palm};

use civbb_core::math::{Pose, add, conj, length, rotate, scale, sub};
use civbb_format::Document;
use civbb_format::dynamics::Touch;
use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::math::{Transform, Vec3};
use civbb_protocol::grab::{Hold, Request};
use civbb_protocol::{InstanceId, PlayerId};

use civbb_protocol::thing::{Hand, Item, Spot};

use crate::hands_touch::hanging;
use crate::toys::{link, me, node, until};

const DT: f32 = 1.0 / 90.0;
/// Another player, and its island.
const OTHER: PlayerId = PlayerId(5);
const THEIRS: u64 = (1 << 32) | 5;

/// An avatar of nothing: its hands are beside its origin.
fn nothing() -> Document {
    let root = Node {
        name: "Root".into(),
        parent: None,
        rest: Transform::IDENTITY,
        active: true,
    };
    tall(Document {
        hierarchy: Hierarchy { nodes: vec![root] },
        ..Document::default()
    })
}

/// `a` with eyes as high as those whom sizes are measured by.
fn tall(mut a: Document) -> Document {
    a.avatar_mut().expect("an avatar").viewpoint = [0.0, TALL, 0.0];
    a
}

fn shown(a: Document) -> Handle {
    Package::new(a, Vec::new())
}

/// A runtime with a player who wears `own`.
fn runtime(own: &Handle) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.add_toys(None);
    let e = runtime.spawn_package(own, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<Player>().view = View::First;
    steps(&mut runtime, 0.1);
    runtime
}

/// Another player's island wearing `a`, at `at`.
fn another(runtime: &mut Runtime, a: &Handle, id: u64, at: Vec3) {
    runtime.spawn_package(
        a,
        id,
        false,
        Pose {
            pos: at,
            ..Pose::IDENTITY
        },
    );
    steps(runtime, 0.1);
}

fn steps(runtime: &mut Runtime, seconds: f32) {
    for _ in 0..(seconds / DT).ceil() as usize {
        runtime.step(DT);
    }
}

/// The right palm of the island with `id`.
fn right_palm(runtime: &Runtime, id: u64) -> Vec3 {
    let islands = runtime.islands();
    let island = islands.iter().find(|i| i.id == id).expect("there");
    palm(&island.wrist(1), 1.0)
}

/// Where the tip of the hanging chain of the island with `id` is from its origin.
fn tip(runtime: &Runtime, id: u64) -> Vec3 {
    let islands = runtime.islands();
    let island = islands.iter().find(|i| i.id == id).expect("there");
    sub(island.world()[4].pos, island.origin.pos)
}

const HANGS: Vec3 = [0.0, 0.7, 0.0];

fn close(a: Vec3, b: Vec3, to: f32) -> bool {
    length(sub(a, b)) <= to
}

/// A player of nothing, and another with a hanging chain whose tip is at the own right palm, in VR.
fn beside(chain: Document) -> Runtime {
    let mut runtime = runtime(&shown(nothing()));
    let at = sub(right_palm(&runtime, 0), HANGS);
    another(&mut runtime, &shown(chain), THEIRS, at);
    runtime.world.resource_mut::<Input>().grips = Some([false; 2]);
    steps(&mut runtime, 0.1);
    runtime
}

fn grip(runtime: &mut Runtime, closed: bool, trigger: f32) {
    let mut input = runtime.world.resource_mut::<Input>();
    input.grips = Some([false, closed]);
    input.weights = Some([0.0, trigger]);
    steps(runtime, 0.3);
}

fn held(runtime: &Runtime) -> Option<Hold> {
    runtime.world.resource::<Grabs>().own()[1]
}

/// Where the tip comes to when the own hand, which holds it, has moved `by` from where it took it.
fn moved(runtime: &mut Runtime, by: Vec3) -> Vec3 {
    let pos = &mut runtime.world.resource_mut::<Player>().pos;
    *pos = add(*pos, by);
    steps(runtime, 0.5);
    // As near to the palm as the 0.3 m reach from the root at (0, 1, 0).
    let to = sub(add(HANGS, by), [0.0, 1.0, 0.0]);
    add([0.0, 1.0, 0.0], scale(to, (0.3 / length(to)).min(1.0)))
}

#[test]
fn a_hand_that_closes_holds_the_chain_until_it_opens() {
    let mut runtime = beside(hanging(Vec::new()));
    grip(&mut runtime, true, 0.0);
    let hold = Hold {
        on: OTHER,
        chain: 0,
        bone: 3,
    };
    assert_eq!(held(&runtime), Some(hold));
    let goal = moved(&mut runtime, [0.15, 0.0, 0.0]);
    assert!(
        close(tip(&runtime, THEIRS), goal, 0.01),
        "{:?} {goal:?}",
        tip(&runtime, THEIRS)
    );
    grip(&mut runtime, false, 0.0);
    steps(&mut runtime, 2.0);
    assert_eq!(held(&runtime), None);
    assert!(close(tip(&runtime, THEIRS), HANGS, 0.01), "{:?}", tip(&runtime, THEIRS));
}

#[test]
fn opening_with_the_trigger_pulled_leaves_the_shape() {
    let mut runtime = beside(hanging(Vec::new()));
    grip(&mut runtime, true, 0.0);
    let goal = moved(&mut runtime, [0.15, 0.0, 0.0]);
    grip(&mut runtime, false, 1.0);
    steps(&mut runtime, 2.0);
    assert!(
        close(tip(&runtime, THEIRS), goal, 0.02),
        "{:?} {goal:?}",
        tip(&runtime, THEIRS)
    );
    // Grabbed where it is now and let go without the trigger, it hangs again.
    let palm = right_palm(&runtime, 0);
    let at = runtime.islands()[1].origin.pos;
    let by = sub(add(at, tip(&runtime, THEIRS)), palm);
    moved(&mut runtime, by);
    grip(&mut runtime, true, 0.0);
    assert!(held(&runtime).is_some());
    grip(&mut runtime, false, 0.0);
    steps(&mut runtime, 2.0);
    assert!(close(tip(&runtime, THEIRS), HANGS, 0.01), "{:?}", tip(&runtime, THEIRS));
}

#[test]
fn walking_away_ends_the_hold() {
    let mut runtime = beside(hanging(Vec::new()));
    grip(&mut runtime, true, 0.0);
    steps(&mut runtime, 0.5);
    moved(&mut runtime, [1.0, 0.0, 0.0]);
    assert!(held(&runtime).is_some(), "within the chain's length and 1 m");
    moved(&mut runtime, [0.4, 0.0, 0.0]);
    assert_eq!(held(&runtime), None);
    steps(&mut runtime, 2.0);
    assert!(close(tip(&runtime, THEIRS), HANGS, 0.01), "{:?}", tip(&runtime, THEIRS));
}

#[test]
fn a_chain_that_disallows_it_is_not_held() {
    let mut refusing = hanging(Vec::new());
    refusing.dynamics.chains[0].allow_grab = false;
    let mut runtime = beside(refusing);
    grip(&mut runtime, true, 0.0);
    assert_eq!(held(&runtime), None);
    // Nor when the network says so, and numbers the avatar lacks do nothing.
    networked(&mut runtime);
    for (hand, chain, bone) in [(Hand::Left, 0, 3), (Hand::Right, 7, 99), (Hand::Right, 0, 99)] {
        says(&mut runtime, OTHER, hand, Hold { on: OTHER, chain, bone });
        steps(&mut runtime, 0.2);
        assert!(close(tip(&runtime, THEIRS), HANGS, 1e-4), "{:?}", tip(&runtime, THEIRS));
    }
}

#[test]
fn a_chain_only_its_wearer_may_grab_is_not_held_by_another() {
    let only = |own| Touch { own, others: !own };
    let filtered = |grab, pose| {
        let mut a = tall(hanging(Vec::new()));
        (a.dynamics.chains[0].grab_filter, a.dynamics.chains[0].pose_filter) = (grab, pose);
        a
    };
    // Another's, which this hand is at the tip of.
    let mut there = beside(filtered(Some(only(true)), None));
    grip(&mut there, true, 0.0);
    assert_eq!(held(&there), None);
    let mut there = beside(filtered(Some(only(false)), None));
    grip(&mut there, true, 0.0);
    assert!(held(&there).is_some());

    // The own one, which the network says another holds, and this player's own hand.
    for (own, pulled) in [(true, false), (false, true)] {
        let mut there = runtime(&shown(filtered(Some(only(own)), None)));
        another(&mut there, &shown(nothing()), THEIRS, [0.15, 0.7, 0.0]);
        networked(&mut there);
        let hold = Hold {
            on: PlayerId(1),
            chain: 0,
            bone: 3,
        };
        says(&mut there, OTHER, Hand::Right, hold);
        steps(&mut there, 0.5);
        assert_eq!(!close(tip(&there, 0), HANGS, 0.01), pulled, "{:?}", tip(&there, 0));
    }

    // Whom only posing is denied still pulls, and it hangs again after.
    let mut there = beside(filtered(None, Some(only(true))));
    grip(&mut there, true, 0.0);
    moved(&mut there, [0.15, 0.0, 0.0]);
    assert!(!close(tip(&there, THEIRS), HANGS, 0.05));
    grip(&mut there, false, 1.0);
    steps(&mut there, 2.0);
    assert!(close(tip(&there, THEIRS), HANGS, 0.01), "{:?}", tip(&there, THEIRS));
}

/// Gives the runtime a node that says nothing by itself, to which this player is number 1.
fn networked(runtime: &mut Runtime) {
    let link = Link::connect(Connect {
        addr: SocketAddr::from(([127, 0, 0, 1], 9)),
        certificate: Vec::new(),
        place: InstanceId(1).into(),
    });
    let mut net = Network::new(link.expect("network thread"));
    net.status = Status::Joined(PlayerId(1));
    net.things.you = Some(PlayerId(1));
    runtime.world.insert_resource(net);
}

/// The node's table says that `by` holds that.
fn says(runtime: &mut Runtime, by: PlayerId, hand: Hand, hold: Hold) {
    runtime.world.resource_mut::<Network>().grabs.grabbed(by, hand, hold);
}

#[test]
fn anothers_hold_pulls_the_chain_to_its_palm_and_may_leave_it_so() {
    for pose in [false, true] {
        // Mine hangs, the other one's hand is at its tip and a bit aside.
        let mut runtime = runtime(&shown(tall(hanging(Vec::new()))));
        let own = runtime.islands()[0].origin.pos;
        another(&mut runtime, &shown(nothing()), THEIRS, [0.0; 3]);
        let at = sub(add(own, [0.15, 0.7, 0.0]), right_palm(&runtime, THEIRS));
        runtime.island_mut(1).origin.pos = at;
        steps(&mut runtime, 0.1);
        networked(&mut runtime);
        let hold = Hold {
            on: PlayerId(1),
            chain: 0,
            bone: 3,
        };
        says(&mut runtime, OTHER, Hand::Right, hold);
        steps(&mut runtime, 0.5);
        let goal = add(
            [0.0, 1.0, 0.0],
            scale([0.15, -0.3, 0.0], 0.3 / length([0.15, -0.3, 0.0])),
        );
        assert!(close(tip(&runtime, 0), goal, 0.01), "{:?} {goal:?}", tip(&runtime, 0));
        runtime
            .world
            .resource_mut::<Network>()
            .grabs
            .let_go(OTHER, Hand::Right, pose);
        steps(&mut runtime, 2.0);
        let rest = if pose { goal } else { HANGS };
        assert!(close(tip(&runtime, 0), rest, 0.02), "{pose}: {:?}", tip(&runtime, 0));
    }
}

#[test]
fn whom_nobody_may_touch_shakes_anothers_hand_off_and_still_holds_itself() {
    let mut runtime = runtime(&shown(tall(hanging(Vec::new()))));
    another(&mut runtime, &shown(nothing()), THEIRS, [0.0, 0.7, 0.0]);
    networked(&mut runtime);
    let mut safety = Safety::default();
    safety.contacts = Who::Nobody;
    runtime.world.insert_resource(safety);
    let hold = Hold {
        on: PlayerId(1),
        chain: 0,
        bone: 3,
    };
    says(&mut runtime, OTHER, Hand::Right, hold);
    let shake = Request::ShakeOff {
        by: OTHER,
        hand: Hand::Right,
    };
    let mut asked = 0;
    for _ in 0..45 {
        runtime.step(DT);
        asked += runtime
            .world
            .resource::<Grabs>()
            .asked()
            .iter()
            .filter(|&&r| r == shake)
            .count();
    }
    assert_eq!(asked, 1);
    assert!(close(tip(&runtime, 0), HANGS, 1e-4), "{:?}", tip(&runtime, 0));
    // The node's table says one's own hand holds: it is shown only for what this client itself holds.
    says(&mut runtime, PlayerId(1), Hand::Left, hold);
    let palm = right_palm(&runtime, 0);
    let at = sub(palm, HANGS);
    another(&mut runtime, &shown(hanging(Vec::new())), (1 << 32) | 6, at);
    grip(&mut runtime, false, 0.0);
    grip(&mut runtime, true, 0.0);
    assert!(
        held(&runtime).is_some_and(|h| h.on == PlayerId(6)),
        "{:?}",
        held(&runtime)
    );
}

#[test]
fn of_two_holds_on_a_chain_the_lower_one_counts_whatever_the_order_of_the_islands() {
    let of = |order: [u16; 2]| {
        let mut runtime = runtime(&shown(tall(hanging(Vec::new()))));
        networked(&mut runtime);
        for player in order {
            let aside = if player == 5 { 0.15 } else { -0.15 };
            another(
                &mut runtime,
                &shown(nothing()),
                (1 << 32) | u64::from(player),
                [aside, 0.7, 0.0],
            );
        }
        let hold = Hold {
            on: PlayerId(1),
            chain: 0,
            bone: 3,
        };
        says(&mut runtime, PlayerId(6), Hand::Right, hold);
        says(&mut runtime, OTHER, Hand::Right, hold);
        steps(&mut runtime, 0.5);
        assert!(!close(tip(&runtime, 0), HANGS, 0.01), "pulled");
        tip(&runtime, 0).map(f32::to_bits)
    };
    assert_eq!(of([5, 6]), of([6, 5]));
}

#[test]
fn a_hand_grabs_no_chain_that_it_hangs_from() {
    let mut a = civbb_corpus::generate(&civbb_corpus::lean());
    let humanoid = a.avatar().and_then(|a| a.humanoid.as_ref()).expect("humanoid");
    let arm = humanoid
        .node(civbb_format::hierarchy::HumanBone::RightLowerArm)
        .expect("an arm");
    let mut chain = hanging(Vec::new()).dynamics.chains.remove(0);
    chain.root = arm;
    chain.endpoint = [0.0; 3];
    a.dynamics.chains = vec![chain];
    let eyes = a.avatar().map_or(TALL, |a| a.viewpoint[1]);
    let mut runtime = runtime(&shown(a));
    runtime.world.resource_mut::<Input>().grips = Some([false; 2]);
    // The right hand in front of the chest, and the left one brought to where it is.
    let right = [0.0, 0.75 * eyes, 0.25 * eyes];
    bring(&mut runtime, 1, right);
    let left = palm(&runtime.islands()[0].wrist(0), 1.0);
    let goal = add(runtime.islands()[0].wrist(0).pos, sub(right_palm(&runtime, 0), left));
    bring(&mut runtime, 0, goal);
    let palms = [0, 1].map(|h| palm(&runtime.islands()[0].wrist(h), 1.0));
    assert!(close(palms[0], palms[1], 0.05), "{palms:?}");
    for (hand, grips) in [(1, [false, true]), (0, [true, true])] {
        runtime.world.resource_mut::<Input>().grips = Some(grips);
        steps(&mut runtime, 0.05);
        assert_eq!(runtime.world.resource::<Grabs>().holds(hand), hand == 0, "hand {hand}");
    }
}

/// Moves a hand of the own avatar, which stands at the origin, to `to`.
fn bring(runtime: &mut Runtime, hand: usize, to: Vec3) {
    let own = runtime.world.resource::<Player>().island.expect("own");
    let mut island = runtime.world.get_mut::<civbb_client::Island>(own).expect("there");
    let rot = island.wrist(hand).rot;
    island.targets.hands[hand] = Some(civbb_anim::ik::Goal { pos: to, rot });
    steps(runtime, 0.2);
}

/// At a desktop: a humanoid, and another player's hanging chain whose tip is 1 m ahead of its eyes.
fn ahead(pitch: f32) -> (Runtime, f32) {
    let a = civbb_corpus::generate(&civbb_corpus::lean());
    let eyes = a.avatar().map_or(TALL, |a| a.viewpoint[1]);
    let mut runtime = runtime(&shown(a));
    runtime.world.resource_mut::<Player>().pitch = pitch;
    let (sin, cos) = pitch.sin_cos();
    let at = [0.0, eyes + sin - 0.7, cos];
    another(&mut runtime, &shown(hanging(Vec::new())), THEIRS, at);
    (runtime, eyes)
}

fn take(runtime: &mut Runtime) {
    runtime.world.resource_mut::<Input>().take[1] = true;
    steps(runtime, 0.6);
}

#[test]
fn the_desktop_player_takes_the_bone_looked_at_and_poses_with_shift() {
    let (mut runtime, _) = ahead(0.0);
    let down = runtime.islands()[0].wrist(1).pos;
    take(&mut runtime);
    assert!(
        held(&runtime).is_some_and(|h| h.on == OTHER && h.bone == 3),
        "{:?}",
        held(&runtime)
    );
    assert!(
        runtime.islands()[0].wrist(1).pos[2] > down[2] + 0.2,
        "the arm comes forward"
    );
    assert!(!close(tip(&runtime, THEIRS), HANGS, 0.05), "pulled to the hand");
    take(&mut runtime);
    steps(&mut runtime, 2.0);
    assert_eq!(held(&runtime), None);
    assert!(close(tip(&runtime, THEIRS), HANGS, 0.01), "{:?}", tip(&runtime, THEIRS));
    assert!(close(runtime.islands()[0].wrist(1).pos, down, 0.02));

    take(&mut runtime);
    let pulled = tip(&runtime, THEIRS);
    runtime.world.resource_mut::<Input>().run = true;
    take(&mut runtime);
    steps(&mut runtime, 2.0);
    assert!(
        close(tip(&runtime, THEIRS), pulled, 0.03),
        "{:?} {pulled:?}",
        tip(&runtime, THEIRS)
    );
}

#[test]
fn a_hand_that_would_take_a_thing_takes_it_and_no_bone() {
    let (mut runtime, _) = ahead(-0.95);
    runtime.world.insert_resource(Toys::offering(vec![Item {
        package: [1; 32],
        name: "Box".into(),
    }]));
    runtime.world.resource_mut::<Toys>().make(0);
    steps(&mut runtime, 0.3);
    let things = |runtime: &Runtime| {
        let toys = runtime.world.resource::<Toys>();
        let all = toys.things(None).expect("without a node").all.values();
        all.map(|t| t.spot).collect::<Vec<_>>()
    };
    assert!(runtime.world.resource::<Toys>().targets()[1].is_some());
    take(&mut runtime);
    assert!(
        matches!(things(&runtime)[..], [Spot::Held { .. }]),
        "{:?}",
        things(&runtime)
    );
    assert_eq!(held(&runtime), None);
    // Putting it down takes no bone with the same press.
    take(&mut runtime);
    assert!(
        matches!(things(&runtime)[..], [Spot::Lying(_)]),
        "{:?}",
        things(&runtime)
    );
    assert_eq!(held(&runtime), None);

    // Without the thing the same look takes the bone, and a hand that holds one takes no thing.
    let (mut runtime, _) = ahead(-0.95);
    take(&mut runtime);
    assert!(held(&runtime).is_some());
    runtime.world.insert_resource(Toys::offering(vec![Item {
        package: [1; 32],
        name: "Box".into(),
    }]));
    runtime.world.resource_mut::<Toys>().make(0);
    steps(&mut runtime, 0.3);
    take(&mut runtime);
    assert!(
        matches!(things(&runtime)[..], [Spot::Lying(_)]),
        "{:?}",
        things(&runtime)
    );
    assert_eq!(held(&runtime), None);
}

#[test]
fn hair_looked_at_comes_before_a_thing_that_is_only_near() {
    let boxed = |runtime: &mut Runtime| {
        runtime.world.insert_resource(Toys::offering(vec![Item {
            package: [1; 32],
            name: "Box".into(),
        }]));
        runtime.world.resource_mut::<Toys>().make(0);
        steps(runtime, 0.3);
    };
    let ringed = |runtime: &Runtime| runtime.world.resource::<Toys>().targets()[1].is_some();
    let (mut there, _) = ahead(0.0);
    boxed(&mut there);
    assert!(!ringed(&there), "no ring around what the key doesn't take");
    // Looking up, past the hair, the thing at the feet is what the key takes.
    there.world.resource_mut::<Player>().pitch = 1.2;
    steps(&mut there, 0.1);
    assert!(ringed(&there));
    there.world.resource_mut::<Player>().pitch = 0.0;
    take(&mut there);
    assert!(held(&there).is_some_and(|h| h.on == OTHER), "{:?}", held(&there));

    // One's own hair before the eyes takes the key from neither the thing nor another's hair.
    let bangs = |others: bool| {
        let mut a = tall(hanging(Vec::new()));
        a.hierarchy.nodes[1].rest.translation = [0.0, TALL + 0.1, 0.05];
        let mut runtime = runtime(&shown(a));
        if others {
            another(
                &mut runtime,
                &shown(hanging(Vec::new())),
                THEIRS,
                [0.0, TALL - 0.65, 1.0],
            );
        }
        runtime
    };
    let mut alone = bangs(false);
    take(&mut alone);
    assert!(held(&alone).is_some_and(|h| h.on == PlayerId(0)), "{:?}", held(&alone));
    let mut alone = bangs(false);
    boxed(&mut alone);
    assert!(ringed(&alone));
    take(&mut alone);
    assert_eq!(held(&alone), None);
    let mut both = bangs(true);
    take(&mut both);
    assert!(held(&both).is_some_and(|h| h.on == OTHER), "{:?}", held(&both));
}

/// Off the right palm, where the tip of the chain hangs that [`meets`]' players wear.
const OFF: Vec3 = [0.05, 0.0, 0.0];

/// A player in VR on a node, who wears a chain whose tip hangs beside its own right palm, and how far that tip is from its rest on
/// the island with the given id.
fn meets(node: &civbb_node::Node) -> (Runtime, impl Fn(&Runtime, u64) -> f32 + use<>) {
    let palm = right_palm(&runtime(&shown(nothing())), 0);
    let mut avatar = tall(hanging(Vec::new()));
    let rest = add(palm, OFF);
    avatar.hierarchy.nodes[1].rest.translation = add(rest, [0.0, 0.3, 0.0]);
    let id = package::generated_id(&avatar);
    let worn = Package::named(avatar, Vec::new(), Some(id));
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.add_network(link(node));
    let mut library = Library::new(shown(nothing()), None);
    library.add(&worn);
    runtime.add_remotes(library);
    runtime.world.resource::<Network>().set_avatar(id);
    runtime.add_toys(None);
    let e = runtime.spawn_package(&worn, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<Input>().grips = Some([false; 2]);
    let pulled = move |runtime: &Runtime, id: u64| {
        let islands = runtime.islands();
        let island = islands.iter().find(|i| i.id == id && i.world().len() > 4);
        island.map_or(f32::NAN, |i| {
            let tip = rotate(conj(i.origin.rot), sub(i.world()[4].pos, i.origin.pos));
            length(sub(tip, rest))
        })
    };
    (runtime, pulled)
}

fn closes(runtime: &mut Runtime, closed: bool, trigger: f32) {
    let mut input = runtime.world.resource_mut::<Input>();
    (input.grips, input.weights) = (Some([false, closed]), Some([0.0, trigger]));
}

/// Every hold the node told this client of.
fn told(runtime: &Runtime) -> Vec<((PlayerId, Hand), Hold)> {
    let held = &runtime.world.resource::<Network>().grabs.held;
    held.iter().map(|(&key, &hold)| (key, hold)).collect()
}

#[test]
fn over_a_node_both_see_who_holds_what_and_how_it_ends() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let empty = std::env::temp_dir().join(format!("civbb-grabs-{}", std::process::id()));
    std::fs::create_dir_all(&empty).expect("folder");
    let node = node(&rt, &empty);
    let ((mut a, pulled), (mut b, _)) = (meets(&node), meets(&node));
    until(&mut [&mut a, &mut b], "both see each other's chain", |r| {
        let ids = [me(r[0]), me(r[1])];
        let [Some(pa), Some(pb)] = ids else { return false };
        let of = |p: PlayerId| (1 << 32) | u64::from(p.0);
        // Some poses on, the node knows where both are.
        let sent = r.iter().all(|r| r.world.resource::<Network>().sent > 5);
        sent && pulled(r[0], of(pb)) < 1e-3 && pulled(r[1], of(pa)) < 1e-3
    });
    let (pa, pb) = (me(&a).expect("joined"), me(&b).expect("joined"));
    let a_at_b = (1 << 32) | u64::from(pa.0);
    let hold = |bone| Hold { on: pa, chain: 0, bone };
    let apart = length(OFF);
    let is = |x: f32, want: f32| (x - want).abs() < 0.01;

    // A's own hair in its own hand.
    closes(&mut a, true, 0.0);
    until(&mut [&mut a, &mut b], "both see A hold it", |r| {
        let both = r.iter().all(|r| told(r) == [((pa, Hand::Right), hold(3))]);
        both && is(pulled(r[0], 0), apart) && is(pulled(r[1], a_at_b), apart)
    });
    // B is refused the same chain.
    let grab = Request::Grab {
        hand: Hand::Left,
        hold: hold(2),
    };
    assert!(b.world.resource::<Network>().grab(grab));
    let start = std::time::Instant::now();
    until(&mut [&mut a, &mut b], "a while passes", |r| {
        assert!(r.iter().all(|r| told(r) == [((pa, Hand::Right), hold(3))]));
        start.elapsed().as_millis() > 400
    });

    // Left as it is, for both.
    closes(&mut a, false, 1.0);
    until(&mut [&mut a, &mut b], "A lets go", |r| {
        r.iter().all(|r| told(r).is_empty())
    });
    let start = std::time::Instant::now();
    until(&mut [&mut a, &mut b], "a while passes", |_| {
        start.elapsed().as_millis() > 400
    });
    assert!(is(pulled(&a, 0), apart) && is(pulled(&b, a_at_b), apart));
    // Taken and let go of without the trigger it hangs again.
    closes(&mut a, true, 0.0);
    until(&mut [&mut a, &mut b], "A holds it again", |r| {
        r.iter().all(|r| told(r).len() == 1)
    });
    closes(&mut a, false, 0.0);
    until(&mut [&mut a, &mut b], "it hangs for both", |r| {
        r.iter().all(|r| told(r).is_empty()) && is(pulled(r[0], 0), 0.0) && is(pulled(r[1], a_at_b), 0.0)
    });

    // A lets nobody touch it: B's hand is shaken off, and A's own chain never moved.
    a.world.resource_mut::<Safety>().contacts = Who::Nobody;
    assert!(b.world.resource::<Network>().grab(grab));
    let shake = Request::ShakeOff {
        by: pb,
        hand: Hand::Left,
    };
    // A stands still until B has seen its hold: else its end can come in the same step.
    until(&mut [&mut b], "B holds it", |r| {
        told(r[0]) == [((pb, Hand::Left), hold(2))]
    });
    let mut shaken = false;
    until(&mut [&mut a, &mut b], "B is shaken off", |r| {
        shaken |= r[0].world.resource::<Grabs>().asked().contains(&shake);
        assert!(is(pulled(r[0], 0), 0.0));
        shaken && r.iter().all(|r| told(r).is_empty())
    });
    std::fs::remove_dir_all(&empty).expect("removed");
}
