//! The render snapshot: what the renderer reads of a frame, copied out of the islands by the `Extract` step so a
//! render thread can draw frame N-1 while the schedule simulates frame N (design doc §5 step 9, ADR 0103).

use std::sync::Arc;

use bevy_ecs::prelude::*;
use civbb_core::math::Pose;
use civbb_core::{Counters, System, jobs};
use civbb_format::material::Material;
use civbb_format::math::{Mat4, Vec3};
use civbb_format::mesh::Mesh;
use civbb_render::Surface;

use crate::frame::{Shows, Spawned, Workers};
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
    /// Per mesh, its skinning matrices; `None` for a mesh whose node is inactive.
    pub joints: Vec<Option<Vec<Mat4>>>,
    /// Per mesh, its blendshape weights.
    pub weights: Vec<Vec<f32>>,
    /// The island's animated materials, in [`crate::Model::animated_materials`] order.
    pub materials: Vec<Material>,
    /// Per mesh, the material of each submesh when the animator swaps any; empty otherwise.
    pub slots: Vec<Vec<u32>>,
}

/// A frame as the renderer reads it. Reused across frames: extracting overwrites everything without freeing.
#[derive(Resource, Default)]
pub struct Snapshot {
    /// The camera.
    pub camera: Camera,
    /// Every island, in spawn order; after them, with a mirror, a second entry for one that is hidden or whose head is, under
    /// the complement of its key ([`Seen::InMirror`]).
    pub islands: Vec<IslandSnapshot>,
    /// The mirror, while it is on (ADR 0174).
    pub mirror: Option<Surface>,
    /// Screen-space UI over the frame (ADR 0117).
    pub overlay: Overlay,
}

/// One island to copy: its key, the package it shows, the island.
type Source<'a> = (u64, &'a Handle, &'a Island);

impl Snapshot {
    /// Copies `islands`, each with its key and the package it shows, and `camera` into the snapshot.
    pub fn extract<'a>(&mut self, islands: impl ExactSizeIterator<Item = Source<'a>>, camera: Camera) {
        for (s, source, seen) in self.entries(islands, camera) {
            s.fill(source, seen);
        }
    }

    /// [`Snapshot::extract`] with one job per island on `pool`; returns the jobs' counters, [`System::Extract`] once
    /// per island.
    pub fn extract_on<'a>(
        &mut self,
        pool: &jobs::Pool,
        islands: impl ExactSizeIterator<Item = Source<'a>>,
        camera: Camera,
    ) -> Counters {
        let mut entries = self.entries(islands, camera);
        jobs::islands(pool, &mut entries, |(s, source, seen), c| {
            c.time(System::Extract, || s.fill(*source, *seen));
        })
    }

    /// Sets the camera and the entries, keeping existing ones' buffers; pairs each with its island.
    fn entries<'s, 'a>(
        &'s mut self,
        islands: impl ExactSizeIterator<Item = Source<'a>>,
        camera: Camera,
    ) -> Vec<(&'s mut IslandSnapshot, Source<'a>, Seen)> {
        self.camera = camera;
        let mut all: Vec<_> = islands.map(|i| (i, Seen::Everywhere)).collect();
        if self.mirror.is_some() {
            for k in 0..all.len() {
                let (key, package, island) = all[k].0;
                if island.hide_all || island.hidden().is_some() {
                    all[k].1 = Seen::Directly;
                    all.push(((!key, package, island), Seen::InMirror));
                }
            }
        }
        self.islands.truncate(all.len());
        for &((key, package, _), seen) in &all[self.islands.len()..] {
            self.islands.push(IslandSnapshot {
                key,
                package: Arc::clone(package),
                seen,
                origin: [0.0; 3],
                joints: Vec::new(),
                weights: Vec::new(),
                materials: Vec::new(),
                slots: Vec::new(),
            });
        }
        (self.islands.iter_mut().zip(all))
            .map(|(s, (source, seen))| (s, source, seen))
            .collect()
    }
}

impl IslandSnapshot {
    /// Overwrites the entry with the island of `source`, for the views `seen`.
    fn fill(&mut self, (key, package, island): Source, seen: Seen) {
        (self.key, self.seen) = (key, seen);
        if !Arc::ptr_eq(&self.package, package) {
            self.package = Arc::clone(package);
        }
        let avatar = &package.avatar;
        self.origin = island.origin.pos;
        island.shape_weights(&mut self.weights);
        island.materials(&mut self.materials);
        self.joints.resize(avatar.meshes.len(), None);
        self.slots.resize_with(avatar.meshes.len(), Vec::new);
        let drawn = island.drawn();
        let hidden = island.hidden().filter(|_| seen != Seen::InMirror);
        for (m, mesh) in avatar.meshes.iter().enumerate() {
            if drawn[m] && (!island.hide_all || seen == Seen::InMirror) {
                let joints = self.joints[m].get_or_insert_with(Vec::new);
                skin_matrices(mesh, island, joints);
                if let Some((under, head)) = hidden {
                    shrink(mesh, under, head.pos, joints);
                }
            } else {
                self.joints[m] = None;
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

/// The extract system of [`civbb_core::schedule::Step::Extract`]: every island showing a package into the
/// [`Snapshot`] resource, in spawn order, one job per island on the [`Workers`] pool (#137).
pub(crate) fn extract_system(
    q: Query<(Entity, &Spawned, &Shows, &Island)>,
    camera: Res<Camera>,
    workers: Res<Workers>,
    (overlay, mirror): (Option<Res<Overlay>>, Option<Res<Mirror>>),
    mut snapshot: ResMut<Snapshot>,
    mut counters: ResMut<Counters>,
) {
    let s = &mut snapshot.overlay;
    match overlay {
        // Field by field: the vertex list keeps its allocation.
        Some(o) => {
            s.list.vertices.clone_from(&o.list.vertices);
            (s.atlas, s.icons, s.panel, s.vignette, s.ray) = (o.atlas.clone(), o.icons, o.panel, o.vignette, o.ray);
            s.microphone = o.microphone;
            s.talkers.clone_from(&o.talkers);
            s.marks.clone_from(&o.marks);
        }
        None => *s = Overlay::default(),
    }
    snapshot.mirror = mirror.filter(|m| m.on).map(|m| m.surface);
    let mut all: Vec<_> = q.iter().collect();
    all.sort_unstable_by_key(|(_, spawned, ..)| **spawned);
    let islands = all
        .into_iter()
        .map(|(e, _, shows, island)| (e.to_bits(), &shows.0, island));
    counters.merge(&snapshot.extract_on(&workers.0, islands, *camera));
}
