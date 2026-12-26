//! Unity material curves lowered to native material fields (ADR 0099): property names by the renderer's shader
//! family, V-up texture offsets to the stored V-down ones, and the components Unity writes as 0 because no curve
//! animates them (ADR 0067) baked into the renderer's materials, as are the converted defaults of animated `[HDR]`
//! colours (ADR 0173); MToon 0.x's shade shift and toony to the model's.

use std::collections::{BTreeSet, HashMap};

use civbb_anim::curve::eval;
use civbb_anim::material::{get, set};
use civbb_format::animator::{Clip, Curve, Key, MeshProperty, Target};
use civbb_format::material::{Material, MaterialField, MaterialModel};
use civbb_format::math::Vec3;
use civbb_format::mesh::{Mesh, MeshIndex};

use super::super::Importer;
use super::super::material::{mtoon0_saved, mtoon0_shade};
use super::super::unity_material::{Family, curve_field};
use super::Scope;
use super::hdr::{emission, is_weight};

/// The target of a Unity material curve (`_Color.r`, `_Metallic`) on `mesh`: the field the first of its submesh
/// materials whose family reads the name maps it to. Colours are sRGB-encoded, as Unity animates them.
pub(super) fn target(
    name: &str,
    mesh: MeshIndex,
    meshes: &[Mesh],
    families: &[Option<Family>],
) -> Result<Target, &'static str> {
    let (base, component) = match name.rsplit_once('.') {
        Some((base, suffix)) => {
            let c = match suffix {
                "r" | "x" => 0,
                "g" | "y" => 1,
                "b" | "z" => 2,
                "a" | "w" => 3,
                _ => return Err("unknown material property"),
            };
            (base, Some(c))
        }
        None => (name, None),
    };
    let family = |m: u32| families.get(m as usize).copied().flatten();
    if (meshes[mesh as usize].submeshes.iter()).any(|s| is_weight(family(s.material), name)) {
        let property = MeshProperty::Material {
            field: MaterialField::Emission,
            component: 3,
            srgb: false,
        };
        return Ok(Target::Mesh { mesh, property });
    }
    let field = (meshes[mesh as usize].submeshes.iter())
        .find_map(|s| curve_field(family(s.material), base))
        .ok_or("unknown material property")?;
    let component = match (field.components(), component) {
        (1, None) => 0,
        (n, Some(c)) if n > 1 && c < n => c,
        _ => return Err("no such material field component"),
    };
    Ok(Target::Mesh {
        mesh,
        property: MeshProperty::Material {
            field,
            component,
            srgb: field.is_color(),
        },
    })
}

/// A value the importer writes into the materials of a mesh for a component of an animated field.
pub(in crate::gltf_import) struct Bake {
    mesh: MeshIndex,
    field: MaterialField,
    component: u8,
    /// The constant Unity holds a component at that no curve animates; `None` for an animated component of a field that
    /// may be `[HDR]`, whose default is the material's bound colour.
    value: Option<f32>,
}

/// Rewrites the clips' texture offset curves from Unity's V-up offset to the stored one and their shade shift and toony
/// curves from MToon 0.x's to the model's, and lists the components of animated fields that no clip animates, at the value
/// Unity holds them at, and the animated ones of emission and rim. Until then component 3 of
/// [`MaterialField::BaseColorTransform`] curves holds Unity's V offset. Emission curves get the importer's factors
/// ([`emission`]); what that loses is returned too.
pub(super) fn finish(clips: &mut [Clip], s: &Scope) -> (Vec<Bake>, Vec<String>) {
    let (meshes, materials) = (s.meshes, s.materials);
    // Components animated in any clip, per mesh and field, in first-seen order.
    let mut animated: Vec<(MeshIndex, MaterialField, [bool; 4])> = Vec::new();
    for c in clips.iter().flat_map(|c| &c.curves) {
        if let Some((mesh, field, component)) = material(&c.target) {
            match animated.iter_mut().find(|a| a.0 == mesh && a.1 == field) {
                Some(a) => a.2[component as usize] = true,
                None => {
                    let mut a = [false; 4];
                    a[component as usize] = true;
                    animated.push((mesh, field, a));
                }
            }
        }
    }
    let shaded = animated.iter().filter(|a| SHADE.contains(&a.1)).map(|a| a.0);
    for mesh in shaded.collect::<BTreeSet<_>>() {
        let first = &meshes[mesh as usize].submeshes[0];
        let [shift, toony] = SHADE.map(|f| get(&materials[first.material as usize], f));
        let default = match (shift, toony) {
            (Some(s), Some(t)) => mtoon0_saved([s[0], t[0]]),
            _ => [0.0; 2],
        };
        for clip in clips.iter_mut() {
            shade(clip, mesh, default);
        }
    }
    let (mut bakes, mut losses) = (Vec::new(), Vec::new());
    for &(mesh, field, mut a) in &animated {
        if field == MaterialField::Emission {
            let (defaults, lost) = emission(clips, mesh, a, s);
            losses.extend(lost);
            let Some(defaults) = defaults else { continue };
            a = defaults;
        }
        if field == MaterialField::BaseColorTransform {
            for clip in clips.iter_mut() {
                offset(clip, mesh, a, renderer_default(meshes, materials, mesh, field));
            }
            // The stored offset follows Unity's V scale and V offset.
            a[3] |= a[1];
        }
        for component in 0..field.components() {
            let value = match a[component as usize] {
                true if matches!(field, MaterialField::Emission | MaterialField::RimColor) => None,
                true => continue,
                // A stored offset with Unity's V scale and V offset both 0 is 1.
                false if field == MaterialField::BaseColorTransform && component == 3 => Some(1.0),
                false => Some(0.0),
            };
            bakes.push(Bake {
                mesh,
                field,
                component,
                value,
            });
        }
    }
    (bakes, losses)
}

/// Writes `bakes` into the materials of their meshes' submeshes that have the field; a material another mesh also
/// uses is copied first. `bound_hdr` is per material, empty or missing where binding changes nothing.
pub(in crate::gltf_import) fn bake(
    bakes: &[Bake],
    bound_hdr: &[Vec<(MaterialField, Vec3)>],
    meshes: &mut [Mesh],
    materials: &mut Vec<Material>,
) {
    let mut done: Vec<MeshIndex> = Vec::new();
    for b in bakes {
        if done.contains(&b.mesh) {
            continue;
        }
        done.push(b.mesh);
        let mine: Vec<&Bake> = bakes.iter().filter(|x| x.mesh == b.mesh).collect();
        let mut copies: HashMap<u32, u32> = HashMap::new();
        for s in 0..meshes[b.mesh as usize].submeshes.len() {
            let old = meshes[b.mesh as usize].submeshes[s].material;
            let new = match copies.get(&old) {
                Some(&n) => n,
                None => {
                    let mut m = materials[old as usize].clone();
                    let bound = |x: &Bake| {
                        let colour = bound_hdr.get(old as usize)?.iter().find(|b| b.0 == x.field)?.1;
                        Some(colour[x.component as usize])
                    };
                    for x in &mine {
                        if let Some(value) = x.value.or_else(|| bound(x)) {
                            put(&mut m, x, value);
                        }
                    }
                    let shared = (meshes.iter().enumerate())
                        .any(|(i, o)| i != b.mesh as usize && o.submeshes.iter().any(|x| x.material == old));
                    let n = if m == materials[old as usize] {
                        old
                    } else if shared {
                        materials.push(m);
                        (materials.len() - 1) as u32
                    } else {
                        materials[old as usize] = m;
                        old
                    };
                    copies.insert(old, n);
                    n
                }
            };
            meshes[b.mesh as usize].submeshes[s].material = new;
        }
    }
}

/// Writes a baked value. Unity's V offset is kept when its V scale becomes 0: the stored offset grows by the scale.
fn put(m: &mut Material, b: &Bake, value: f32) {
    if b.field == MaterialField::BaseColorTransform
        && b.component == 1
        && let Some(st) = get(m, b.field)
    {
        set(m, b.field, 3, st[3] + st[1]);
    }
    set(m, b.field, b.component, value);
}

pub(super) fn material(t: &Target) -> Option<(MeshIndex, MaterialField, u8)> {
    match *t {
        Target::Mesh {
            mesh,
            property: MeshProperty::Material { field, component, .. },
        } => Some((mesh, field, component)),
        _ => None,
    }
}

/// The renderer's default for a field as stored: its first material's value, 0 when that material lacks it.
fn renderer_default(meshes: &[Mesh], materials: &[Material], mesh: MeshIndex, field: MaterialField) -> [f32; 4] {
    let first = meshes[mesh as usize].submeshes.first();
    first
        .and_then(|s| get(&materials[s.material as usize], field))
        .unwrap_or([0.0; 4])
}

/// The clip's stored V offset curve, `1 - v_scale - v_offset_up`, from Unity's V scale and V offset curves on
/// `mesh`; components the clip lacks hold their default where another clip animates them, else 0 (`animated`).
fn offset(clip: &mut Clip, mesh: MeshIndex, animated: [bool; 4], default: [f32; 4]) {
    let find = |clip: &Clip, c: u8| {
        (clip.curves.iter()).position(|x| material(&x.target) == Some((mesh, MaterialField::BaseColorTransform, c)))
    };
    let (y, w) = (find(clip, 1), find(clip, 3));
    if y.is_none() && w.is_none() {
        return;
    }
    let y_default = if animated[1] { default[1] } else { 0.0 };
    let w_default = if animated[3] {
        1.0 - default[1] - default[3]
    } else {
        0.0
    };
    let keys = |i: Option<usize>| i.map(|i| clip.curves[i].keys.as_slice());
    let combined = match (keys(y), keys(w)) {
        (Some(y), Some(w)) => match aligned(y, w) {
            Some((y, w)) => y.iter().zip(&w).map(|(a, b)| sum(a, b)).collect(),
            None => return,
        },
        (Some(y), None) => y.iter().map(|k| shift(k, w_default)).collect(),
        (None, Some(w)) => w.iter().map(|k| shift(k, y_default)).collect(),
        (None, None) => unreachable!("returned above"),
    };
    let negated = |keys: Vec<Key>| -> Vec<Key> {
        (keys.into_iter())
            .map(|k| Key {
                time: k.time,
                value: 1.0 - k.value,
                in_tangent: -k.in_tangent,
                out_tangent: -k.out_tangent,
            })
            .collect()
    };
    let keys = negated(combined);
    match w {
        Some(i) => clip.curves[i].keys = keys,
        None => clip.curves.push(Curve {
            target: Target::Mesh {
                mesh,
                property: MeshProperty::Material {
                    field: MaterialField::BaseColorTransform,
                    component: 3,
                    srgb: false,
                },
            },
            keys,
        }),
    }
}

/// MToon's shade fields, which 0.x defines together.
const SHADE: [MaterialField; 2] = [MaterialField::ShadeShift, MaterialField::ShadeToony];

/// Rewrites the clip's shade shift and toony curves on `mesh` from MToon 0.x's values to the model's, which each depend on
/// both; one the clip lacks holds its default (0.x's values). Exact at the keys of either, and between them unless both
/// change.
fn shade(clip: &mut Clip, mesh: MeshIndex, default: [f32; 2]) {
    let find = |f| (clip.curves.iter()).position(|x| material(&x.target) == Some((mesh, f, 0)));
    let at = SHADE.map(find);
    let keys = at.map(|i| i.map(|i| clip.curves[i].keys.clone()));
    let (shift, toony) = match keys {
        [None, None] => return,
        [Some(s), None] => (s.clone(), held(&s, default[1])),
        [None, Some(t)] => (held(&t, default[0]), t),
        [Some(s), Some(t)] => match aligned(&s, &t) {
            Some(both) => both,
            None => return,
        },
    };
    for (field, (f, at)) in SHADE.into_iter().zip(at).enumerate() {
        let key = |(s, t): (&Key, &Key)| {
            // The derivative of `mtoon0_shade`; a step in either is one in both.
            let slope = |ds: f32, dt: f32| {
                if !(ds.is_finite() && dt.is_finite()) {
                    return f32::INFINITY;
                }
                let by_toony = dt * (1.0 - s.value);
                let by_shift = [-ds * (1.0 + t.value), ds * (1.0 - t.value)];
                0.5 * (by_toony + by_shift[field])
            };
            Key {
                time: s.time,
                value: mtoon0_shade(s.value, t.value)[field],
                in_tangent: slope(s.in_tangent, t.in_tangent),
                out_tangent: slope(s.out_tangent, t.out_tangent),
            }
        };
        let keys = shift.iter().zip(&toony).map(key).collect();
        match at {
            Some(i) => clip.curves[i].keys = keys,
            None => clip.curves.push(Curve {
                target: Target::Mesh {
                    mesh,
                    property: MeshProperty::Material {
                        field: f,
                        component: 0,
                        srgb: false,
                    },
                },
                keys,
            }),
        }
    }
}

/// A curve that holds `value`, keyed where `other` is.
pub(super) fn held(other: &[Key], value: f32) -> Vec<Key> {
    let hold = |k: &Key| Key {
        time: k.time,
        value,
        in_tangent: 0.0,
        out_tangent: 0.0,
    };
    other.iter().map(hold).collect()
}

/// Both curves with a key wherever either has one and their values unchanged; `None` for keys out of order, which
/// validation refuses.
pub(super) fn aligned(a: &[Key], b: &[Key]) -> Option<(Vec<Key>, Vec<Key>)> {
    let ascending = |keys: &[Key]| keys.windows(2).all(|w| w[0].time < w[1].time);
    if !(ascending(a) && ascending(b)) {
        return None;
    }
    let still = |keys: &[Key]| keys.windows(2).all(|w| rests(&w[0], &w[1]));
    let (a, b) = if still(a) && still(b) {
        (a.to_vec(), b.to_vec())
    } else {
        (late_steps(a), late_steps(b))
    };
    let mut times: Vec<f32> = a.iter().chain(&b).map(|k| k.time).collect();
    times.sort_by(f32::total_cmp);
    times.dedup();
    Some((cut(&a, &times), cut(&b, &times)))
}

/// Whether the curve keeps one value from the first key until the second.
pub(super) fn rests(a: &Key, b: &Key) -> bool {
    steps(a, b) || a.value == b.value && a.out_tangent == 0.0 && b.in_tangent == 0.0
}

/// Whether the curve holds the first key's value until the second (as [`eval`] does).
fn steps(a: &Key, b: &Key) -> bool {
    let dt = b.time - a.time;
    !((a.out_tangent * dt).is_finite() && (b.in_tangent * dt).is_finite())
}

/// The same curve, each step held by a flat stretch and taken in the last instant before the next key: the other curve
/// can then move in the meantime.
fn late_steps(keys: &[Key]) -> Vec<Key> {
    let mut out: Vec<Key> = Vec::with_capacity(keys.len());
    for (i, k) in keys.iter().enumerate() {
        let time = k.time.next_down();
        if i > 0 && steps(&keys[i - 1], k) && time > keys[i - 1].time {
            let last = out.last_mut().expect("the key before");
            last.out_tangent = 0.0;
            let value = last.value;
            out.push(Key {
                time,
                value,
                in_tangent: 0.0,
                out_tangent: f32::INFINITY,
            });
        }
        out.push(*k);
    }
    out
}

/// The same curve with a key at each of `times` (ascending, its own among them): part of a cubic is a cubic.
pub(super) fn cut(keys: &[Key], times: &[f32]) -> Vec<Key> {
    let flat = |time, value| Key {
        time,
        value,
        in_tangent: 0.0,
        out_tangent: 0.0,
    };
    let key = |&t: &f32| {
        let (before, after) = keys.split_at(keys.partition_point(|k| k.time < t));
        match (before.last(), after.first()) {
            (a, Some(k)) if k.time == t => Key {
                // Before its first key and after its last a curve is flat, whatever their tangents say.
                in_tangent: if a.is_none() && t > times[0] { 0.0 } else { k.in_tangent },
                out_tangent: if after.len() == 1 && t < times[times.len() - 1] {
                    0.0
                } else {
                    k.out_tangent
                },
                ..*k
            },
            (Some(a), Some(b)) if steps(a, b) => Key {
                in_tangent: f32::INFINITY,
                out_tangent: f32::INFINITY,
                ..flat(t, a.value)
            },
            (Some(a), Some(b)) => {
                let dt = b.time - a.time;
                let s = (t - a.time) / dt;
                let slope = 6.0 * s * (1.0 - s) * (b.value - a.value) / dt
                    + (1.0 - s) * (1.0 - 3.0 * s) * a.out_tangent
                    + s * (3.0 * s - 2.0) * b.in_tangent;
                Key {
                    time: t,
                    value: eval(&[*a, *b], t),
                    in_tangent: slope,
                    out_tangent: slope,
                }
            }
            (Some(k), None) | (None, Some(k)) => flat(t, k.value),
            (None, None) => flat(t, 0.0),
        }
    };
    times.iter().map(key).collect()
}

/// The materials whose `field` some of `clips` animate.
fn animated(clips: &[Clip], meshes: &[Mesh], field: MaterialField) -> BTreeSet<u32> {
    let moved: BTreeSet<MeshIndex> = (clips.iter().flat_map(|c| &c.curves))
        .filter_map(|c| material(&c.target))
        .filter(|m| m.1 == field)
        .map(|m| m.0)
        .collect();
    let drawn = moved.iter().flat_map(|&m| &meshes[m as usize].submeshes);
    drawn.map(|s| s.material).collect()
}

impl Importer<'_> {
    /// Gives the shaded sides that would follow the base texture `clips` move, but have a tiling of their own, a copy of
    /// that texture: by another index they stay (ADR 0224).
    pub(in crate::gltf_import) fn own_shades(&mut self, clips: &[Clip]) {
        let mut copies: HashMap<u32, u32> = HashMap::new();
        for i in animated(clips, &self.meshes, MaterialField::BaseColorTransform) {
            let family = self.families.get(i as usize).copied().flatten();
            let MaterialModel::Toon(t) = &mut self.materials[i as usize].model else {
                continue;
            };
            let own = family == Some(Family::Uts2 { own_shade: true }) || t.shade_tex != t.base_color_tex;
            if !(own && t.shade_follows_base()) {
                continue;
            }
            if let Some(shade) = &mut t.shade_tex {
                shade.texture = *copies.entry(shade.texture).or_insert_with(|| {
                    self.textures.push(self.textures[shade.texture as usize].clone());
                    self.textures.len() as u32 - 1
                });
            }
        }
    }
}

/// A loss per toon material whose `_MainTex_ST` a clip animates: the model moves the base texture and a shaded side that takes
/// it, MToon 0.x every texture but the matcap, and lilToon what it samples at `uvMain`.
pub(super) fn moved_alone(clips: &[Clip], s: &Scope) -> Vec<String> {
    let loss = |i: u32| {
        let m = &s.materials[i as usize];
        let MaterialModel::Toon(t) = &m.model else { return None };
        let shade = t.shade_tex.is_some() && !t.shade_follows_base();
        let bump = ("_BumpMap", t.normal.is_some());
        let width = t.outline.is_some_and(|o| o.width_tex.is_some());
        let others = match s.families.get(i as usize).copied().flatten() {
            Some(Family::MToon) => vec![
                ("_ShadeTexture", shade),
                bump,
                ("_EmissionMap", t.emission.is_some_and(|e| e.tex.is_some())),
                ("_OutlineWidthTexture", width),
            ],
            Some(Family::LilToon(_)) => vec![
                ("_ShadowColorTex", shade),
                bump,
                ("_MatCapBlendMask", t.matcaps.iter().any(|m| m.mask_tex.is_some())),
                ("_OutlineWidthMask", width),
            ],
            _ => return None,
        };
        let still: Vec<&str> = others.into_iter().filter(|o| o.1).map(|o| o.0).collect();
        (!still.is_empty()).then(|| {
            let still = still.join(", ");
            format!(
                "material `{}`: the animated _MainTex_ST moves _MainTex, not {still}",
                m.name
            )
        })
    };
    (animated(clips, s.meshes, MaterialField::BaseColorTransform).into_iter())
        .filter_map(loss)
        .collect()
}

/// A loss per lilToon material whose `_Color` a clip animates while its shadow is made of the lit colour: that is in the shade's
/// colour, or in a texture made of both, as saved.
pub(super) fn coloured_alone(clips: &[Clip], s: &Scope) -> Vec<String> {
    let loss = |i: u32| {
        let m = &s.materials[i as usize];
        let MaterialModel::Toon(t) = &m.model else { return None };
        let lil = matches!(s.families.get(i as usize), Some(Some(Family::LilToon(_))));
        let lit = t.shade_tex == t.base_color_tex || t.shade_tex.is_some_and(|own| s.mixed.contains(&own.texture));
        (lil && lit).then(|| {
            format!(
                "material `{}`: the animated _Color colours the lit side, not the shadow",
                m.name
            )
        })
    };
    (animated(clips, s.meshes, MaterialField::BaseColor).into_iter())
        .filter_map(loss)
        .collect()
}

fn sum(a: &Key, b: &Key) -> Key {
    Key {
        time: a.time,
        value: a.value + b.value,
        in_tangent: a.in_tangent + b.in_tangent,
        out_tangent: a.out_tangent + b.out_tangent,
    }
}

fn shift(k: &Key, by: f32) -> Key {
    Key {
        value: k.value + by,
        ..*k
    }
}
