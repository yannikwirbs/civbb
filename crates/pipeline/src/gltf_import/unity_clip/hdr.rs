//! `[HDR]` colours of Unity materials under clips: the values they have once a curve binds them (ADR 0173), and emission
//! curves under the factors the importer stores with the colour: lilToon's alpha and blend, Poiyomi's and Toon Standard's
//! strength (ADR 0203).

use civbb_anim::material::{get, to_linear, to_srgb};
use civbb_format::animator::{Clip, Curve, Key, MeshProperty, Target};
use civbb_format::material::{Material, MaterialField};
use civbb_format::math::Vec3;
use civbb_format::mesh::MeshIndex;

use super::super::unity_material::{Family, XToonMaterial, family};
use super::Scope;
use super::material::{aligned, cut, held, material, rests};

/// What the importer multiplies into a material's emission: `color * weight * tint`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::gltf_import) struct Emitted {
    /// The colour as saved, which the shader gets as linear until a curve binds it.
    pub color: Vec3,
    /// The factor a curve can animate: lilToon's `_EmissionColor.a`, `_EmissionStrength`.
    pub weight: f32,
    /// Whether the weight is the colour's alpha, which Unity writes with the colour: 0 unless a curve animates it.
    pub alpha: bool,
    /// What no clip changes: lilToon's `_EmissionBlend`. Its gradient is on the material and multiplies curves in the shader.
    pub tint: Vec3,
}

impl Emitted {
    /// The emission colour as the model stores it.
    pub fn shown(&self) -> Vec3 {
        std::array::from_fn(|c| self.color[c] * self.weight * self.tint[c])
    }
}

/// The `[HDR]` colours of `m`, mapped from `x`, once a curve binds them: Unity then converts the saved colour from gamma
/// as it does plain ones (ADR 0067), under the same factors (strength, alpha, blend).
pub(in crate::gltf_import) fn bound_hdr(x: &XToonMaterial, m: &Material) -> Vec<(MaterialField, Vec3)> {
    let emission = ("_EmissionColor", MaterialField::Emission);
    let names = match family(x) {
        Family::LilToon(_) | Family::Poiyomi => vec![emission],
        Family::MToon => vec![emission, ("_RimColor", MaterialField::RimColor)],
        Family::Uts2 { .. } => vec![("_Emissive_Color", MaterialField::Emission)],
        _ => Vec::new(),
    };
    let bound = |(name, field): (&str, MaterialField)| {
        let saved = x.colors.get(name)?; // Unsaved, the defaults are black or white: the same either way.
        let shown = get(m, field)?;
        let factor = |s: f32| if s == 0.0 { 1.0 } else { to_linear(s) / s };
        Some((field, std::array::from_fn(|c| shown[c] * factor(saved[c]))))
    };
    names.into_iter().filter_map(bound).collect()
}

/// Whether `name` on a material of `family` is the factor [`Emitted::weight`] holds. Until [`emission`] its curves are
/// component 3 of [`MaterialField::Emission`], which has three.
pub(super) fn is_weight(family: Option<Family>, name: &str) -> bool {
    match family {
        Some(Family::LilToon(v)) => name == "_EmissionColor.a" && !v.is_some_and(|v| v.lite),
        Some(Family::Poiyomi | Family::MobileToonStandard) => name == "_EmissionStrength",
        _ => false,
    }
}

/// Rewrites the clips' emission curves on `mesh`, of which `animated` are the components some clip animates, to the stored
/// colour: times the factors of the renderer's first material that has any. Returns the components whose default is the
/// materials' bound colour, the others being 0 (`None` where nothing binds the colour), and what is lost, if anything.
///
/// The curves stay sRGB-encoded, as Unity blends them, where the weight never changes; else they are linear.
pub(super) fn emission(
    clips: &mut [Clip],
    mesh: MeshIndex,
    animated: [bool; 4],
    s: &Scope,
) -> (Option<[bool; 4]>, Option<String>) {
    let renderer = &s.meshes[mesh as usize];
    let emits = |m: u32| {
        if s.families.get(m as usize) == Some(&Some(Family::Standard { glows: false })) {
            return None; // It stays dark (`Importer::keep_dark`).
        }
        let color = get(&s.materials[m as usize], MaterialField::Emission)?;
        let plain = Emitted {
            color: [color[0], color[1], color[2]],
            weight: 1.0,
            alpha: false,
            tint: [1.0; 3],
        };
        Some(s.emitted.get(m as usize).copied().flatten().ok_or(plain))
    };
    let all: Vec<Result<Emitted, Emitted>> = renderer.submeshes.iter().filter_map(|s| emits(s.material)).collect();
    let first = all.iter().find_map(|e| e.ok()).or(all.first().and_then(|e| e.err()));
    let Some(first) = first else {
        remove(clips, mesh, |c| c == 3);
        return (None, None);
    };
    let all = all.iter().map(|e| e.unwrap_or_else(|plain| plain));
    let bound = first.alpha || animated[..3].contains(&true);
    if !bound {
        let lit = |e: &Emitted| -> Vec3 { std::array::from_fn(|c| e.color[c] * e.tint[c]) };
        if all.clone().any(|e| lit(&e) != lit(&first)) {
            remove(clips, mesh, |c| c == 3);
            let name = &renderer.name;
            return (
                None,
                Some(format!(
                    "renderer `{name}`: animated _EmissionStrength dropped: its materials' emission colours differ"
                )),
            );
        }
    }
    let dark = first.alpha && !animated[3];
    // The weight where a clip has no curve for it.
    let rest = if dark { 0.0 } else { first.weight };
    let weight = |e: &Emitted| if animated[3] || e.alpha { rest } else { e.weight };
    let lost = (bound && all.clone().any(|e| e.tint != first.tint || weight(&e) != rest)).then(|| {
        let name = &renderer.name;
        format!("renderer `{name}`: its materials' emission strengths differ; while animated, all have the first one's")
    });
    let steady = (clips.iter().filter_map(|c| find(c, mesh, 3))).all(|keys| {
        let flat = |t: f32| t == 0.0 || !t.is_finite();
        let one = keys.len() == 1;
        keys.iter()
            .all(|k| k.value == rest && (one || flat(k.in_tangent) && flat(k.out_tangent)))
    });
    for clip in &mut *clips {
        let w = find(clip, mesh, 3).map(<[Key]>::to_vec);
        if bound && steady {
            for curve in &mut clip.curves {
                if let Some((m, MaterialField::Emission, c @ 0..3)) = material(&curve.target)
                    && m == mesh
                {
                    scale(&mut curve.keys, rest * first.tint[c as usize]);
                }
            }
        } else {
            let mut curves = Vec::new();
            for c in 0..3u8 {
                let i = c as usize;
                let keys = match (find(clip, mesh, c), &w) {
                    _ if bound && !animated[i] => continue, // Unity writes 0, which is baked.
                    (None, None) => continue,
                    (Some(v), Some(w)) => match aligned(v, w) {
                        Some((v, w)) => product(&v, &w, first.tint[i]),
                        None => v.to_vec(), // Out of order, which validation refuses.
                    },
                    (Some(v), None) => product(v, &held(v, rest), first.tint[i]),
                    (None, Some(w)) if bound => product(&held(w, first.color[i]), w, first.tint[i]),
                    (None, Some(w)) => w.iter().map(|k| times(k, first.color[i] * first.tint[i])).collect(),
                };
                let property = MeshProperty::Material {
                    field: MaterialField::Emission,
                    component: c,
                    srgb: false,
                };
                let target = Target::Mesh { mesh, property };
                curves.push(Curve { target, keys });
            }
            remove(std::slice::from_mut(clip), mesh, |_| true);
            clip.curves.extend(curves);
        }
    }
    remove(clips, mesh, |c| c == 3);
    let defaults = if dark { [false; 4] } else { animated };
    (bound.then_some(defaults), lost)
}

/// The keys of the clip's curve for a component of the emission on `mesh`.
fn find(clip: &Clip, mesh: MeshIndex, component: u8) -> Option<&[Key]> {
    let is = |c: &&Curve| material(&c.target) == Some((mesh, MaterialField::Emission, component));
    clip.curves.iter().find(is).map(|c| c.keys.as_slice())
}

/// Removes the emission curves on `mesh` whose component is `which`.
fn remove(clips: &mut [Clip], mesh: MeshIndex, which: impl Fn(u8) -> bool) {
    for clip in clips {
        clip.curves
            .retain(|c| !matches!(material(&c.target), Some((m, MaterialField::Emission, c)) if m == mesh && which(c)));
    }
}

/// Brightens an sRGB-encoded curve by the linear factor `by`: exact at the keys, and between them all but so, as the
/// encoding of a multiple is nearly a multiple.
pub(super) fn scale(keys: &mut [Key], by: f32) {
    if by == 1.0 {
        return;
    }
    let f = |v: f32| to_srgb(by * to_linear(v));
    // How much steeper the curve gets on its way from `a` to `b`.
    let steeper = |a: f32, b: f32| match (a == b, a == 0.0) {
        (false, _) => (f(b) - f(a)) / (b - a),
        (true, false) => f(a) / a,
        (true, true) => f(1.0),
    };
    let tangent = |t: f32, a: f32, b: f32| if t.is_finite() { t * steeper(a, b) } else { t };
    let values: Vec<f32> = keys.iter().map(|k| k.value).collect();
    for (i, k) in keys.iter_mut().enumerate() {
        let v = values[i];
        k.in_tangent = tangent(k.in_tangent, values[i.saturating_sub(1)], v);
        k.out_tangent = tangent(k.out_tangent, v, *values.get(i + 1).unwrap_or(&v));
        k.value = f(v);
    }
}

/// The linear curve of an sRGB-encoded one times `w`, keyed at the same times, and `by`: exact where the colour rests. Where
/// it moves, three keys more between two follow the encoding.
pub(super) fn product(v: &[Key], w: &[Key], by: f32) -> Vec<Key> {
    let mut at: Vec<f32> = Vec::with_capacity(v.len());
    for k in v.windows(2) {
        let quarter = (k[1].time - k[0].time) / 4.0;
        let more = if rests(&k[0], &k[1]) { 1 } else { 4 };
        at.extend((0..more).map(|i| k[0].time + quarter * i as f32));
    }
    at.extend(v.last().map(|k| k.time));
    at.dedup();
    let (v, w) = (cut(v, &at), cut(w, &at));
    let key = |(v, w): (&Key, &Key)| {
        // A step in either is one in both.
        let slope = |dv: f32, dw: f32| match dv.is_finite() && dw.is_finite() {
            true => by * (linear_slope(v.value) * dv * w.value + to_linear(v.value) * dw),
            false => f32::INFINITY,
        };
        Key {
            time: v.time,
            value: by * to_linear(v.value) * w.value,
            in_tangent: slope(v.in_tangent, w.in_tangent),
            out_tangent: slope(v.out_tangent, w.out_tangent),
        }
    };
    v.iter().zip(&w).map(key).collect()
}

fn times(k: &Key, by: f32) -> Key {
    let tangent = |t: f32| if t.is_finite() { t * by } else { t };
    Key {
        time: k.time,
        value: k.value * by,
        in_tangent: tangent(k.in_tangent),
        out_tangent: tangent(k.out_tangent),
    }
}

/// The derivative of [`to_linear`].
fn linear_slope(c: f32) -> f32 {
    if c <= 0.04045 {
        1.0 / 12.92
    } else if c < 1.0 {
        2.4 / 1.055 * ((c + 0.055) / 1.055).powf(1.4)
    } else {
        2.2 * c.powf(1.2)
    }
}
