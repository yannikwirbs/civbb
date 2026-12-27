//! Validation of what moves nodes after the animator: chains, colliders, contacts and constraints.

use crate::constraint::{Constraint, ConstraintKind, WorldUp};
use crate::dynamics::{Chain, Collider, ContactShape, ContactVolume, Contacts, Dynamics, Graded, Limit, Shape};

use super::{MAX_LENGTH, MAX_SETTING, V};

impl V {
    pub(super) fn dynamics(&mut self, d: &Dynamics, nodes: usize) {
        let colliders = d.colliders.len();
        self.cap(d.chains.len(), self.caps.chains, "dynamics.chains");
        self.cap(colliders, self.caps.colliders, "dynamics.colliders");
        self.cap(d.global.len(), self.caps.global_colliders, "dynamics.global");
        let sum = |f: fn(&Chain) -> usize| d.chains.iter().map(f).sum();
        self.cap(
            sum(|c| c.ignore.len()),
            self.caps.chain_ignored,
            "total nodes ignored by chains",
        );
        self.cap(
            sum(|c| c.colliders.len()),
            self.caps.chain_colliders,
            "total colliders of chains",
        );
        // Per collider, the last chain that named it.
        let mut named = vec![usize::MAX; colliders];
        for (i, ch) in d.chains.iter().enumerate() {
            let p = || format!("dynamics.chains[{i}]");
            self.index(ch.root as usize, nodes, p, "root node");
            for n in &ch.ignore {
                self.index(*n as usize, nodes, p, "ignored node");
            }
            for col in &ch.colliders {
                self.index(*col as usize, colliders, p, "collider");
                let last = named.get_mut(*col as usize).map(|n| std::mem::replace(n, i));
                self.ensure(last != Some(i), p, "collider named twice");
            }
            self.bounded(&ch.endpoint, MAX_LENGTH, p);
            let mut graded = vec![
                &ch.pull,
                &ch.spring,
                &ch.stiffness,
                &ch.gravity,
                &ch.gravity_falloff,
                &ch.immobile,
                &ch.radius,
                &ch.max_stretch,
                &ch.max_squish,
            ];
            match &ch.limit {
                Limit::None => {}
                Limit::Angle { max_angle, rotation } | Limit::Hinge { max_angle, rotation } => {
                    graded.push(max_angle);
                    self.bounded(rotation, MAX_SETTING, p);
                }
                Limit::Polar {
                    max_pitch,
                    max_yaw,
                    rotation,
                } => {
                    graded.extend([max_pitch, max_yaw]);
                    self.bounded(rotation, MAX_SETTING, p);
                }
            }
            for g in graded {
                self.graded(g, p);
            }
            for e in ch.outputs.entries().into_iter().flatten() {
                self.written(e, p, "entry");
            }
        }
        for (i, col) in d.colliders.iter().enumerate() {
            self.collider(col, nodes, || format!("dynamics.colliders[{i}]"));
        }
        for (i, col) in d.global.iter().enumerate() {
            let p = || format!("dynamics.global[{i}]");
            self.collider(col, nodes, p);
            let hand = col.shape != Shape::Plane && !col.inside;
            self.ensure(hand, p, "not a sphere or capsule that pushes outwards");
        }
        self.cap(d.shared.len(), self.caps.shared_colliders, "dynamics.shared");
        for (i, s) in d.shared.iter().enumerate() {
            let p = || format!("dynamics.shared[{i}]");
            self.index(s.collider as usize, d.colliders.len(), p, "collider");
            if let Some(col) = d.colliders.get(s.collider as usize) {
                let hand = col.shape != Shape::Plane && !col.inside;
                self.ensure(hand, p, "not a sphere or capsule that pushes outwards");
            }
        }
    }

    fn collider(&mut self, col: &Collider, nodes: usize, path: impl Fn() -> String) {
        self.index(col.node as usize, nodes, &path, "node");
        let dims = match col.shape {
            Shape::Sphere { radius } => vec![radius],
            Shape::Capsule { radius, height } => vec![radius, height],
            Shape::Plane => vec![],
        };
        self.bounded(&col.position, MAX_LENGTH, &path);
        self.bounded(&dims, MAX_LENGTH, &path);
        self.rotation(&col.rotation, path);
    }

    pub(super) fn contacts(&mut self, c: &Contacts, nodes: usize) {
        self.cap(c.senders.len() + c.receivers.len(), self.caps.contacts, "contacts");
        let senders = c.senders.iter().map(|s| (&s.volume, &s.tags, None));
        let receivers = c.receivers.iter().map(|r| (&r.volume, &r.tags, r.parameter));
        for (i, (vol, tags, param)) in senders.chain(receivers).enumerate() {
            let p = || format!("contacts[{i}]");
            self.volume(vol, nodes, p);
            for t in tags {
                self.string(t, p);
            }
            if let Some(e) = param {
                self.written(e, p, "entry");
            }
        }
        for (i, r) in c.receivers.iter().enumerate() {
            self.finite(&[r.min_velocity], || format!("contacts.receivers[{i}]"));
        }
    }

    pub(super) fn constraints(&mut self, constraints: &[Constraint], nodes: usize) {
        self.cap(constraints.len(), self.caps.constraints, "constraints");
        let sources = constraints.iter().map(|k| k.sources.len()).sum();
        self.cap(sources, self.caps.constraint_sources, "total constraint sources");
        for (i, k) in constraints.iter().enumerate() {
            let p = || format!("constraints[{i}]");
            self.index(k.target as usize, nodes, p, "target node");
            for s in &k.sources {
                self.index(s.node as usize, nodes, p, "source node");
                self.transform(&s.offset, p);
                self.bounded(&[s.weight], MAX_SETTING, p);
            }
            self.transform(&k.rest, p);
            self.bounded(&[k.weight], MAX_SETTING, p);
            let (numbers, up) = match &k.kind {
                ConstraintKind::Position { offset }
                | ConstraintKind::Rotation { offset }
                | ConstraintKind::Scale { offset } => (offset.to_vec(), None),
                ConstraintKind::Parent { .. } | ConstraintKind::RestRotation => (vec![], None),
                ConstraintKind::RestRoll { axis } | ConstraintKind::RestAim { axis } => (axis.to_vec(), None),
                ConstraintKind::Aim {
                    offset,
                    aim_axis,
                    up_axis,
                    world_up,
                } => {
                    let (node, v) = match *world_up {
                        WorldUp::Vector { up: v } => (None, v),
                        WorldUp::ObjectUp { node: n } => (Some(n), [0.0; 3]),
                        WorldUp::ObjectRotationUp { node: n, up: v } => (Some(n), v),
                        WorldUp::SceneUp | WorldUp::None => (None, [0.0; 3]),
                    };
                    ([offset.as_slice(), aim_axis, up_axis, &v].concat(), node)
                }
                ConstraintKind::LookAt {
                    offset,
                    roll,
                    world_up_node,
                } => ([offset.as_slice(), &[*roll]].concat(), *world_up_node),
            };
            self.bounded(&numbers, MAX_SETTING, p);
            if let Some(n) = up {
                self.index(n as usize, nodes, p, "up node");
            }
        }
    }

    fn graded(&mut self, g: &Graded, path: impl Fn() -> String) {
        let cap = self.caps.graded_points;
        self.ensure(g.curve.len() <= cap, &path, format!("graded curve over {cap} points"));
        self.bounded(&[g.value], MAX_SETTING, &path);
        self.bounded(g.curve.as_flattened(), MAX_SETTING, path);
    }

    fn volume(&mut self, v: &ContactVolume, nodes: usize, path: impl Fn() -> String) {
        self.index(v.node as usize, nodes, &path, "node");
        if let Some(c) = v.component {
            self.index(c as usize, nodes, &path, "component node");
        }
        let dims = match v.shape {
            ContactShape::Sphere { radius } => vec![radius],
            ContactShape::Capsule { radius, height } => vec![radius, height],
            ContactShape::Box { size } => size.to_vec(),
        };
        let ok = dims.iter().all(|d| *d >= 0.0);
        self.ensure(ok, &path, "negative or non-finite contact size");
        self.bounded(&v.position, MAX_LENGTH, &path);
        self.bounded(&dims, MAX_LENGTH, &path);
        self.rotation(&v.rotation, path);
    }
}
