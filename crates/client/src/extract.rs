//! The render snapshot: what the renderer reads of a frame, copied out of the islands by the `Extract` step so a
//! render thread can draw frame N-1 while the schedule simulates frame N (design doc §5 step 9, ADR 0103).

use std::sync::Arc;

use bevy_ecs::prelude::*;
use civbb_core::math::Pose;
use civbb_core::schedule::Dt;
use civbb_core::{Counters, System, jobs};
use civbb_format::material::Material;
use civbb_format::math::{Mat4, Vec3};
use civbb_format::mesh::Mesh;
use civbb_render::{Look, Surface};

use crate::effects::Effects;
use crate::frame::{Fixed, Shows, Spawned, Workers, recycle};
use crate::island::Island;
use crate::menu::Overlay;
use crate::mirror::Mirror;
use crate::package::Handle;
use crate::view::skin_matrices;

/// Where the frame is seen from.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Camera {
    /// The camera position.
    pub eye: Vec3,
    /// The point looked at.
    pub target: Vec3,
    /// Vertical field of view in radians.
    pub fov_y: f32,
    /// The background, linear.
    pub clear: [f32; 4],
    /// Where the headset's play space sits in the world, placed by the VR player (ADR 0125); `None` puts it below
    /// the camera ([`crate::xr::stage`]).
    pub stage: Option<Pose>,
}

/// Which views show an entry of a snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Seen {
    /// All of them.
    #[default]
    Everywhere,
    /// The eyes', not a mirror's: an avatar drawn without its head for its own first-person view, and what it wears there, not drawn
    /// at all.
    Directly,
    /// Only a mirror's: these as they are.
    InMirror,
}

/// One island as the renderer reads it.
pub struct IslandSnapshot {
    /// The island's key, stable while it lives: the render thread keys its GPU instance by it (ADR 0104).
    pub key: u64,
    /// The package it shows.
    pub package: Handle,
    /// The views that show it.
    pub seen: Seen,
    /// Where the avatar's root parent is in the world.
    pub origin: Vec3,
    /// Its size against its size as built.
    pub scale: f32,
    /// How much of it is left out, below 1: nothing is drawn of an island that is all faded.
    pub faded: f32,
    /// Per mesh, its skinning matrices; `None` for a mesh whose node is inactive.
    pub joints: Vec<Option<Vec<Mat4>>>,
    /// Per mesh, its blendshape weights.
    pub weights: Vec<Vec<f32>>,
    /// The island's animated materials, in [`crate::Model::animated_materials`] order.
    pub materials: Vec<Material>,
    /// Per material that scripts can set, what it was last painted and as which paint; empty while none is.
    pub painted: Vec<Option<(u64, Material)>>,
    /// Paints of the island so far.
    pub paints: u64,
    /// Per mesh, the material of each submesh when the animator swaps any; empty otherwise.
    pub slots: Vec<Vec<u32>>,
    /// Per mesh, the buffer of its matrices while its node is inactive.
    spare: Vec<Vec<Mat4>>,
}

/// A frame as the renderer reads it. Reused across frames: extracting overwrites everything without freeing.
#[derive(Resource, Default)]
pub struct Snapshot {
    /// The camera.
    pub camera: Camera,
    /// Seconds, for materials that move: the frames' time steps added up, from 0 again every hour so that it stays exact.
    /// 0 in a snapshot no step made.
    pub time: f32,
    /// Every island, in spawn order; after them, with a mirror or in a driven run (ADR 0314), a second entry for one that is hidden or whose head is, under
    /// the complement of its key ([`Seen::InMirror`]).
    pub islands: Vec<IslandSnapshot>,
    /// The mirror, while it is on (ADR 0174).
    pub mirror: Option<Surface>,
    /// What is done to the view of the scene (ADR 0253).
    pub look: Look,
    /// Screen-space UI over the frame (ADR 0117).
    pub overlay: Overlay,
}

/// One island to copy: its key, the package it shows, the island.
type Source<'a> = (u64, &'a Handle, &'a Island);
/// An entry of the snapshot with what it shows.
type Entry<'s, 'a> = (&'s mut IslandSnapshot, Source<'a>, Seen);

/// What the extract step gathers each frame, kept so that it allocates nothing.
#[derive(Default)]
pub(crate) struct Buffers {
    sources: Vec<(Spawned, Source<'static>, Seen)>,
    entries: Vec<Entry<'static, 'static>>,
    /// The frames' time steps added up, for [`Snapshot::time`].
    time: f64,
}

impl Snapshot {
    /// Makes `island` with its key and the package it shows the whole snapshot.
    pub fn extract(&mut self, island: Source, camera: Camera) {
        let mut entries = Vec::new();
        let all = &mut vec![(Spawned(0), island, Seen::Everywhere)];
        self.entries(all, camera, false, &mut entries);
        for (s, source, seen) in entries {
            s.fill(source, seen);
        }
    }

    /// Sets the camera and the entries, keeping existing ones' buffers; pairs each with its island of `all`, to which it adds those
    /// that a mirror shows in another way, if there is one or `others` look at them too.
    fn entries<'s, 'a>(
        &'s mut self,
        all: &mut Vec<(Spawned, Source<'a>, Seen)>,
        camera: Camera,
        others: bool,
        entries: &mut Vec<Entry<'s, 'a>>,
    ) {
        self.camera = camera;
        if self.mirror.is_some() || others {
            for k in 0..all.len() {
                let (spawned, (key, package, island), _) = all[k];
                if island.hide_all || island.hidden().is_some() {
                    all[k].2 = Seen::Directly;
                    all.push((spawned, (!key, package, island), Seen::InMirror));
                }
            }
        }
        self.islands.truncate(all.len());
        for &(_, (key, package, _), seen) in &all[self.islands.len()..] {
            self.islands.push(IslandSnapshot {
                key,
                package: Arc::clone(package),
                seen,
                origin: [0.0; 3],
                scale: 1.0,
                faded: 0.0,
                joints: Vec::new(),
                weights: Vec::new(),
                materials: Vec::new(),
                painted: Vec::new(),
                paints: 0,
                slots: Vec::new(),
                spare: Vec::new(),
            });
        }
        let pairs = self.islands.iter_mut().zip(all.iter());
        entries.extend(pairs.map(|(s, &(_, source, seen))| (s, source, seen)));
    }
}

impl IslandSnapshot {
    /// Overwrites the entry with the island of `source`, for the views `seen`.
    fn fill(&mut self, (key, package, island): Source, seen: Seen) {
        // Entries go by position: one that shows another island holds nothing of this one's paint.
        if self.key != key || !Arc::ptr_eq(&self.package, package) {
            self.painted.clear();
            self.paints = 0;
        }
        (self.key, self.seen) = (key, seen);
        if !Arc::ptr_eq(&self.package, package) {
            self.package = Arc::clone(package);
        }
        let avatar = &package.avatar;
        (self.origin, self.scale, self.faded) = (island.origin.pos, island.origin.scale, island.faded);
        island.shape_weights(&mut self.weights);
        island.materials(&mut self.materials);
        let (painted, paints) = island.painted();
        self.painted.resize_with(painted.len(), || None);
        for (held, new) in self.painted.iter_mut().zip(painted) {
            if new.as_ref().is_some_and(|new| new.0 > self.paints) {
                held.clone_from(new);
            }
        }
        self.paints = paints;
        self.joints.resize(avatar.meshes.len(), None);
        self.slots.resize_with(avatar.meshes.len(), Vec::new);
        self.spare.resize_with(avatar.meshes.len(), Vec::new);
        let drawn = island.drawn();
        let hidden = island.hidden().filter(|_| seen != Seen::InMirror);
        for (m, mesh) in avatar.meshes.iter().enumerate() {
            if drawn[m] && self.faded < 1.0 && (!island.hide_all || seen == Seen::InMirror) {
                let joints = self.joints[m].get_or_insert_with(|| std::mem::take(&mut self.spare[m]));
                skin_matrices(mesh, island, joints);
                // An unskinned mesh that a script shows on another node (ADR 0296).
                if let Some(node) = island.place_of(m)
                    && mesh.skin.as_ref().is_none_or(|s| s.joints.is_empty())
                {
                    joints[0] = island.matrix(node);
                }
                if let Some((under, head)) = hidden {
                    shrink(mesh, under, head.pos, joints);
                }
            } else if let Some(joints) = self.joints[m].take() {
                self.spare[m] = joints;
            }
            island.submesh_materials(avatar, m as u32, &mut self.slots[m]);
        }
    }
}

/// Replaces the skinning matrices of `mesh` that the nodes marked in `under` place with one that puts every vertex at
/// `at`: the head hidden from its own first-person view (ADR 0106).
fn shrink(mesh: &Mesh, under: &[bool], at: Vec3, joints: &mut [Mat4]) {
    let mut collapsed = [0.0; 16];
    (collapsed[12], collapsed[13], collapsed[14], collapsed[15]) = (at[0], at[1], at[2], 1.0);
    let nodes = match &mesh.skin {
        Some(skin) if !skin.joints.is_empty() => &skin.joints[..],
        _ => std::slice::from_ref(&mesh.node),
    };
    for (m, &n) in joints.iter_mut().zip(nodes) {
        if under[n as usize] {
            *m = collapsed;
        }
    }
}

/// What of the frame besides the islands a world may have.
type Extras<'w> = (
    Option<Res<'w, Overlay>>,
    Option<Res<'w, Mirror>>,
    Option<Res<'w, Effects>>,
    Option<Res<'w, Fixed>>,
);

/// The extract system of [`civbb_core::schedule::Step::Extract`]: every island showing a package into the
/// [`Snapshot`] resource, in spawn order, one job per island on the [`Workers`] pool (#137).
pub(crate) fn extract_system(
    q: Query<(Entity, &Spawned, &Shows, &Island)>,
    camera: Res<Camera>,
    (workers, dt): (Res<Workers>, Res<Dt>),
    (overlay, mirror, effects, fixed): Extras,
    mut snapshot: ResMut<Snapshot>,
    mut counters: ResMut<Counters>,
    mut buffers: Local<Buffers>,
) {
    buffers.time = (buffers.time + f64::from(dt.0)) % 3600.0;
    snapshot.time = buffers.time as f32;
    let s = &mut snapshot.overlay;
    match overlay {
        // Field by field: the vertex list keeps its allocation. Taken apart without `..`, so that a new field that
        // is not copied does not compile.
        Some(o) => {
            let Overlay {
                list,
                atlas,
                icons,
                panel,
                vignette,
                ray,
                microphone,
                silenced,
                plates,
                note,
                quests,
                talkers,
                marks,
                presses,
                image,
            } = &*o;
            s.list.vertices.clone_from(&list.vertices);
            (s.atlas, s.icons, s.panel, s.vignette, s.ray) = (atlas.clone(), *icons, *panel, *vignette, *ray);
            (s.microphone, s.silenced, s.image) = (*microphone, *silenced, *image);
            s.plates.clone_from(plates);
            s.note.clone_from(note);
            s.quests.clone_from(quests);
            s.talkers.clone_from(talkers);
            s.marks.clone_from(marks);
            s.presses.clone_from(presses);
        }
        None => *s = Overlay::default(),
    }
    snapshot.mirror = mirror.filter(|m| m.on).map(|m| m.surface);
    snapshot.look = effects.map(|e| e.0).unwrap_or_default();
    let mut all: Vec<(Spawned, Source, Seen)> = recycle(std::mem::take(&mut buffers.sources));
    let shown = q.iter();
    all.extend(shown.map(|(e, spawned, shows, island)| (*spawned, (e.to_bits(), &shows.0, island), Seen::Everywhere)));
    all.sort_unstable_by_key(|(spawned, ..)| *spawned);
    let mut entries = recycle(std::mem::take(&mut buffers.entries));
    // A driven run's other cameras see what a mirror does.
    snapshot.entries(&mut all, *camera, fixed.is_some(), &mut entries);
    counters.merge(&jobs::islands(&workers.0, &mut entries, |(s, source, seen), c| {
        c.time(System::Extract, || s.fill(*source, *seen));
    }));
    buffers.entries = recycle(entries);
    buffers.sources = recycle(all);
}

#[cfg(test)]
mod tests {
    use civbb_format::material::MaterialField;
    use civbb_format::world::{Asset, MaterialName, Meaning, Scripts, World};
    use civbb_format::{BlobId, Role};

    use super::*;

    #[test]
    fn an_entry_that_shows_another_island_takes_its_paint() {
        let mut document = civbb_corpus::world();
        let mut scripts = Scripts::new(BlobId::of(b"module"));
        scripts.assets = vec![Asset::Material(0)];
        scripts.names = vec![MaterialName {
            material: 0,
            name: "_Glossiness".into(),
            means: Meaning::Number(MaterialField::Roughness),
            start: None,
        }];
        document.role = Role::World(World {
            scripts: Some(scripts),
            ..World::default()
        });
        let paint = [document.materials[0].clone(), document.materials[0].clone()];
        let [mut first, mut second] = paint;
        (first.name, second.name) = ("first".into(), "second".into());
        let package = crate::package::Package::new(document, Vec::new());
        let islands = [(1, &first), (2, &second)].map(|(id, material)| {
            let mut island = Island::new(Arc::clone(&package.model), id, false, Pose::IDENTITY);
            island.step(0.01, &mut Counters::default());
            island.paint(0, material);
            island
        });
        let mut snapshot = Snapshot::default();
        for (key, (island, material)) in (1..).zip(islands.iter().zip([&first, &second])) {
            snapshot.extract((key, &package, island), Camera::default());
            assert_eq!(snapshot.islands[0].painted, [Some((1, material.clone()))]);
        }
    }

    #[test]
    fn the_snapshots_time_adds_up_the_steps_and_wraps() {
        let mut runtime = crate::frame::Runtime::default();
        runtime.extract_to_snapshot();
        let mut after = |dt| {
            runtime.step(dt);
            runtime.world.resource::<Snapshot>().time
        };
        assert_eq!([after(0.5), after(0.25), after(3600.0)], [0.5, 0.75, 0.75]);
    }
}
