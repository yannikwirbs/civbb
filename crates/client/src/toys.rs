//! The toy box in the world (ADRs 0217, 0222, 0225): an island for every thing, at the place where it lies, in the hand of its holder or
//! on the body of its wearer as this client shows them, and the marks on those that matter to this player's hands ([`reach`]).

pub mod alone;
pub mod arm;
pub mod effects;
pub(crate) mod image;
pub mod marks;
pub mod reach;
pub mod shape;
pub mod wear;
pub use image::Picture;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use bevy_ecs::prelude::*;
use bevy_tasks::Task;
use civbb_core::math::{Pose, add, nlerp, scale, sub};
use civbb_core::schedule::Dt;
use civbb_core::{Counters, jobs};
use civbb_protocol::thing::{Adjust, Hand, Item, MAX_ITEMS, Part, Spot, ThingId};
use civbb_protocol::{AvatarId, Identity, PlayerId};

use crate::controller::GRAVITY;
use crate::extract::Camera;
use crate::frame::{Runtime, Workers, recycle};
use crate::island::Island;
use crate::menu::Overlay;
use crate::net::Network;
use crate::net::remote::{Library, RemotePlayer};
use crate::net::things::Things;
use crate::package;
use crate::player::Player;
use crate::voice;
use crate::vr::HeadsetPoses;
use alone::Alone;
use marks::{Mark, Says};
use reach::Grasp;
use shape::Shape;
use wear::Dresser;

/// Island ids of things start here, past the other players'.
const IDS: u64 = 2 << 32;
/// Seconds a thing takes into a hand.
const TAKING: f32 = 0.12;
/// The longest that putting something down takes, in seconds.
const SINKING: f32 = 1.2;

/// The folder with the items' packages, and the file with the public keys of who may sign them.
#[derive(Clone, Debug)]
pub struct Folder {
    /// The folder.
    pub dir: PathBuf,
    /// The key file.
    pub keys: PathBuf,
}

/// Marks a thing's island.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Toy(pub ThingId);

/// What the menu asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wishes {
    /// A thing of this item.
    pub make: Option<u8>,
    /// Away with what the hands hold.
    pub put_away: bool,
    /// Away with everything.
    pub clear: bool,
    /// Onto the body with what the hands hold.
    pub put_on: bool,
    /// Off with what this part wears.
    pub take_off: Option<Part>,
    /// Onto this player with what a hand holds.
    pub dress: Option<PlayerId>,
    /// Ask this player to let it be dressed.
    pub ask: Option<PlayerId>,
    /// Let this player, who is that one, dress this one or not.
    pub lets: Option<(PlayerId, Identity, bool)>,
}

/// A thing as it is shown.
#[derive(Debug)]
struct Shown {
    /// The package it is made of; `None` for an item that nobody offered.
    package: Option<AvatarId>,
    /// Where it belongs, as last told.
    spot: Spot,
    /// Where it was when that began, and since how many seconds, of how many that it takes from there.
    from: Option<Pose>,
    since: f32,
    takes: f32,
    /// Where it is now; `None` while its holder is not shown.
    at: Option<Pose>,
    /// Once its package is here or known to be missing.
    island: Option<(Entity, Shape)>,
}

/// The things this client shows, and what the player does with them.
#[derive(Resource, Default)]
pub struct Toys {
    /// What is in the folder, by the names in the packages; until it is read, the task that reads it.
    names: HashMap<AvatarId, String>,
    reading: Option<Task<Result<package::Named, String>>>,
    /// In a client without a node.
    alone: Option<Alone>,
    shown: BTreeMap<ThingId, Shown>,
    /// The islands of things that are gone.
    gone: Vec<Entity>,
    pub(crate) wishes: Wishes,
    /// What the left and the right hand do.
    hands: [Grasp; 2],
    /// How what is worn is to sit.
    dresser: Dresser,
    /// Whose effects are on, and what is shown of them.
    effects: effects::State,
    /// How the player dialled each item to sit, by the part it was on: it sits so when it is put on again (ADR 0235).
    pub(crate) remembered: HashMap<(AvatarId, u8), Adjust>,
    /// What of it changed since it was last taken.
    pub(crate) dialled: Vec<(AvatarId, Part)>,
    /// What to ask for this frame, kept for its allocation.
    requests: Vec<civbb_protocol::thing::Request>,
}

impl Toys {
    /// With the items in `folder`, if there is one.
    pub fn new(folder: Option<Folder>) -> Toys {
        Toys {
            reading: folder.map(|f| package::spawn(move || package::items_in(&f.dir, &f.keys))),
            ..Toys::default()
        }
    }

    /// Without a node or a folder: a box of `items`, all shown as plain boxes.
    pub fn offering(items: Vec<Item>) -> Toys {
        Toys {
            alone: Some(Alone::new(items)),
            ..Toys::default()
        }
    }

    /// Asks for one of the item with this number, in front of the player, at the next frame.
    pub fn make(&mut self, item: u8) {
        self.wishes.make = Some(item);
    }

    /// Puts on what the hands hold, as far as it is made to be worn, at the next frame.
    pub fn put_on(&mut self) {
        self.wishes.put_on = true;
    }

    /// Takes off what is worn on `part`, at the next frame.
    pub fn take_off(&mut self, part: Part) {
        self.wishes.take_off = Some(part);
    }

    /// Puts what a hand holds onto `who`, if it lets this player, at the next frame.
    pub fn dress(&mut self, who: PlayerId) {
        self.wishes.dress = Some(who);
    }

    /// Asks `who` for leave to dress it, at the next frame.
    pub fn ask_to_dress(&mut self, who: PlayerId) {
        self.wishes.ask = Some(who);
    }

    /// Lets `who`, known as `identity`, put things on this player, or no more, from the next frame on.
    pub fn let_dress(&mut self, who: PlayerId, identity: Identity, may: bool) {
        self.wishes.lets = Some((who, identity, may));
    }

    /// What the player decided about `who`, if anything.
    pub(crate) fn decided(&self, who: PlayerId, identity: Identity) -> Option<bool> {
        self.dresser.decided(who, identity)
    }

    /// The things there are: the node's, else, without a node, this client's own.
    pub fn things<'a>(&'a self, net: Option<&'a Network>) -> Option<&'a Things> {
        table(self.alone.as_ref(), net)
    }

    /// What the package with this id calls itself, if it is in the folder.
    pub fn name(&self, id: &AvatarId) -> Option<&str> {
        self.names.get(id).map(String::as_str)
    }

    /// How many of the folder's items are known.
    pub(crate) fn known(&self) -> usize {
        self.names.len()
    }

    /// Where a thing is shown now.
    pub fn place(&self, thing: ThingId) -> Option<Pose> {
        self.shown.get(&thing).filter(|s| s.island.is_some())?.at
    }

    /// What each hand (left, right) would take now.
    pub fn targets(&self) -> [Option<ThingId>; 2] {
        self.hands.map(|h| h.target)
    }

    /// Whether a hand (0 left, 1 right) holds a thing, wants one or has just taken one: then it grabs no bone.
    pub(crate) fn busy(&self, hand: usize) -> bool {
        self.hands[hand].busy()
    }

    /// Whether a hand holds something that can be put on.
    pub(crate) fn wearable(&self, net: Option<&Network>) -> bool {
        let of = |things: &Things| {
            let me = things.you?;
            [Hand::Left, Hand::Right]
                .into_iter()
                .find_map(|h| wear::wearable(things, &self.shown, me, h))
        };
        self.things(net).and_then(of).is_some()
    }

    /// How what this player wears on `part` sits, or will.
    pub(crate) fn sits(&self, net: Option<&Network>, part: Part) -> Adjust {
        let things = self.things(net);
        things.map_or(Adjust::default(), |things| self.dresser.sits(things, part))
    }

    /// Makes what this player wears on `part` sit as a dial of the menu says ([`wear::dials`]).
    pub fn dial(&mut self, net: Option<&Network>, part: Part, k: usize, value: f32) {
        let Some(things) = table(self.alone.as_ref(), net) else {
            return;
        };
        let was = self.dresser.sits(things, part);
        self.dresser.dial(things, part, k, value);
        let now = self.dresser.sits(things, part);
        let worn = things.you.and_then(|me| things.worn(me, part));
        if let Some(item) = worn.and_then(|t| wear::item_of(things, t)).filter(|_| was != now) {
            self.remembered.insert((item, part as u8), now);
            if !self.dialled.contains(&(item, part)) {
                self.dialled.push((item, part));
            }
        }
    }

    /// Takes in what the folder has, once it is read. Without a node that is the box.
    fn read(&mut self, online: bool) {
        if let Some(task) = self.reading.take_if(|t| t.is_finished()) {
            match bevy_tasks::block_on(task) {
                Ok(items) => {
                    if !online {
                        let item = |(id, name): &(AvatarId, String)| Item {
                            package: id.0,
                            name: name.clone(),
                        };
                        self.alone = Some(Alone::new(items.iter().map(item).collect()));
                    }
                    self.names = items.into_iter().collect();
                }
                Err(e) => eprintln!("civbb-client: items: {e}"),
            }
        }
    }
}

/// [`Toys::things`], for who borrows the rest of the [`Toys`].
fn table<'a>(alone: Option<&'a Alone>, net: Option<&'a Network>) -> Option<&'a Things> {
    net.map(|n| &n.things).or(alone.map(|a| &a.things))
}

impl Shown {
    /// Something new, of that package.
    fn new(package: Option<AvatarId>, spot: Spot) -> Shown {
        Shown {
            package,
            spot,
            from: None,
            since: 0.0,
            takes: 0.0,
            at: None,
            island: None,
        }
    }

    /// Goes where `spot` says from where it is now.
    fn go(&mut self, spot: Spot) {
        // What only sits another way stays with the body, which may be walking.
        let worn = |s: &Spot| match *s {
            Spot::Worn { by, .. } => Some(by),
            _ => None,
        };
        let from = self
            .at
            .filter(|_| worn(&spot).is_none() || worn(&spot) != worn(&self.spot));
        (self.spot, self.from, self.since) = (spot, from, 0.0);
        self.takes = match (&spot, self.at) {
            // As long as it would fall.
            (Spot::Lying(place), Some(at)) => {
                let height = (at.pos[1] - shape::lying(place).pos[1]).max(0.0);
                (2.0 * height / GRAVITY).sqrt().clamp(TAKING, SINKING)
            }
            _ => TAKING,
        };
    }

    /// Moves it on by `dt` seconds towards `to`, where it belongs.
    fn step(&mut self, to: Option<Pose>, dt: f32) {
        self.since += dt;
        self.at = to.map(|to| match self.from.filter(|_| self.since < self.takes) {
            Some(from) => {
                let t = self.since / self.takes;
                let mut pos = add(from.pos, scale(sub(to.pos, from.pos), t));
                if matches!(self.spot, Spot::Lying(_)) {
                    pos[1] = from.pos[1] + (to.pos[1] - from.pos[1]) * t * t;
                }
                Pose {
                    pos,
                    rot: nlerp(from.rot, to.rot, t),
                    scale: from.scale + (to.scale - from.scale) * t,
                }
            }
            None => to,
        });
    }
}

/// The islands of players: this one's, and the others'.
type Holders<'w, 's> = (
    Res<'w, Player>,
    Query<'w, 's, &'static Island, Without<Toy>>,
    Query<'w, 's, (&'static Island, &'static RemotePlayer), Without<Toy>>,
);

/// The system of `Avatars` after the avatars' step: every thing goes where the node says that it is, a held one to the hand and
/// a worn one to the part of the body as they are in this frame, and its island steps there.
pub(crate) fn things_system(
    (dt, workers): (Res<Dt>, Res<Workers>),
    mut toys: ResMut<Toys>,
    net: Option<Res<Network>>,
    (player, own, others): Holders,
    mut islands: Query<&mut Island, With<Toy>>,
    mut counters: ResMut<Counters>,
    mut buffer: Local<Vec<&'static mut Island>>,
) {
    let Toys {
        alone,
        shown,
        gone,
        dresser,
        ..
    } = &mut *toys;
    let Some(things) = table(alone.as_ref(), net.as_deref()) else {
        return;
    };
    if things.settled {
        let package = |item: u8| things.items.get(usize::from(item)).map(|i| AvatarId(i.package));
        shown.retain(|id, s| {
            let stays = things.all.get(id).is_some_and(|t| package(t.item) == s.package);
            if !stays {
                gone.extend(s.island.map(|(e, _)| e));
            }
            stays
        });
        for (id, thing) in &things.all {
            let s = shown
                .entry(*id)
                .or_insert_with(|| Shown::new(package(thing.item), thing.spot));
            if !shape::same(&s.spot, &thing.spot) {
                s.go(thing.spot);
            }
        }
    }
    let holder = |who: PlayerId| {
        if things.you == Some(who) {
            return player.island.and_then(|e| own.get(e).ok());
        }
        others.iter().find(|(_, r)| r.player == who).map(|(i, _)| i)
    };
    for s in shown.values_mut() {
        let to = match &s.spot {
            Spot::Lying(place) => Some(shape::lying(place)),
            Spot::Held { by, grip, .. } => holder(*by).map(|i| {
                let hand = usize::from(grip.hand == Hand::Right);
                shape::held(&i.wrist(hand), grip)
            }),
            Spot::Worn { by, part, adjust } => holder(*by).map(|i| {
                let body = i.part(*part);
                // The wearer sees what it dials at once, the others when the node has it.
                let own = things.you == Some(*by);
                let adjust = if own { dresser.sits(things, *part) } else { *adjust };
                let at = |(_, shape): &(Entity, Shape)| wear::worn(shape, *part, &adjust, &body);
                s.island.as_ref().map_or(Pose { scale: 1.0, ..body }, at)
            }),
        };
        // An avatar's numbers may be far from a body's.
        s.step(to.filter(finite), dt.0);
        // As the head that it is on.
        let hidden = matches!(s.spot, Spot::Worn { by, part: Part::Head | Part::Face, .. }
            if things.you == Some(by) && holder(by).is_some_and(|i| i.hide_head));
        if let (Some(at), Some((e, _))) = (s.at, s.island)
            && let Ok(mut island) = islands.get_mut(e)
        {
            // It fades with its holder (ADR 0248).
            let faded = match s.spot {
                Spot::Held { by, .. } | Spot::Worn { by, .. } => holder(by).map_or(0.0, |i| i.faded),
                Spot::Lying(_) => 0.0,
            };
            (island.origin, island.hide_all, island.faded) = (at, hidden, faded);
        }
    }
    let mut all: Vec<&mut Island> = recycle(std::mem::take(&mut *buffer));
    all.extend(islands.iter_mut().map(Mut::into_inner));
    counters.merge(&jobs::islands(&workers.0, &mut all, |island, c| island.step(dt.0, c)));
    *buffer = recycle(all);
}

fn finite(at: &Pose) -> bool {
    at.pos.iter().chain(&at.rot).chain([&at.scale]).all(|c| c.is_finite())
}

/// The system of `Extract` that marks what the hands would take, what this player waits for, and what others wait for that it holds.
pub(crate) fn marks_system(
    toys: Res<Toys>,
    net: Option<Res<Network>>,
    (camera, headset): (Res<Camera>, Option<Res<HeadsetPoses>>),
    mut overlay: ResMut<Overlay>,
) {
    overlay.marks.clear();
    let Some(things) = toys.things(net.as_deref()) else {
        return;
    };
    let (eye, [right, up, _]) = voice::head(&camera, headset.as_deref());
    for (id, thing) in &things.all {
        let says = match thing.spot {
            Spot::Held { by, waits: Some(_), .. } if Some(by) == things.you => Says::Wanted,
            Spot::Held { waits, .. } if waits.is_some() && waits == things.you => Says::Waiting,
            // Around the viewer's own head there is nothing to be seen of a ring.
            Spot::Worn { .. } => continue,
            _ if toys.targets().contains(&Some(*id)) => Says::Take,
            _ => continue,
        };
        if let Some(Shown {
            at: Some(at),
            island: Some((_, shape)),
            ..
        }) = toys.shown.get(id)
        {
            let mark = Mark::around(at.point(shape.middle), at.scale * shape.radius, [eye, right, up], says);
            overlay.marks.push(mark);
        }
    }
}

/// Between frames: gives each thing its island once its package is here, a plain box if that is missing or not trusted, and takes away
/// those of things that are gone or whose holder is not shown.
pub(crate) fn sync(runtime: &mut Runtime, library: &mut Library) {
    let online = runtime.world.contains_resource::<Network>();
    // Taken out while islands come and go; both ways it is only moved.
    let mut toys = std::mem::take(&mut *runtime.world.resource_mut::<Toys>());
    toys.read(online);
    library.tidy();
    let Toys { shown, gone, .. } = &mut toys;
    library.forget(MAX_ITEMS, |id| shown.values().any(|s| s.package == Some(id)));
    for (id, s) in shown.iter_mut() {
        match (s.at, s.island) {
            (Some(at), None) => {
                let found = s.package.and_then(|p| library.get(p));
                if found.is_none() && s.package.is_some_and(|p| library.loads(p)) {
                    continue;
                }
                let package = found.unwrap_or_else(|| library.placeholder().clone());
                let e = runtime.spawn_package(&package, IDS + u64::from(id.0), false, at);
                runtime.world.entity_mut(e).insert(Toy(*id));
                s.island = Some((e, Shape::of(&package)));
            }
            (None, Some((e, _))) => {
                gone.push(e);
                s.island = None;
            }
            _ => {}
        }
    }
    gone.drain(..).for_each(|e| _ = runtime.despawn(e));
    *runtime.world.resource_mut::<Toys>() = toys;
}
