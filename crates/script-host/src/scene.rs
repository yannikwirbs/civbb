//! The objects a module's scripts move: a tree of local transforms, with world values computed as Unity does (ADR 0278).

use civbb_core::math::{add, conj, mul, rotate, sub};
use civbb_format::math::{Quat, Transform, Vec3};

use crate::{AssetKind, Components, Error};

/// Longest chain from an object to its root, the object included: it bounds the cost of a host call.
pub const MAX_DEPTH: usize = 128;
/// Most objects in a scene; handles from 2^20 on are kept for a later generation number.
pub const MAX_OBJECTS: usize = (1 << 20) - 1;

/// One object of a scene.
#[derive(Clone, Copy, Debug)]
pub struct Object {
    /// Index of its parent, which comes before it.
    pub parent: Option<u32>,
    /// Transform relative to the parent.
    pub local: Transform,
    /// Whether it is active itself.
    pub active: bool,
}

/// The objects, in the order of the world document; coordinates are whatever it was filled with.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    objects: Vec<Object>,
    changed: Vec<u32>,
    is_changed: Vec<bool>,
    components: Components,
}

fn finite(v: &[f32]) -> bool {
    v.iter().all(|c| c.is_finite())
}

fn scaled(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

/// Divides by a scale, with 1/0 taken as 0 as Unity does.
fn unscaled(a: Vec3, s: Vec3) -> Vec3 {
    std::array::from_fn(|i| if s[i] == 0.0 { 0.0 } else { a[i] / s[i] })
}

impl Scene {
    /// A scene of these objects. Parents come before their children and no chain is longer than [`MAX_DEPTH`].
    pub fn new(objects: Vec<Object>) -> Result<Self, Error> {
        if objects.len() > MAX_OBJECTS {
            return Err(Error(format!("{} objects, more than {MAX_OBJECTS}", objects.len())));
        }
        let mut depth: Vec<usize> = Vec::with_capacity(objects.len());
        for (i, object) in objects.iter().enumerate() {
            let d = match object.parent {
                None => 1,
                Some(p) if (p as usize) < i => depth[p as usize] + 1,
                Some(p) => return Err(Error(format!("object {i}: parent {p} does not come before it"))),
            };
            if d > MAX_DEPTH {
                return Err(Error(format!("object {i}: more than {MAX_DEPTH} deep")));
            }
            depth.push(d);
        }
        let is_changed = vec![false; objects.len()];
        Ok(Self {
            objects,
            changed: Vec::new(),
            is_changed,
            components: Components::default(),
        })
    }

    /// The same scene with components: `kinds` has a mask of [`crate::Kind::bit`]s for each object, `assets` is the
    /// world's list.
    pub fn with_components(mut self, kinds: Vec<u32>, assets: Vec<AssetKind>) -> Result<Self, Error> {
        if kinds.len() != self.objects.len() {
            return Err(Error(format!(
                "components of {} objects in a scene of {}",
                kinds.len(),
                self.objects.len()
            )));
        }
        if assets.len() > MAX_OBJECTS {
            return Err(Error(format!("{} assets, more than {MAX_OBJECTS}", assets.len())));
        }
        self.components = Components::new(kinds, assets).ok_or_else(|| Error("a component of no kind".into()))?;
        Ok(self)
    }

    /// The components, their values and the deeds.
    pub fn components(&self) -> &Components {
        &self.components
    }

    /// As [`Scene::components`], to change between calls.
    pub fn components_mut(&mut self) -> &mut Components {
        &mut self.components
    }

    /// Number of objects.
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    /// Whether there is no object.
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// An object by index.
    pub fn object(&self, index: u32) -> Option<&Object> {
        self.objects.get(index as usize)
    }

    /// Sets an object's local transform from the host's side (not listed by [`Scene::take_changed`]). A part with a value
    /// that is not finite, and a zero rotation, leave the old one.
    pub fn set_local(&mut self, index: u32, local: Transform) {
        let i = index as usize;
        if i < self.objects.len() {
            self.put_translation(i, local.translation);
            self.put_rotation(i, local.rotation);
            self.put_scale(i, local.scale);
        }
    }

    /// Sets whether an object is active, from the host's side.
    pub fn set_active(&mut self, index: u32, active: bool) {
        if let Some(object) = self.objects.get_mut(index as usize) {
            object.active = active;
        }
    }

    /// World position of an object.
    pub fn position(&self, index: u32) -> Option<Vec3> {
        self.object(index).map(|o| self.point_up(o.parent, o.local.translation))
    }

    /// World rotation of an object.
    pub fn rotation(&self, index: u32) -> Option<Quat> {
        self.object(index).map(|o| self.rotation_up(o.parent, o.local.rotation))
    }

    /// The objects the module changed since the last call, each once, in the order of their first change.
    pub fn take_changed(&mut self) -> Vec<u32> {
        for &i in &self.changed {
            self.is_changed[i as usize] = false;
        }
        std::mem::take(&mut self.changed)
    }

    pub(crate) fn mark(&mut self, i: usize) {
        if !self.is_changed[i] {
            self.is_changed[i] = true;
            self.changed.push(i as u32);
        }
    }

    pub(crate) fn put_translation(&mut self, i: usize, v: Vec3) -> bool {
        let ok = finite(&v);
        if ok {
            self.objects[i].local.translation = v;
        }
        ok
    }

    pub(crate) fn put_rotation(&mut self, i: usize, q: Quat) -> bool {
        let ok = finite(&q) && q != [0.0; 4];
        if ok {
            self.objects[i].local.rotation = q;
        }
        ok
    }

    pub(crate) fn put_scale(&mut self, i: usize, v: Vec3) -> bool {
        let ok = finite(&v);
        if ok {
            self.objects[i].local.scale = v;
        }
        ok
    }

    /// A point given in the space of `of` (world for none), in world space.
    pub(crate) fn point_up(&self, mut of: Option<u32>, mut p: Vec3) -> Vec3 {
        while let Some(a) = of {
            let o = &self.objects[a as usize];
            p = add(o.local.translation, rotate(o.local.rotation, scaled(o.local.scale, p)));
            of = o.parent;
        }
        p
    }

    /// As [`Scene::point_up`], for a vector: without the translations.
    pub(crate) fn vector_up(&self, mut of: Option<u32>, mut v: Vec3) -> Vec3 {
        while let Some(a) = of {
            let o = &self.objects[a as usize];
            v = rotate(o.local.rotation, scaled(o.local.scale, v));
            of = o.parent;
        }
        v
    }

    /// A world point in the space of `of`: from the root down.
    pub(crate) fn point_down(&self, of: Option<u32>, p: Vec3) -> Vec3 {
        self.down(of, p, |o, p| sub(p, o.local.translation))
    }

    /// As [`Scene::point_down`], for a vector.
    pub(crate) fn vector_down(&self, of: Option<u32>, v: Vec3) -> Vec3 {
        self.down(of, v, |_, v| v)
    }

    fn down(&self, mut of: Option<u32>, mut p: Vec3, shift: impl Fn(&Object, Vec3) -> Vec3) -> Vec3 {
        let (mut chain, mut n) = ([0; MAX_DEPTH], 0);
        while let Some(a) = of {
            chain[n] = a;
            n += 1;
            of = self.objects[a as usize].parent;
        }
        for &a in chain[..n].iter().rev() {
            let o = &self.objects[a as usize];
            p = unscaled(rotate(conj(o.local.rotation), shift(o, p)), o.local.scale);
        }
        p
    }

    /// A rotation given in the space of `of`, in world space.
    pub(crate) fn rotation_up(&self, mut of: Option<u32>, mut q: Quat) -> Quat {
        while let Some(a) = of {
            let o = &self.objects[a as usize];
            q = mul(o.local.rotation, q);
            of = o.parent;
        }
        q
    }

    /// A world rotation in the space of `of`; without a parent the same bits.
    pub(crate) fn rotation_down(&self, of: Option<u32>, q: Quat) -> Quat {
        match of {
            None => q,
            Some(p) => {
                let o = &self.objects[p as usize];
                mul(conj(self.rotation_up(o.parent, o.local.rotation)), q)
            }
        }
    }

    /// Whether the object and all its parents are active.
    pub(crate) fn active_in_scene(&self, i: usize) -> bool {
        let mut of = Some(i as u32);
        while let Some(a) = of {
            let o = &self.objects[a as usize];
            if !o.active {
                return false;
            }
            of = o.parent;
        }
        true
    }
}
