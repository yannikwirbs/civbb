//! The toy box in the world (ADRs 0217, 0222): an island for every thing, at the place where it lies or in the hand of its holder as
//! this client shows it, and the marks on those that matter to this player's hands ([`reach`]).

pub mod alone;
pub mod arm;
pub mod marks;
pub mod reach;
pub mod shape;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use bevy_ecs::prelude::*;
use bevy_tasks::Task;
use civbb_core::math::{Pose, add, nlerp, scale, sub};
use civbb_core::schedule::Dt;
use civbb_core::{Counters, jobs};
use civbb_protocol::thing::{Item, MAX_ITEMS, Spot, ThingId};
use civbb_protocol::{AvatarId, PlayerId};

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
        (self.spot, self.from, self.since) = (spot, self.at, 0.0);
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
                    scale: 1.0,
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

/// The system of `Avatars` after the avatars' step: every thing goes where the node says that it is, a held one to the hand as it is
/// in this frame, and its island steps there.
pub(crate) fn things_system(
    (dt, workers): (Res<Dt>, Res<Workers>),
    mut toys: ResMut<Toys>,
    net: Option<Res<Network>>,
    (player, own, others): Holders,
    mut islands: Query<&mut Island, With<Toy>>,
    mut counters: ResMut<Counters>,
    mut buffer: Local<Vec<&'static mut Island>>,
) {
    let Toys { alone, shown, gone, .. } = &mut *toys;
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
                let hand = usize::from(grip.hand == civbb_protocol::thing::Hand::Right);
                shape::held(&i.wrist(hand), grip)
            }),
        };
        s.step(to, dt.0);
        if let (Some(at), Some((e, _))) = (s.at, s.island)
            && let Ok(mut island) = islands.get_mut(e)
        {
            island.origin = at;
        }
    }
    let mut all: Vec<&mut Island> = recycle(std::mem::take(&mut *buffer));
    all.extend(islands.iter_mut().map(Mut::into_inner));
    counters.merge(&jobs::islands(&workers.0, &mut all, |island, c| island.step(dt.0, c)));
    *buffer = recycle(all);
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
            _ if toys.targets().contains(&Some(*id)) => Says::Take,
            _ => continue,
        };
        if let Some(Shown {
            at: Some(at),
            island: Some((_, shape)),
            ..
        }) = toys.shown.get(id)
        {
            let mark = Mark::around(at.point(shape.middle), shape.radius, [eye, right, up], says);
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
