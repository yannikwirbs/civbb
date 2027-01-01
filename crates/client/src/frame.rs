//! One simulation frame's avatar work: every island as its own parallel job, then the cross-avatar contact pass
//! (design doc §5 steps 5 and 6, ADR 0020), as plain functions and as systems on the frame schedule (ADR 0103).

use std::borrow::BorrowMut;
use std::cell::RefCell;
use std::sync::{Arc, OnceLock};

use bevy_ecs::prelude::*;
use bevy_ecs::system::RunSystemOnce;
use civbb_core::math::Pose;
use civbb_core::schedule::{self, Dt, Step};
use civbb_core::{Counters, System, jobs, profile};
use civbb_dynamics::contact::{self, Participant};

use crate::affinity;
use crate::aim::Boxes;
use crate::comfort::{Comfort, comfort_system};
use crate::controller::{WorldMesh, collision_system};
use crate::controls::Controls;
use crate::effects::Effects;
use crate::extract::{Camera, Snapshot, extract_system};
use crate::face::{FaceTracking, face_system};
use crate::grabs::{Grabs, grab_system, hold_system};
use crate::hands::{Felt, hands_system};
use crate::hearing::Hearing;
use crate::island::Island;
use crate::keys::{Keys, keys_system};
use crate::look::look_system;
use crate::menu::{ExpressionMenu, Overlay, menu_system};
use crate::microphone::microphone_system;
use crate::nameplates::{Nameplates, note_system, plates_system};
use crate::net::names::{self, Names, names_system};
use crate::net::remote::player_of;
use crate::net::remote::{self, Library, remote_system};
use crate::net::{Link, Network, network_system, place_system};
use crate::package::{self, Handle, Package};
use crate::pickups::{Pickups, carry_system, pickups_system};
use crate::player::{Input, Player, WorldRules, player_system};
use crate::press::{Press, press_marks_system, press_system};
use crate::quests::{Quests, quests_system};
use crate::reaching::Reaching;
use crate::recording::label::{Marks, label_system};
use crate::safety::{self, Safety, safety_system, space_system};
use crate::scripts::{Scripts, scripts_system};
use crate::settings::{Kept, give_system, notice_system};
use crate::sounds::{AvatarSounds, sounds_system};
use crate::spawn::{Start, return_system};
use crate::start::screen::{Screen, screen_system};
use crate::station::{Station, clash_system, follow_system};
use crate::touch::touch_system;
use crate::toys::arm::arms_system;
use crate::toys::effects::effects_system;
use crate::toys::reach::reach_system;
use crate::toys::{self, Toy, Toys, marks_system, things_system};
use crate::tracking::{Scripted, Trackers, scripted_system, trackers_system};
use crate::voice::{self, Voice, mouth_system, voice_system};
use crate::vr::{Haptics, HeadsetPoses, Vr, stage_system, vr_system};

/// The client's worker pool, made on first use: [`jobs::default_workers`] workers, pool threads kept to performance
/// cores and no more of them than those cores have logical CPUs (ADR 0103).
pub fn workers() -> Arc<jobs::Pool> {
    static WORKERS: OnceLock<Arc<jobs::Pool>> = OnceLock::new();
    let pool = WORKERS.get_or_init(|| {
        // The waiting thread is a worker too, but not kept to those cores.
        let n = jobs::default_workers().min(affinity::performance_cpus().map_or(usize::MAX, |n| n + 1));
        Arc::new(jobs::pool(n, || {
            affinity::keep_to_performance_cores();
        }))
    });
    Arc::clone(pool)
}

/// Steps every island `dt` seconds, one job each on [`workers`], then runs one contact pass over all of them; its
/// receiver values reach the animators on the next frame. `permits(receiver, sender)` is the receiving owner's
/// setting for whose contacts may affect their avatar. Returns the frame's per-system counters (CPU time).
pub fn step<I: BorrowMut<Island> + Send>(islands: &mut [I], permits: impl Fn(u64, u64) -> bool, dt: f32) -> Counters {
    step_on(&workers(), islands, permits, dt)
}

/// [`step`] on `pool`.
pub fn step_on<I: BorrowMut<Island> + Send>(
    pool: &jobs::Pool,
    islands: &mut [I],
    permits: impl Fn(u64, u64) -> bool,
    dt: f32,
) -> Counters {
    thread_local! {
        static SCRATCH: RefCell<ContactScratch> = RefCell::default();
    }
    let mut counters = jobs::islands(pool, islands, |island, c| island.borrow_mut().step(dt, c));
    SCRATCH.with_borrow_mut(|scratch| contacts(scratch, islands, permits, dt, &mut counters));
    counters
}

/// What the contact pass reuses from frame to frame (#139).
#[derive(Default)]
struct ContactScratch {
    /// Empty between passes; only its allocation is kept.
    participants: Vec<Participant<'static>>,
    pass: contact::Scratch,
    hands: Reaching,
}

/// The contact pass over `islands` after they stepped, then the hands that push others' chains, both timed as [`System::Contacts`].
fn contacts<I: BorrowMut<Island>>(
    scratch: &mut ContactScratch,
    islands: &mut [I],
    permits: impl Fn(u64, u64) -> bool,
    dt: f32,
    counters: &mut Counters,
) {
    counters.time(System::Contacts, || {
        let mut all = recycle(std::mem::take(&mut scratch.participants));
        all.extend(islands.iter_mut().map(|i| i.borrow_mut().participant()));
        contact::step_with(&mut scratch.pass, &mut all, &permits, dt);
        scratch.participants = recycle(all);
        scratch.hands.pass(islands, &permits);
    });
}

/// `v` emptied, its allocation reused for elements of another type of the same layout (the standard library's
/// in-place collect): buffers of borrows kept across frames without allocating (#139).
pub(crate) fn recycle<T, U>(mut v: Vec<T>) -> Vec<U> {
    v.clear();
    v.into_iter().map(|_| unreachable!("the vector is empty")).collect()
}

/// The clock of a driven run (ADR 0312), in the world before all else: every frame lasts `step` seconds, and `seed` is
/// the world's scripts'.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Fixed {
    /// Seconds a frame lasts.
    pub step: f32,
    /// What the world's scripts get for randomness.
    pub seed: u64,
}

/// Whose contacts may affect whose avatar: `(receiving owner, sending owner) -> allowed`. Everyone by default; what the
/// player set ([`Safety`]) refuses on top of it.
#[derive(Resource)]
pub struct Permits(pub Box<dyn Fn(u64, u64) -> bool + Send + Sync>);

impl Default for Permits {
    fn default() -> Self {
        Self(Box::new(|_, _| true))
    }
}

/// The pool the island system runs its jobs on.
#[derive(Resource)]
pub struct Workers(pub Arc<jobs::Pool>);

/// The island step of [`Step::Avatars`]: one job per island that is not a thing; replaces the frame's [`Counters`].
fn islands_system(
    mut q: Query<&mut Island, Without<Toy>>,
    dt: Res<Dt>,
    workers: Res<Workers>,
    mut counters: ResMut<Counters>,
    mut buffer: Local<Vec<&'static mut Island>>,
) {
    let _zone = profile::zone("avatars");
    let mut all: Vec<&mut Island> = recycle(std::mem::take(&mut *buffer));
    all.extend(q.iter_mut().map(Mut::into_inner));
    *counters = jobs::islands(&workers.0, &mut all, |island, c| island.step(dt.0, c));
    *buffer = recycle(all);
}

/// The contact pass of [`Step::CrossAvatar`], in query order: a receiver's value is the largest over its senders,
/// so the order islands come in does not change results (ADR 0104).
fn contacts_system(
    mut q: Query<&mut Island>,
    dt: Res<Dt>,
    permits: Res<Permits>,
    (safety, player): (Option<Res<Safety>>, Option<Res<Player>>),
    mut counters: ResMut<Counters>,
    mut buffer: Local<Vec<&'static mut Island>>,
    mut scratch: Local<ContactScratch>,
) {
    // The player's setting rules its own avatar's receivers and what other players send.
    let own = player.and_then(|p| q.get(p.island?).ok().map(|i| i.id));
    let allowed = |receiver, sender| {
        let refused =
            own == Some(receiver) && player_of(sender).is_some_and(|p| safety.as_ref().is_some_and(|s| !s.touches(p)));
        !refused && (permits.0)(receiver, sender)
    };
    let mut all: Vec<&mut Island> = recycle(std::mem::take(&mut *buffer));
    all.extend(q.iter_mut().map(Mut::into_inner));
    contacts(&mut scratch, &mut all, allowed, dt.0, &mut counters);
    *buffer = recycle(all);
}

/// When an island was spawned: the extract step copies islands in this order (ADR 0104).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spawned(pub u64);

/// The package an island shows; the extract step copies only islands that have one.
#[derive(Component)]
pub struct Shows(pub Handle);

/// Avatar islands as entities in an ECS world and the frame schedule that steps them (ADR 0103). Islands are spawned
/// and despawned between frames and keep the order they were spawned in (ADR 0104).
pub struct Runtime {
    /// The ECS world: one entity per island, and the frame's resources.
    pub world: World,
    schedule: Schedule,
    /// Live islands in spawn order.
    order: Vec<Entity>,
    /// Islands spawned so far, the next [`Spawned`].
    spawned: u64,
    /// The packages remote players are shown with, once [`Runtime::add_remotes`] made them.
    library: Option<Library>,
    /// The packages things are shown with, once [`Runtime::add_toys`] made them.
    toys: Option<Library>,
}

impl Default for Runtime {
    /// A runtime on [`workers`].
    fn default() -> Self {
        Self::with_workers(workers())
    }
}

impl Runtime {
    /// A runtime whose island jobs run on `pool`.
    pub fn with_workers(pool: Arc<jobs::Pool>) -> Self {
        let mut schedule = schedule::frame();
        schedule.add_systems((
            islands_system.in_set(Step::Avatars),
            contacts_system.in_set(Step::CrossAvatar),
        ));
        let mut world = World::new();
        world.init_resource::<Dt>();
        world.init_resource::<Counters>();
        world.init_resource::<Permits>();
        world.insert_resource(Workers(pool));
        Self {
            world,
            schedule,
            order: Vec::new(),
            spawned: 0,
            library: None,
            toys: None,
        }
    }

    /// Adds the `Extract` step: each frame ends by copying every island showing a package and the [`Camera`]
    /// resource into the [`Snapshot`] resource.
    pub fn extract_to_snapshot(&mut self) {
        self.world.init_resource::<Camera>();
        self.world.init_resource::<Snapshot>();
        self.schedule.add_systems(extract_system.in_set(Step::Extract));
    }

    /// Adds the desktop player (ADR 0106): the [`Input`], [`Player`] and [`Comfort`] resources, a [`WorldMesh`] (a
    /// flat ground unless one is there already, ADR 0110) and, in `PosesIn`, the systems that bring the player back from
    /// below it (ADR 0182), move the player's island through it and place the [`Camera`], then the comfort vignette's (ADR
    /// 0131).
    pub fn add_player(&mut self) {
        self.world.init_resource::<Camera>();
        self.world.init_resource::<Input>();
        self.world.init_resource::<Controls>();
        let start = *self.world.get_resource_or_init::<Start>();
        if !self.world.contains_resource::<Player>() {
            self.world.insert_resource(start.player());
        }
        self.world.init_resource::<WorldRules>();
        self.world.init_resource::<Comfort>();
        if !self.world.contains_resource::<WorldMesh>() {
            self.world.insert_resource(WorldMesh::plane());
        }
        let systems = (return_system.before(vr_system), player_system, comfort_system).chain();
        self.schedule.add_systems(systems.in_set(Step::PosesIn));
    }

    /// Adds the expression menu (ADR 0117, after [`Self::add_player`]): the [`ExpressionMenu`] and [`Overlay`]
    /// resources and, before the player system, the system that drives the player avatar's menu.
    pub fn add_menu(&mut self) {
        self.world.init_resource::<ExpressionMenu>();
        self.world.init_resource::<Overlay>();
        self.schedule
            .add_systems(menu_system.before(player_system).in_set(Step::PosesIn));
    }

    /// Shows what is pressed (after [`Self::add_menu`]).
    pub fn add_keys(&mut self) {
        self.world.init_resource::<Keys>();
        let keys = keys_system.before(extract_system);
        self.schedule.add_systems(keys.in_set(Step::Extract));
    }

    /// Says when a moment of a recorded session is marked (ADR 0322, after [`Self::add_menu`]).
    pub(crate) fn add_marks(&mut self) {
        self.world.init_resource::<Marks>();
        let marks = label_system.after(keys_system).before(extract_system);
        self.schedule.add_systems(marks.in_set(Step::Extract));
    }

    /// Puts the start screen in front of the player (ADR 0229, after [`Self::add_menu`]).
    pub fn add_start(&mut self, screen: Screen) {
        self.world.insert_resource(screen);
        let system = screen_system.after(menu_system).before(player_system);
        self.schedule.add_systems(system.in_set(Step::PosesIn));
    }

    /// Adds tracker input for the player (ADR 0113, after [`Self::add_player`]): the [`Trackers`] resource and, after
    /// the player system, the system that calibrates and sets the player island's IK targets from it; with
    /// `scripted`, that source writes the devices first.
    pub fn add_trackers(&mut self, scripted: Option<Scripted>) {
        self.world.init_resource::<Trackers>();
        match scripted {
            Some(s) => {
                self.world.insert_resource(s);
                let systems = (scripted_system, trackers_system).chain();
                self.schedule
                    .add_systems(systems.after(player_system).in_set(Step::PosesIn));
            }
            None => {
                self.schedule
                    .add_systems(trackers_system.after(player_system).in_set(Step::PosesIn));
            }
        }
    }

    /// Makes the player a VR player (ADRs 0124, 0125; after [`Self::add_player`], instead of
    /// [`Self::add_trackers`]): the [`HeadsetPoses`], [`Haptics`], [`Trackers`] and `vr` resources; before the player system, the
    /// one that turns the headset into the player's input and tracker devices, then the one that writes its face and
    /// gaze into the avatar's parameters ([`FaceTracking`], ADR 0132); after it, the ones that calibrate and set the
    /// player island's IK targets, then place the play space ([`Camera::stage`]); after the contact pass, the one
    /// that pulses a hand another avatar touches (ADR 0136).
    pub fn add_headset(&mut self, vr: Vr) {
        self.world.init_resource::<HeadsetPoses>();
        self.world.init_resource::<Haptics>();
        self.world.init_resource::<Trackers>();
        self.world.init_resource::<FaceTracking>();
        self.world.insert_resource(vr);
        self.world.init_resource::<Felt>();
        // What a hand does, before all that asks.
        let hands = hands_system.before(vr_system).before(menu_system);
        let hands = hands.before(screen_system).before(press_system).before(pickups_system);
        self.schedule.add_systems(hands.in_set(Step::PosesIn));
        self.schedule.add_systems(
            (vr_system, face_system)
                .chain()
                .before(player_system)
                .in_set(Step::PosesIn),
        );
        (self.schedule).add_systems(touch_system.after(contacts_system).in_set(Step::CrossAvatar));
        let systems = (trackers_system, stage_system).chain();
        self.schedule.add_systems(
            systems
                .after(player_system)
                .before(comfort_system)
                .in_set(Step::PosesIn),
        );
    }

    /// Hangs the board of `quests` beside the player (ADR 0319; after [`Self::add_headset`]).
    pub fn add_quests(&mut self, quests: Quests) {
        self.world.insert_resource(quests);
        (self.schedule).add_systems(quests_system.before(extract_system).in_set(Step::Extract));
    }

    /// Lets every avatar blink and look at the heads near it (ADR 0168): in `Avatars`, before the islands' step.
    pub fn add_eyes(&mut self) {
        (self.schedule).add_systems(look_system.before(islands_system).in_set(Step::Avatars));
    }

    /// Connects the player to a node (ADR 0140, after [`Self::add_player`]): the [`Network`] resource holding `link`
    /// and, in `NetworkApply`, the system that applies what arrived and sends the player's pose at 30 Hz; in `PosesIn`,
    /// the one that gives the player its place once joined.
    pub fn add_network(&mut self, link: Link) {
        self.world.insert_resource(Network::new(link));
        self.world.init_resource::<Safety>();
        let apply = (network_system, safety_system.after(network_system));
        self.schedule.add_systems(apply.in_set(Step::NetworkApply));
        let space = space_system.after(islands_system).before(things_system);
        self.schedule.add_systems(space.in_set(Step::Avatars));
        let place = place_system.after(vr_system).before(player_system);
        self.schedule.add_systems(place.in_set(Step::PosesIn));
        let clash = clash_system.after(vr_system).before(player_system);
        self.schedule.add_systems(clash.in_set(Step::PosesIn));
    }

    /// Names the other players (ADR 0242, after [`Self::add_network`]): the [`Names`] resource, which asks `ask` for those the
    /// node announces.
    pub fn add_names(&mut self, ask: names::Ask) {
        self.world.insert_resource(Names::new(ask));
        let system = names_system.after(network_system);
        self.schedule.add_systems(system.in_set(Step::NetworkApply));
    }

    /// Says who the friends are (ADR 0246, after [`Self::add_network`]): the [`Safety`] resource asks `ask` now and then.
    pub fn add_friends(&mut self, ask: safety::Ask) {
        self.world.resource_mut::<Safety>().ask(ask);
    }

    /// All that an instance's hub says about the others and does to them (after [`Self::add_network`]): [`Self::add_names`],
    /// [`Self::add_friends`], and blocking (ADR 0245).
    pub fn add_people(&mut self, people: safety::People) {
        self.add_names(people.names);
        self.world.resource_mut::<Names>().me = people.me;
        self.add_friends(people.friends);
        self.world.resource_mut::<Safety>().blocks_with(people.block);
    }

    /// Lets the player talk and hears the others (ADR 0161, after [`Self::add_network`]), those [`Self::add_remotes`] shows
    /// from where they are (ADR 0165) and as the [`Hearing`] resource says, moves everyone's mouth (ADR 0172), and shows
    /// whether the microphone is on (ADR 0170) and who talks.
    pub fn add_voice(&mut self, voice: Voice) {
        self.world.init_resource::<Hearing>();
        self.world.insert_resource(voice);
        let systems = (
            voice_system.before(network_system),
            microphone_system.after(voice_system),
            mouth_system.after(voice_system).after(remote_system),
        );
        self.schedule.add_systems(systems.in_set(Step::NetworkApply));
        let place = voice::place_system.before(extract_system);
        self.schedule.add_systems(place.in_set(Step::Extract));
    }

    /// Makes the avatars shown heard (ADR 0169), from the camera or headset and as the [`Hearing`] resource says.
    pub fn add_sounds(&mut self, sounds: AvatarSounds) {
        self.world.init_resource::<Camera>();
        self.world.init_resource::<WorldRules>();
        self.world.init_resource::<Hearing>();
        self.world.insert_resource(sounds);
        self.schedule.add_systems(sounds_system.in_set(Step::Extract));
    }

    /// Shows the other players (ADR 0141, after [`Self::add_network`]): between frames an island per player, showing
    /// its avatar from `library`, and in `NetworkApply`, after the network's, the system that drives them.
    pub fn add_remotes(&mut self, library: Library) {
        self.library = Some(library);
        (self.schedule).add_systems(remote_system.after(network_system).in_set(Step::NetworkApply));
        // Their names over them (ADR 0247).
        self.world.init_resource::<Nameplates>();
        let plates = plates_system.before(extract_system);
        self.schedule.add_systems(plates.in_set(Step::Extract));
    }

    /// Shows the things of the toy box and lets the player make, take and hand them over (ADR 0222; after [`Self::add_menu`] and,
    /// for a node's things, [`Self::add_network`]): between frames an island per thing, showing its package from `folder`, in
    /// `PosesIn` what the hands do, in `Avatars` the things' own step after their holders', in `Extract` the marks. Without a node
    /// the box has what is in the folder.
    pub fn add_toys(&mut self, folder: Option<toys::Folder>) {
        let load = folder.clone().map(|f| package::item_finder(f.dir, f.keys));
        let unknown = Package::new(civbb_corpus::items::unknown(), Vec::new());
        self.toys = Some(Library::new(unknown, load));
        self.world.insert_resource(Toys::new(folder));
        self.world.insert_resource(Effects::default());
        let reach = (reach_system.after(player_system).after(trackers_system)).after(stage_system);
        self.world.init_resource::<Grabs>();
        self.schedule.add_systems((
            (reach, grab_system, arms_system).chain().in_set(Step::PosesIn),
            hold_system.after(contacts_system).in_set(Step::CrossAvatar),
            things_system.after(islands_system).in_set(Step::Avatars),
            effects_system.after(things_system).in_set(Step::Avatars),
            marks_system.before(extract_system).in_set(Step::Extract),
        ));
    }

    /// Keeps what the player sets (ADR 0230, after [`Self::add_player`]). What there is gets its kept values now, what is added
    /// later and every avatar put on at the start of the next frame; at a frame's end changes are noticed.
    pub fn add_kept(&mut self, kept: Kept) {
        self.world.insert_resource(kept);
        (self.world.run_system_once(give_system)).expect("the player's resources are there");
        let give = give_system.before(menu_system).before(vr_system).before(player_system);
        self.schedule
            .add_systems((give.in_set(Step::PosesIn), notice_system.in_set(Step::Extract)));
    }

    /// The packages things are shown with, once added.
    pub fn items_mut(&mut self) -> Option<&mut Library> {
        self.toys.as_mut()
    }

    /// The packages remote players are shown with, once added.
    pub fn library_mut(&mut self) -> Option<&mut Library> {
        self.library.as_mut()
    }

    /// Adds `island` as an entity, after every island already spawned.
    pub fn spawn(&mut self, island: Island) -> Entity {
        let e = self.world.spawn((Spawned(self.spawned), island)).id();
        self.spawned += 1;
        self.order.push(e);
        e
    }

    /// Puts `world` at the origin: its island, what to walk on, its rules, its stations and its scripts (ADR 0281).
    /// Before [`Self::add_player`].
    pub fn add_world(&mut self, world: &Handle) -> Entity {
        (self.world).insert_resource(WorldMesh::from_document(&world.avatar, Pose::IDENTITY));
        self.world.insert_resource(Start::of(&world.avatar));
        let island = self.spawn_package(world, u64::MAX, false, Pose::IDENTITY);
        self.world.insert_resource(WorldRules::of(&world.avatar));
        self.world.spawn_batch(Station::with_nodes(&world.avatar));
        if let Some(module) = &world.scripts {
            let fixed = self.world.get_resource::<Fixed>().copied();
            (self.world).insert_resource(Scripts::new(island, &world.avatar, module, fixed));
            self.schedule.add_systems(scripts_system.in_set(Step::Scripts));
            // Seats go with what they move (ADR 0307).
            self.schedule.add_systems(follow_system.in_set(Step::CommandApply));
            // What they move collides where it is (ADR 0285), for all that moves the player.
            let system = collision_system.before(return_system);
            self.schedule.add_systems(system.in_set(Step::PosesIn));
            self.world.init_resource::<Press>();
            self.world.insert_resource(Boxes::of(&world.avatar));
            let press = press_system
                .after(collision_system)
                .after(menu_system)
                .before(player_system);
            self.schedule.add_systems(press.in_set(Step::PosesIn));
            self.world.init_resource::<Pickups>();
            let pickups = (pickups_system.after(player_system).after(trackers_system))
                .after(reach_system)
                .after(stage_system)
                .after(menu_system)
                .before(grab_system);
            self.schedule.add_systems(pickups.in_set(Step::PosesIn));
            let carry = carry_system.after(islands_system);
            self.schedule.add_systems(carry.in_set(Step::Avatars));
            let ring = press_marks_system.after(plates_system).before(extract_system);
            self.schedule.add_systems(ring.in_set(Step::Extract));
            let note = note_system.after(plates_system).before(extract_system);
            self.schedule.add_systems(note.in_set(Step::Extract));
        }
        island
    }

    /// Spawns an island showing `package`, after every island already spawned.
    pub fn spawn_package(&mut self, package: &Handle, id: u64, local: bool, origin: Pose) -> Entity {
        let e = self.spawn(Island::new(Arc::clone(&package.model), id, local, origin));
        self.world.entity_mut(e).insert(Shows(Arc::clone(package)));
        e
    }

    /// The place of island `e` in [`Runtime::islands`]; `None` if it is gone.
    pub(crate) fn place_of(&self, e: Entity) -> Option<usize> {
        self.order.iter().position(|&o| o == e)
    }

    /// What the island at `place` in [`Runtime::islands`] shows.
    pub(crate) fn package_at(&self, place: usize) -> Option<&Handle> {
        let shows = self.world.get::<Shows>(*self.order.get(place)?);
        shows.map(|s| &s.0)
    }

    /// Removes the island `e`; the others keep their order. Returns whether it was there.
    pub fn despawn(&mut self, e: Entity) -> bool {
        let Some(k) = self.order.iter().position(|&o| o == e) else {
            return false;
        };
        self.order.remove(k);
        self.world.despawn(e)
    }

    /// Runs one frame of `dt` seconds; returns its per-system counters (CPU time).
    pub fn step(&mut self, dt: f32) -> Counters {
        self.world.insert_resource(Dt(dt));
        self.schedule.run(&mut self.world);
        if let Some(mut library) = self.library.take() {
            remote::sync(self, &mut library);
            self.library = Some(library);
        }
        if let Some(mut library) = self.toys.take() {
            toys::sync(self, &mut library);
            self.toys = Some(library);
        }
        profile::frame_mark();
        *self.world.resource::<Counters>()
    }

    /// Every island, in spawn order.
    pub fn islands(&self) -> Vec<&Island> {
        self.order
            .iter()
            .map(|&e| self.world.get::<Island>(e).expect("islands in the order are live"))
            .collect()
    }

    /// The `k`th live island in spawn order.
    pub fn island_mut(&mut self, k: usize) -> Mut<'_, Island> {
        self.world
            .get_mut::<Island>(self.order[k])
            .expect("islands in the order are live")
    }

    /// The number of islands.
    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// No islands spawned.
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}
