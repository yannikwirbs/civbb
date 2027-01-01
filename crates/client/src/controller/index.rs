//! A tree of boxes over the world's triangles, so that rays and walking look only at those near them (ADR 0335).

use civbb_core::math::{add, sub};
use civbb_format::math::Vec3;

use super::EDGE;
use super::moving::{Bounds, around};

/// The most triangles in a leaf.
const LEAF: usize = 4;
/// A triangle with a corner farther out than this, in metres, is nowhere: the ray test overflows there and meets
/// rays at 0 m.
const FAR: f32 = 1e12;

/// One box of the tree.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Node {
    lo: Vec3,
    /// A leaf's first id in [`Index::order`], else its right child; the left one is the next node.
    at: u32,
    hi: Vec3,
    /// A leaf's count of ids; 0 for the others.
    count: u32,
}

/// The tree. The triangles stay where they are: it knows them by their place in the list it was made from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Index {
    /// The root first.
    nodes: Vec<Node>,
    order: Vec<u32>,
}

/// A triangle while the tree is made.
#[derive(Clone, Copy)]
struct Item {
    bounds: Bounds,
    id: u32,
}

impl Item {
    /// The middle of its box along `axis`.
    fn middle(&self, axis: usize) -> f32 {
        0.5 * self.bounds[0][axis] + 0.5 * self.bounds[1][axis]
    }
}

/// The box a triangle is in for the tree: wider than itself by what the ray test lets a ray pass over its edges, and
/// by what is lost in rounding.
fn bounds(t: &[Vec3; 3]) -> Option<Bounds> {
    if !t.iter().flatten().all(|v| v.abs() <= FAR) {
        return None;
    }
    let [lo, hi] = around(*t);
    let (ab, ac) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let by: Vec3 =
        std::array::from_fn(|k| 2.0 * EDGE * (ab[k].abs() + ac[k].abs()) + 1e-5 + 1e-6 * lo[k].abs().max(hi[k].abs()));
    Some([sub(lo, by), add(hi, by)])
}

impl Index {
    /// The tree over `triangles`.
    pub(super) fn of(triangles: &[[Vec3; 3]]) -> Self {
        let mut items: Vec<Item> = (triangles.iter().zip(0..))
            .filter_map(|(t, id)| Some(Item { bounds: bounds(t)?, id }))
            .collect();
        let mut nodes = Vec::with_capacity(items.len() / LEAF * 4 + 1);
        if !items.is_empty() {
            split(&mut items, 0, &mut nodes);
        }
        nodes.shrink_to_fit();
        let order = items.iter().map(|i| i.id).collect();
        Self { nodes, order }
    }

    fn leaf(&self, node: &Node) -> &[u32] {
        &self.order[node.at as usize..][..node.count as usize]
    }

    /// The first triangle on the way from `from` along `along`: how far it is, and its id. `met` says how far one is,
    /// if it is met within what it is given, up to `max` at first and then the best so far. Of triangles equally far it
    /// is the one with the lowest id.
    pub(super) fn first(
        &self,
        from: Vec3,
        along: Vec3,
        max: f32,
        mut met: impl FnMut(u32, f32) -> Option<f32>,
    ) -> Option<(f32, u32)> {
        let finite = from.iter().chain(&along).all(|v| v.is_finite());
        if self.nodes.is_empty() || !finite || max.is_nan() {
            return None;
        }
        // Not zero: nothing times infinity is no number, and a box would be missed.
        let inverse = along.map(|a| 1.0 / if a.abs() < 1e-20 { 1e-20 } else { a });
        let slack = 1e-5 + 1e-6 * from.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let (low, high) = (from.map(|v| v + slack), from.map(|v| v - slack));
        // How far the ray is when it enters the box; infinitely for one it misses.
        let enter = |n: &Node| {
            let (mut start, mut end) = (0.0f32, f32::INFINITY);
            for k in 0..3 {
                let (a, b) = ((n.lo[k] - low[k]) * inverse[k], (n.hi[k] - high[k]) * inverse[k]);
                (start, end) = (start.max(a.min(b)), end.min(a.max(b)));
            }
            if start <= end { start } else { f32::INFINITY }
        };
        let mut best: Option<(f32, u32)> = None;
        let mut limit = max;
        // One node waits for each level above, and the tree has at most 32.
        let mut stack = [(0u32, 0.0f32); 40];
        stack[0] = (0, enter(&self.nodes[0]));
        let mut len = 1;
        while len > 0 {
            len -= 1;
            let (k, start) = stack[len];
            if start > limit + slack {
                continue;
            }
            let node = &self.nodes[k as usize];
            if node.count > 0 {
                for &id in self.leaf(node) {
                    let better = |b: (f32, u32), t: f32| t.total_cmp(&b.0).then(id.cmp(&b.1)).is_lt();
                    if let Some(t) = met(id, limit)
                        && best.is_none_or(|b| better(b, t))
                    {
                        (best, limit) = (Some((t, id)), t);
                    }
                }
            } else {
                let [mut near, mut far] = [k + 1, node.at].map(|c| (c, enter(&self.nodes[c as usize])));
                if far.1 < near.1 {
                    (near, far) = (far, near);
                }
                // The nearer one last: it is taken first.
                for child in [far, near] {
                    if child.1 < f32::INFINITY {
                        stack[len] = child;
                        len += 1;
                    }
                }
            }
        }
        best
    }

    /// Adds to `found` the ids of the leaves whose boxes overlap `query`, in no order.
    pub(super) fn within(&self, [lo, hi]: Bounds, found: &mut Vec<u32>) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = [0u32; 40];
        let mut len = 1;
        while len > 0 {
            len -= 1;
            let k = stack[len];
            let node = &self.nodes[k as usize];
            if !(0..3).all(|a| node.lo[a] <= hi[a] && node.hi[a] >= lo[a]) {
                continue;
            }
            if node.count > 0 {
                found.extend_from_slice(self.leaf(node));
            } else {
                (stack[len], stack[len + 1]) = (node.at, k + 1);
                len += 2;
            }
        }
    }

    /// No tree: one leaf of `count` triangles in a box without end, which is the loop over all of them.
    #[cfg(test)]
    fn flat(count: usize) -> Self {
        let node = Node {
            lo: [f32::NEG_INFINITY; 3],
            at: 0,
            hi: [f32::INFINITY; 3],
            count: count as u32,
        };
        Self {
            nodes: Vec::from_iter((count > 0).then_some(node)),
            order: (0..count as u32).collect(),
        }
    }
}

/// Makes the node over `items`, which start at `first` in [`Index::order`], and those below it: halved where their
/// middles spread the most.
fn split(items: &mut [Item], first: usize, nodes: &mut Vec<Node>) {
    let [lo, hi] = around(items.iter().flat_map(|i| i.bounds));
    let me = nodes.len();
    nodes.push(Node {
        lo,
        at: first as u32,
        hi,
        count: items.len() as u32,
    });
    if items.len() <= LEAF {
        return;
    }
    let [least, most] = around(items.iter().map(|i| std::array::from_fn(|k| i.middle(k))));
    let spread = sub(most, least);
    let axis = if spread[0] >= spread[1] && spread[0] >= spread[2] {
        0
    } else if spread[1] >= spread[2] {
        1
    } else {
        2
    };
    let half = items.len() / 2;
    items.select_nth_unstable_by(half, |a, b| a.middle(axis).total_cmp(&b.middle(axis)));
    let (left, right) = items.split_at_mut(half);
    split(left, first, nodes);
    nodes[me].at = nodes.len() as u32;
    nodes[me].count = 0;
    split(right, first + half, nodes);
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use civbb_core::math::{Pose, length, scale};
    use civbb_format::Document;

    use super::super::{Body, Meets, WorldMesh, meets};
    use super::*;

    /// A xorshift generator.
    struct Random(u64);

    impl Random {
        fn new() -> Self {
            Self(0x9E37_79B9_7F4A_7C15)
        }

        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn between(&mut self, a: f32, b: f32) -> f32 {
            a + (b - a) * ((self.next() >> 40) as f32 / (1u64 << 24) as f32)
        }

        fn point(&mut self, r: f32) -> Vec3 {
            std::array::from_fn(|_| self.between(-r, r))
        }

        fn of<T: Copy>(&mut self, list: &[T]) -> T {
            list[self.next() as usize % list.len()]
        }
    }

    /// `n` triangles on `size` metres on a side: ground for a quarter of them or so, then turned boxes standing on it.
    fn ground(n: usize, size: f32, r: &mut Random) -> Vec<[Vec3; 3]> {
        let cells = (((n / 4) as f32).sqrt() as usize).max(1);
        let cell = size / cells as f32;
        let high = |i: usize, j: usize| 0.6 * ((i as f32 * cell * 0.35).sin() + (j as f32 * cell * 0.27).cos()) - 0.6;
        let at = |i: usize, j: usize| [i as f32 * cell - size / 2.0, high(i, j), j as f32 * cell - size / 2.0];
        let mut t = Vec::new();
        for i in 0..cells {
            for j in 0..cells {
                t.push([at(i, j), at(i, j + 1), at(i + 1, j + 1)]);
                t.push([at(i, j), at(i + 1, j + 1), at(i + 1, j)]);
            }
        }
        while t.len() < n {
            let (x, z) = (r.between(-size / 2.0, size / 2.0), r.between(-size / 2.0, size / 2.0));
            let (sin, cos) = r.between(0.0, std::f32::consts::TAU).sin_cos();
            let d = [r.between(0.05, 1.5), r.between(0.1, 2.5), r.between(0.05, 1.5)];
            let y = r.between(-1.0, 1.0);
            let corner = |k: usize| {
                let side = |bit: usize, d: f32| if k & bit == 0 { -d } else { d };
                let v = [side(1, d[0]), if k & 2 == 0 { 0.0 } else { d[1] }, side(4, d[2])];
                [x + cos * v[0] + sin * v[2], y + v[1], z - sin * v[0] + cos * v[2]]
            };
            for [a, b, c, e] in [
                [0, 1, 3, 2],
                [4, 6, 7, 5],
                [0, 2, 6, 4],
                [1, 5, 7, 3],
                [2, 3, 7, 6],
                [0, 4, 5, 1],
            ] {
                t.push([corner(a), corner(b), corner(c)]);
                t.push([corner(a), corner(c), corner(e)]);
            }
        }
        t.truncate(n);
        t
    }

    /// `triangles` in runs of 7, each the mesh and node of its number, every eleventh of no mesh.
    fn in_runs(triangles: &[[Vec3; 3]]) -> WorldMesh {
        let mut world = WorldMesh::default();
        for (k, run) in triangles.chunks(7).enumerate() {
            let mesh = (k % 11 != 10).then_some((k, k as u32));
            world.run(mesh, run.iter().copied());
        }
        world.index = Index::of(&world.triangles);
        world
    }

    /// The same world as the loop over all its triangles sees it.
    fn flat(world: &WorldMesh) -> WorldMesh {
        let mut flat = world.clone();
        flat.index = Index::flat(flat.triangles.len());
        flat
    }

    /// What [`WorldMesh::ray`] and [`WorldMesh::hit`] answer, found by going through every triangle that stands still
    /// and then those that move.
    fn looped(
        world: &WorldMesh,
        from: Vec3,
        along: Vec3,
        max: f32,
        skip: impl Fn(u32) -> bool,
    ) -> (Option<f32>, Option<(f32, u32)>) {
        let still = || {
            world.still.iter().flat_map(|r| {
                let node = r.mesh.map(|m| m.1);
                world.triangles[r.triangles.clone()].iter().map(move |t| (node, *t))
            })
        };
        let moved = |least: Meets| {
            let on = world
                .moving
                .iter()
                .filter(move |m| m.meets == Meets::All || m.meets == least);
            on.flat_map(|m| m.triangles().map(|t| (Some(m.node()), t)))
        };
        let far = |(node, t): (Option<u32>, [Vec3; 3])| Some((meets(from, along, max, t)?, node));
        let ray = still().chain(moved(Meets::All)).filter_map(far).map(|(t, _)| t);
        let hit = still().chain(moved(Meets::Rays)).filter_map(far);
        let hit = hit.filter_map(|(t, node)| Some((t, node.filter(|&n| !skip(n))?)));
        (ray.min_by(f32::total_cmp), hit.min_by(|a, b| a.0.total_cmp(&b.0)))
    }

    /// `ray` and `hit` of `world` answer as the loop does, bit for bit.
    fn same(world: &WorldMesh, from: Vec3, along: Vec3, max: f32) -> Option<f32> {
        let skip = |node: u32| node % 5 == 3;
        let (ray, hit) = looped(world, from, along, max, skip);
        let bits = |hit: Option<(f32, u32)>| hit.map(|(t, node)| (t.to_bits(), node));
        let got = world.ray(from, along, max);
        assert_eq!(got.map(f32::to_bits), ray.map(f32::to_bits), "{from:?} {along:?} {max}");
        let got_hit = world.hit(from, along, max, skip);
        assert_eq!(bits(got_hit), bits(hit), "{from:?} {along:?} {max}");
        got
    }

    /// A ray at a corner, an edge, the inside of `t` or beside it, along an axis or not, by `case`.
    fn aimed(t: [Vec3; 3], case: usize, r: &mut Random) -> (Vec3, Vec3, f32) {
        let [a, b, c] = t;
        let at = match case % 4 {
            0 => r.of(&t),
            1 => {
                let s = r.between(0.0, 1.0);
                add(scale(a, 1.0 - s), scale(b, s))
            }
            2 => {
                let (u, v) = (r.between(0.0, 1.0), r.between(0.0, 1.0));
                add(a, add(scale(sub(b, a), u), scale(sub(c, a), v)))
            }
            _ => add(a, r.point(3.0)),
        };
        let along = match case % 7 {
            0 => [0.0, -1.0, 0.0],
            1 => [1.0, 0.0, 0.0],
            2 => [0.0, 0.0, -1.0],
            _ => r.point(1.0),
        };
        let along = scale(along, 1.0 / length(along));
        let back = r.between(0.0, 6.0);
        // Sometimes no farther than what is aimed at.
        let max = if case.is_multiple_of(5) {
            back
        } else {
            r.between(0.5, 30.0)
        };
        (sub(at, scale(along, back)), along, max)
    }

    #[test]
    fn rays_meet_what_the_loop_meets() {
        let mut r = Random::new();
        let (mut rays, mut hits, mut ties) = (0, 0, 0);
        for w in 0..40 {
            let size = r.between(2.0, 40.0);
            let mut t = ground(600, size, &mut r);
            if w % 3 == 0 {
                let away = r.point(300.0);
                t.iter_mut().flatten().for_each(|p| *p = add(*p, away));
            }
            t.extend_from_slice(WorldMesh::plane().triangles());
            for _ in 0..60 {
                let [a, b, c] = r.of(&t[..600]);
                t.extend([
                    [a, b, c],
                    [b, c, a],
                    [a, a, b],
                    [a, [f32::NAN, 0.0, 1.0], b],
                    [a, [f32::INFINITY, 0.0, 1.0], b],
                ]);
            }
            let world = in_runs(&t);
            for q in 0..500 {
                let (from, along, max) = aimed(r.of(&t[..600]), q, &mut r);
                let got = same(&world, from, along, max);
                rays += 1;
                if let Some(d) = got {
                    hits += 1;
                    let equal = t.iter().filter(|t| meets(from, along, max, **t) == Some(d));
                    ties += usize::from(equal.count() > 1);
                }
            }
        }
        assert!(hits * 2 > rays && ties > 1000, "{hits} of {rays} hit, {ties} tied");
    }

    #[test]
    fn a_ray_just_past_a_large_triangle_still_meets_it() {
        let world = WorldMesh::plane();
        let down = [0.0, -1.0, 0.0];
        assert_eq!(world.ray([500.05, 1.0, -100.0], down, 10.0), Some(1.0));
        assert_eq!(world.ray([500.5, 1.0, -100.0], down, 10.0), None);
    }

    #[test]
    fn a_body_walks_as_it_did() {
        let mut r = Random::new();
        let world = in_runs(&ground(800, 11.0, &mut r));
        let loops = flat(&world);
        for walk in 0..20 {
            let size = [1.0, 0.4, 2.5][walk % 3];
            let mut body = Body {
                pos: [r.between(-4.0, 4.0), 2.0, r.between(-4.0, 4.0)],
                grounded: false,
                scale: size,
                ..Body::default()
            };
            let mut reference = body;
            let mut heading = [0.0; 3];
            for step in 0..120 {
                if step % 40 == 0 {
                    heading = [r.between(-4.0, 4.0), 0.0, r.between(-4.0, 4.0)];
                }
                let (jump, dive) = (step % 37 == 20, step >= 100 && walk % 4 == 0);
                for (body, world) in [(&mut body, &world), (&mut reference, &loops)] {
                    if dive {
                        body.fly(world, [heading[0], -6.0, heading[2]], 1.0 / 60.0);
                    } else {
                        body.step(world, heading, jump, 1.0 / 60.0);
                    }
                }
                let bits = |b: &Body| b.pos.map(f32::to_bits);
                assert_eq!(bits(&body), bits(&reference), "walk {walk}, step {step}");
            }
        }
    }

    /// A world of nothing but what stands still in `world`, and what moves, walked by the loop: it does not ask the
    /// tree or the runs what stands.
    fn standing(world: &WorldMesh) -> WorldMesh {
        let mut standing = WorldMesh::default();
        for run in &world.still {
            standing.run(None, world.triangles[run.triangles.clone()].iter().copied());
        }
        standing.moving.clone_from(&world.moving);
        flat(&standing)
    }

    /// `world` answers rays and moves as the loop over all its triangles does, around the test world.
    fn answers_as_the_loop(world: &WorldMesh, r: &mut Random) {
        for q in 0..600 {
            let corner = r.of(world.triangles());
            let (from, along, max) = aimed(corner, q, r);
            same(world, from, along, max);
            let down = [r.between(-16.0, 16.0), 4.0, r.between(-16.0, 16.0)];
            same(world, down, [0.0, -1.0, 0.0], 10.0);
        }
        let loops = standing(world);
        for _ in 0..200 {
            let pos = [r.between(-7.0, 8.0), r.between(-0.2, 2.0), r.between(-7.0, 10.0)];
            let delta = r.point(0.5);
            let bits = |w: &WorldMesh| w.slide(pos, delta, pos[1], 1.6, 1.0).0.map(f32::to_bits);
            assert_eq!(bits(world), bits(&loops), "{pos:?} by {delta:?}");
            assert_eq!(world.fits(pos, 1.6, 1.0), loops.fits(pos, 1.6, 1.0), "{pos:?}");
        }
    }

    #[test]
    fn what_moves_is_no_longer_met_where_it_stood() {
        let mut r = Random::new();
        let mut document: Document = civbb_corpus::world();
        // The stairs and the steep ramp get nodes of their own, the stairs' one off at rest.
        let mut own = |mesh: usize, active| {
            let node = document.hierarchy.nodes.len() as u32;
            let mut like = document.hierarchy.nodes[0].clone();
            (like.parent, like.active) = (Some(0), active);
            document.hierarchy.nodes.push(like);
            document.meshes[mesh].node = node;
            node
        };
        let (off, ramp) = (own(1, false), own(3, true));
        let all: Vec<u32> = (0..document.hierarchy.nodes.len() as u32).collect();
        let mut world = WorldMesh::from_document(&document, Pose::IDENTITY);
        answers_as_the_loop(&world, &mut r);
        let at = |pos| Pose { pos, ..Pose::IDENTITY }.matrix();
        // Some move, one of them the one that is off at rest and on from now.
        world.follow(&document, &[off, ramp], |n| {
            let meets = if n == off { Meets::All } else { Meets::Rays };
            (at([1.0, 0.0, -2.0]), meets)
        });
        assert!(!world.moving.is_empty() && !world.still.is_empty());
        answers_as_the_loop(&world, &mut r);
        world.follow(&document, &all, |_| (at([0.0, 0.5, 3.0]), Meets::All));
        assert!(world.still.iter().all(|run| run.mesh.is_none()));
        answers_as_the_loop(&world, &mut r);
    }

    /// The most boxes on the way from the root to a leaf.
    fn depth(index: &Index, k: usize) -> usize {
        match index.nodes.get(k) {
            None => 0,
            Some(n) if n.count > 0 => 1,
            Some(n) => 1 + depth(index, k + 1).max(depth(index, n.at as usize)),
        }
    }

    #[test]
    fn nonsense_is_bounded() {
        let mut r = Random::new();
        let flat_one = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let line = |i: i32| {
            let x = 2.0f32.powi(i % 128);
            [[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 0.0, 1.0]]
        };
        let lists = [
            vec![flat_one; 200_000],
            vec![[[f32::NAN; 3]; 3]; 200_000],
            (0..200_000).map(|_| [(); 3].map(|()| r.point(3e38))).collect(),
            (0..200_000).map(line).collect(),
            Vec::new(),
        ];
        for list in lists {
            let index = Index::of(&list);
            assert!(index.nodes.len() <= list.len(), "{} nodes", index.nodes.len());
            assert!(depth(&index, 0) <= 17, "{} deep", depth(&index, 0));
            let mut world = WorldMesh::default();
            world.add(list);
            let (nan, inf) = (f32::NAN, f32::INFINITY);
            for (from, along) in [
                ([nan, 1.0, 0.2], [0.0, -1.0, 0.0]),
                ([0.2, 1.0, 0.2], [0.0, nan, 0.0]),
                ([inf, 1.0, 0.2], [0.0, -1.0, 0.0]),
                ([0.2, 1.0, 0.2], [0.0, -inf, 0.0]),
                ([0.2, 1.0, 0.2], [0.0; 3]),
            ] {
                assert_eq!(world.ray(from, along, 10.0), None, "{from:?} {along:?}");
            }
            assert_eq!(world.ray([0.2, 1.0, 0.2], [0.0, -1.0, 0.0], nan), None);
        }
    }

    #[test]
    #[ignore = "timing: run alone with --release --ignored --nocapture"]
    fn the_worst_frame_is_under_0_3_ms() {
        if cfg!(debug_assertions) {
            panic!("timings need --release");
        }
        let mut r = Random::new();
        for n in [124, 5_000, 50_000, 250_000, 4_000_000] {
            let size = if n < 1000 { 20.0 } else { (n as f32).sqrt() * 0.25 };
            let triangles = ground(n, size, &mut r);
            let mut world = in_runs(&triangles);
            let start = Instant::now();
            world.index = Index::of(&world.triangles);
            let build = start.elapsed().as_secs_f64() * 1e3;
            let bytes = world.index.nodes.len() * size_of::<Node>() + world.index.order.len() * 4;
            let rays: Vec<(Vec3, Vec3)> = (0..6800)
                .map(|_| {
                    let (x, z) = (r.between(-size / 2.0, size / 2.0), r.between(-size / 2.0, size / 2.0));
                    let along = r.point(1.0);
                    ([x, r.between(0.8, 1.8), z], scale(along, 1.0 / length(along)))
                })
                .collect();
            // Of each frame, the best of 7 runs: what the scheduler takes doesn't count.
            let frames = |max: f32| {
                let (mut sum, mut worst) = (0.0, 0.0f64);
                for frame in rays.as_chunks::<68>().0 {
                    let best = (0..7).fold(f64::MAX, |best, _| {
                        let start = Instant::now();
                        for &(from, along) in frame {
                            std::hint::black_box(world.hit(from, along, max, |_| false));
                        }
                        best.min(start.elapsed().as_secs_f64())
                    });
                    (sum, worst) = (sum + best, worst.max(best));
                }
                (sum / rays.len() as f64 * 1e6, worst * 1e3)
            };
            let (short, long) = (frames(3.0), frames(900.0));
            let step = {
                let mut body = Body {
                    pos: [0.3, 2.0, 0.2],
                    grounded: false,
                    ..Body::default()
                };
                let start = Instant::now();
                for k in 0..600 {
                    let (sin, cos) = ((k / 40) as f32 * 1.3).sin_cos();
                    body.step(&world, [2.0 * sin, 0.0, 2.0 * cos], k % 97 == 0, 1.0 / 90.0);
                }
                std::hint::black_box(body.pos);
                start.elapsed().as_secs_f64() / 600.0 * 1e6
            };
            eprintln!(
                "{n}: build {build:.1} ms, {bytes} bytes; hit {:.2} us at 3 m, {:.2} us at 900 m; worst 68: {:.4} ms at \
                 3 m, {:.4} ms at 900 m; step {step:.1} us",
                short.0, long.0, short.1, long.1,
            );
            if n == 250_000 {
                assert!(
                    short.1 < 0.3 && long.1 < 0.3,
                    "68 rays take {} and {} ms",
                    short.1,
                    long.1
                );
            }
        }
    }
}
