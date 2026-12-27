//! Shade curves for the clips on `_Color` and `_ShadowColor` of materials whose shade has the lit colour in it (ADR 0241):
//! the shade is the lit colour times a factor the importer knows, lilToon's `_ShadowColor` being that factor.

use std::collections::BTreeSet;

use civbb_anim::material::get;
use civbb_format::animator::{Clip, Curve, Key, MeshProperty, Target};
use civbb_format::material::{MaterialField, MaterialModel, Toon};
use civbb_format::math::Vec3;
use civbb_format::mesh::MeshIndex;

use super::super::tangents::swapped_in;
use super::super::unity_material::Family;
use super::Scope;
use super::hdr::{product, scale};
use super::material::{aligned, held, material};

/// What [`follow`] leaves for `finish`.
#[derive(Default)]
pub(super) struct Followed {
    /// The meshes whose shade is animated now, also where no curve was needed: the components without one are 0.
    pub meshes: Vec<MeshIndex>,
    pub losses: Vec<String>,
}

/// Rewrites the clips' `ShadeColor` curves where the shade follows the lit colour: a curve drives every material of its
/// renderer, so all of them, also those the clips swap in, must have the lit colour in their shade.
///
/// The curves stay sRGB-encoded where only one of the two colours is animated on the mesh, else they are linear.
pub(super) fn follow(clips: &mut [Clip], s: &Scope) -> Followed {
    let mut out = Followed::default();
    let moved: BTreeSet<MeshIndex> = (clips.iter().flat_map(|c| &c.curves))
        .filter_map(|c| material(&c.target))
        .filter(|m| matches!(m.1, MaterialField::BaseColor | MaterialField::ShadeColor))
        .map(|m| m.0)
        .collect();
    let mut behind: BTreeSet<u32> = BTreeSet::new();
    for mesh in moved {
        mesh_shade(clips, mesh, s, &mut out, &mut behind);
    }
    let name = |m: u32| &s.materials[m as usize].name;
    out.losses.extend(behind.into_iter().map(|m| {
        let name = name(m);
        format!("material `{name}`: the animated _Color colours the lit side, not the shadow")
    }));
    out
}

fn mesh_shade(clips: &mut [Clip], mesh: MeshIndex, s: &Scope, out: &mut Followed, behind: &mut BTreeSet<u32>) {
    let renderer = &s.meshes[mesh as usize];
    let drawn = renderer.submeshes.iter().map(|x| x.material);
    let swapped = swapped_in(clips.iter()).filter(|x| x.0 == mesh).map(|x| x.2);
    let toons: Vec<(u32, &Toon)> = (drawn.chain(swapped))
        .filter_map(|m| match &s.materials.get(m as usize)?.model {
            MaterialModel::Toon(t) => Some((m, t)),
            _ => None,
        })
        .collect();
    let lil = |m: u32| matches!(s.families.get(m as usize), Some(Some(Family::LilToon(_))));
    let shade_of = |m: u32| s.shaded.get(m as usize).copied().flatten();
    let lit = animated(clips, mesh, MaterialField::BaseColor);
    let mut shadow = animated(clips, mesh, MaterialField::ShadeColor);
    // lilToon with its shadows off reads no `_ShadowColor`.
    if shadow != [false; 4] && !toons.is_empty() && toons.iter().all(|&(m, t)| lil(m) && t.shade.is_none()) {
        for clip in clips.iter_mut() {
            clip.curves
                .retain(|c| !matches!(material(&c.target), Some((m, MaterialField::ShadeColor, _)) if m == mesh));
        }
        shadow = [false; 4];
    }
    let (lit_moves, shadow_moves) = (lit != [false; 4], shadow != [false; 4]);
    if !(lit_moves || shadow_moves && toons.iter().any(|&(m, _)| lil(m) && shade_of(m).is_some())) {
        return;
    }
    if toons.iter().any(|&(m, _)| shade_of(m).is_none()) || toons.is_empty() {
        if lit_moves {
            let mixed = |t: &Toon| t.shade_tex.is_some_and(|own| s.mixed.contains(&own.texture));
            let lost = toons.iter().filter(|&&(m, t)| shade_of(m).is_some() || mixed(t));
            behind.extend(lost.map(|x| x.0));
        }
        return;
    }
    // What each material puts beside the animated colour: the factor, or for `_ShadowColor` alone the lit colour.
    let beside = |(m, t): &(u32, &Toon)| -> Vec3 {
        match shade_of(*m) {
            Some(factor) if lit_moves => factor,
            _ => [t.base_color[0], t.base_color[1], t.base_color[2]],
        }
    };
    let first = beside(&toons[0]);
    let factor = shade_of(toons[0].0).unwrap_or([1.0; 3]);
    let base = get(&s.materials[toons[0].0 as usize], MaterialField::BaseColor).unwrap_or([1.0; 4]);
    let mut written = false;
    for clip in &mut *clips {
        let mut curves = Vec::new();
        for c in 0..3u8 {
            let i = usize::from(c);
            let cv = find(clip, mesh, MaterialField::BaseColor, c);
            let sv = find(clip, mesh, MaterialField::ShadeColor, c);
            // The linear value of a colour where the clip has no curve for it: Unity writes 0 for a component no clip
            // animates of a colour that some clip does (ADR 0067).
            let lit_rest = if lit_moves && !lit[i] { 0.0 } else { base[i] };
            let shadow_rest = if shadow_moves && !shadow[i] { 0.0 } else { factor[i] };
            let keys = match (cv, sv) {
                (None, None) => continue,
                (Some(cv), _) if !shadow_moves => {
                    let mut keys = cv.to_vec();
                    scale(&mut keys, first[i]);
                    keys
                }
                (_, Some(sv)) if !lit_moves => {
                    let mut keys = sv.to_vec();
                    scale(&mut keys, first[i]);
                    keys
                }
                (Some(cv), Some(sv)) => {
                    let linear = product(sv, &held(sv, 1.0), 1.0);
                    match aligned(cv, &linear) {
                        Some((cv, linear)) => product(&cv, &linear, 1.0),
                        None => cv.to_vec(), // Out of order, which validation refuses.
                    }
                }
                (Some(cv), None) => product(cv, &held(cv, shadow_rest), 1.0),
                (None, Some(sv)) => product(sv, &held(sv, lit_rest), 1.0),
            };
            let property = MeshProperty::Material {
                field: MaterialField::ShadeColor,
                component: c,
                srgb: !(lit_moves && shadow_moves),
            };
            let target = Target::Mesh { mesh, property };
            curves.push(Curve { target, keys });
        }
        written |= !curves.is_empty();
        clip.curves
            .retain(|c| !matches!(material(&c.target), Some((m, MaterialField::ShadeColor, _)) if m == mesh));
        clip.curves.extend(curves);
    }
    out.meshes.push(mesh);
    if written && toons.iter().any(|t| beside(t) != first) {
        let name = &renderer.name;
        let (which, animated) = if lit_moves {
            ("shadow colours", "_Color")
        } else {
            ("colours", "_ShadowColor")
        };
        out.losses.push(format!(
            "renderer `{name}`: its materials' {which} differ; while {animated} is animated, all have the first one's"
        ));
    }
}

/// The components of `field` on `mesh` that some clip animates.
fn animated(clips: &[Clip], mesh: MeshIndex, field: MaterialField) -> [bool; 4] {
    let mut a = [false; 4];
    for (m, f, c) in (clips.iter().flat_map(|c| &c.curves)).filter_map(|c| material(&c.target)) {
        if m == mesh && f == field {
            a[usize::from(c)] = true;
        }
    }
    a
}

/// The keys of the clip's curve for a component of `field` on `mesh`.
fn find(clip: &Clip, mesh: MeshIndex, field: MaterialField, component: u8) -> Option<&[Key]> {
    let is = |c: &&Curve| material(&c.target) == Some((mesh, field, component));
    clip.curves.iter().find(is).map(|c| c.keys.as_slice())
}
