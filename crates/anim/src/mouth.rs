//! Lip sync on an avatar's [`Face`](civbb_format::face::Face) (design doc §7, ADR 0172): fades the blendshapes from one
//! viseme to the next and writes them over an animated pose.

use civbb_format::Document;
use civbb_format::face::Viseme;
use civbb_format::mesh::MeshIndex;

use crate::eyes::free;

/// Visemes, silence included.
const VISEMES: usize = Viseme::ALL.len();
/// How fast the mouth reaches a shape: the rest of the way shrinks by e this many times a second.
const SPEED: f32 = 30.0;
/// How far the quietest speech opens the mouth; the rest comes with loudness.
const LEAST: f32 = 0.5;

/// What an avatar's visemes move, compiled once.
#[derive(Clone, Debug)]
pub struct Mouth {
    /// Each blendshape once, with its weight in every viseme.
    shapes: Vec<(MeshIndex, u32, [f32; VISEMES])>,
}

impl Mouth {
    /// A validated avatar's; `None` if its face has no visemes. Silence moves nothing, whatever it binds: that is the
    /// avatar at rest.
    pub fn new(avatar: &Document) -> Option<Self> {
        let face = avatar.avatar()?.face.as_ref()?;
        let mut shapes: Vec<(MeshIndex, u32, [f32; VISEMES])> = Vec::new();
        for v in face.visemes.iter().filter(|v| v.viseme != Viseme::Sil) {
            for b in &v.binds {
                let known = shapes.iter().position(|(m, s, _)| (*m, *s) == (b.mesh, b.shape));
                let k = known.unwrap_or_else(|| {
                    shapes.push((b.mesh, b.shape, [0.0; VISEMES]));
                    shapes.len() - 1
                });
                shapes[k].2[v.viseme as usize] = b.weight;
            }
        }
        (!shapes.is_empty()).then_some(Self { shapes })
    }
}

/// One avatar's running mouth, shut until [`State::say`] is called.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The viseme said and how far it opens the mouth.
    said: Option<(Viseme, f32)>,
    /// How far each viseme is taken on; together at most 1.
    reached: [f32; VISEMES],
}

impl State {
    /// Says `viseme` from now on, `level` (0 to 1) loud.
    pub fn say(&mut self, viseme: Viseme, level: f32) {
        self.said = (viseme != Viseme::Sil).then_some((viseme, (LEAST + level).min(1.0)));
    }

    /// Lets `dt` seconds pass.
    pub fn advance(&mut self, dt: f32) {
        let step = 1.0 - (-SPEED * dt).exp();
        for (viseme, r) in Viseme::ALL.into_iter().zip(&mut self.reached) {
            let goal = self
                .said
                .map_or(0.0, |(said, far)| if said == viseme { far } else { 0.0 });
            *r += (goal - *r) * step;
            // Shut in the end, instead of ever smaller weights.
            if goal == 0.0 && *r < 1e-3 {
                *r = 0.0;
            }
        }
    }

    /// Moves the visemes' shapes in `weights`, the animated weights by mesh and shape; one the animation took away from
    /// its value in `rest` stays with it.
    pub fn shapes(&self, mouth: &Mouth, rest: &[Vec<f32>], weights: &mut [Vec<f32>]) {
        if self.reached == [0.0; VISEMES] {
            return;
        }
        for (mesh, shape, visemes) in &mouth.shapes {
            let (m, s) = (*mesh as usize, *shape as usize);
            let w = &mut weights[m][s];
            // A viseme that does not bind the shape leaves it at rest.
            let bound = visemes.iter().zip(&self.reached).filter(|(v, _)| **v != 0.0);
            let way: f32 = bound.map(|(v, r)| (v - *w) * r).sum();
            *w += way * free(*w, rest[m][s]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shape two visemes share stays where it is while the mouth goes from one to the other; one of a single viseme goes
    /// and comes; an animated one is left alone.
    #[test]
    fn a_mouth_fades_from_viseme_to_viseme() {
        let weights = |on: &[(Viseme, f32)]| {
            let mut all = [0.0; VISEMES];
            on.iter().for_each(|(v, w)| all[*v as usize] = *w);
            all
        };
        let mouth = Mouth {
            shapes: vec![
                (0, 0, weights(&[(Viseme::Aa, 1.0), (Viseme::E, 1.0)])),
                (0, 1, weights(&[(Viseme::Aa, 0.5)])),
                (0, 2, weights(&[(Viseme::Aa, 1.0)])),
            ],
        };
        let rest = vec![vec![0.0, 0.0, 0.0]];
        let mut state = State::default();
        let mut run = |viseme, seconds: f32| {
            state.say(viseme, 1.0);
            let mut seen = Vec::new();
            for _ in 0..(seconds * 100.0) as u32 {
                state.advance(0.01);
                let mut now = vec![vec![0.0, 0.0, 0.3]];
                state.shapes(&mouth, &rest, &mut now);
                assert_eq!(now[0][2], 0.3, "the animation has it");
                seen.push([now[0][0], now[0][1]]);
            }
            seen
        };
        let open = run(Viseme::Aa, 0.3);
        assert!(open.is_sorted_by_key(|w| w[0]) && open[0][0] < 0.5);
        assert!(open[29][0] > 0.99 && (open[29][1] - 0.5).abs() < 0.01, "{:?}", open[29]);
        let across = run(Viseme::E, 0.3);
        assert!(across.iter().all(|w| w[0] > 0.98), "{across:?}");
        assert!(across[29][1] < 0.01);
        assert_eq!(run(Viseme::Sil, 0.5)[49], [0.0; 2]);
        // Quiet speech opens it less.
        state.say(Viseme::Aa, 0.1);
        (0..50).for_each(|_| state.advance(0.01));
        assert!((state.reached[Viseme::Aa as usize] - 0.6).abs() < 0.01);
    }
}
