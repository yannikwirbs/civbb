//! Validation of the world role: its stations and rules (ADR 0271).

use crate::world::World;

use super::V;

impl V {
    pub(super) fn world(&mut self, world: &World, nodes: usize) {
        self.cap(world.stations.len(), self.caps.stations, "world.stations");
        for (i, s) in world.stations.iter().enumerate() {
            let p = |node| move || format!("world.stations[{i}].{node}");
            self.index(s.seat as usize, nodes, p("seat"), "node");
            self.index(s.exit as usize, nodes, p("exit"), "node");
        }
        if let Some(h) = world.rules.eye_height {
            let p = || "world.rules.eye_height".to_owned();
            let ok = [h.min, h.max].iter().all(|v| v.is_finite() && *v > 0.0) && h.min <= h.max;
            self.ensure(ok, p, "not 0 < min <= max");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::hierarchy::NodeIndex;
    use crate::package::ContentKind;
    use crate::testutil::sample_avatar;
    use crate::world::{EyeHeights, Station};
    use crate::{Caps, Document, Role, validate};

    use super::*;

    fn sample(stations: Vec<Station>, eye_height: Option<[f32; 2]>) -> Document {
        let mut document = sample_avatar();
        let mut world = World {
            stations,
            ..World::default()
        };
        world.rules.eye_height = eye_height.map(|[min, max]| EyeHeights { min, max });
        document.role = Role::World(world);
        document
    }

    fn station(seat: NodeIndex, exit: NodeIndex) -> Station {
        Station {
            seat,
            exit,
            seated: true,
        }
    }

    fn errors(world: &Document) -> String {
        match validate(world, &Caps::of(ContentKind::World), |_| true) {
            Ok(()) => String::new(),
            Err(errors) => errors.iter().map(|e| format!("{e}\n")).collect(),
        }
    }

    #[test]
    fn a_hostile_world_is_refused() {
        let nodes = sample_avatar().hierarchy.nodes.len() as NodeIndex;
        assert_eq!(errors(&sample(vec![station(0, nodes - 1)], Some([1.0, 1.0]))), "");
        let cap = Caps::of(ContentKind::World).stations;
        assert_eq!(errors(&sample(vec![station(0, 0); cap], None)), "");
        let cases = [
            ("world.stations[1].seat", vec![station(0, 0), station(nodes, 0)], None),
            ("world.stations[0].exit", vec![station(0, u32::MAX)], None),
            ("world.stations: ", vec![station(0, 0); cap + 1], None),
            ("world.rules.eye_height", Vec::new(), Some([f32::NAN, 1.0])),
            ("world.rules.eye_height", Vec::new(), Some([1.0, f32::INFINITY])),
            ("world.rules.eye_height", Vec::new(), Some([0.0, 1.0])),
            ("world.rules.eye_height", Vec::new(), Some([-1.0, 1.0])),
            ("world.rules.eye_height", Vec::new(), Some([2.0, 1.0])),
        ];
        for (path, stations, heights) in cases {
            let found = errors(&sample(stations, heights));
            assert!(found.starts_with(path), "{path}: {found:?}");
        }
    }
}
