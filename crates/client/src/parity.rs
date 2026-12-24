//! FLIP parity: a test avatar and a reference rendered with the same camera rig, states and poses, compared per view
//! with NVIDIA FLIP and scored as a traffic light (design doc §10, ADR 0033).

use std::path::Path;
use std::sync::Arc;

use civbb_anim::{Controller, Instance};
use civbb_core::math::{Pose, transform_point};
use civbb_format::Document;
use civbb_format::animator::COMPILER_PARAMETER_PREFIX;
use civbb_format::cost::{Light, Parity, Region, Rig, RigView, StateParity, Thresholds, ViewScore};
use civbb_format::math::Vec3;
use civbb_format::state::Platform;
use civbb_render::Renderer;
use civbb_render::forward::{AMBIENT, LIGHT_COLOR, LIGHT_TOWARDS};
use serde::{Deserialize, Serialize};

use crate::extract::{Camera, Snapshot};
use crate::frame;
use crate::gpu::{self, Gpu, Scratch};
use crate::island::{Island, Model};
use crate::package::{Handle, Package};
use crate::view::{BACKGROUND, TextureImage};

/// Rig image size in pixels: square, as T-posed avatars are about as wide as tall.
pub const WIDTH: u32 = 640;
/// Rig image size in pixels.
pub const HEIGHT: u32 = 640;
/// The rig's vertical field of view in radians.
pub const FOV_Y: f32 = 0.6;
/// FLIP's default: a 0.7 m viewing distance from a 3840-pixel-wide 0.7 m display.
pub const PIXELS_PER_DEGREE: f32 = flip_rs::DEFAULT_PPD;
/// The traffic light's bounds against our own renderer (ADR 0033).
pub const THRESHOLDS: Thresholds = Thresholds {
    green_mean: 0.02,
    green_p99: 0.2,
    red_mean: 0.1,
    red_p99: 0.5,
};
/// The traffic light's bounds against Unity's renders (ADR 0083): green is the translation floor of exports with no
/// difference left but texture filtering and edge pixels, red a different look.
pub const UNITY_THRESHOLDS: Thresholds = Thresholds {
    green_mean: 0.06,
    green_p99: 0.25,
    red_mean: 0.12,
    red_p99: 0.9,
};
/// Simulation frames stepped per state.
pub const FRAMES_PER_STATE: u32 = 60;
/// Seconds per simulation frame.
pub const DT: f32 = 1.0 / 60.0;

/// One side of a comparison: a validated avatar and its decoded textures.
pub struct Side<'a> {
    /// The avatar.
    pub avatar: &'a Document,
    /// Its textures, from [`crate::view::decode_textures`].
    pub textures: &'a [Option<TextureImage>],
}

/// Where the reference images come from.
pub enum Reference<'a> {
    /// Our renderer drawing another package: the import before any compiler stage (ADR 0033).
    Package(Side<'a>),
    /// Unity's renders of the source (ADR 0048): `<state>-<view>.png` in `dir`, one per state of `handoff` and view.
    Unity {
        /// The hand-off Unity rendered.
        handoff: &'a Handoff,
        /// The directory holding the images.
        dir: &'a Path,
    },
}

/// Why parity was not scored.
#[derive(Debug)]
pub enum Error {
    /// The renderer failed, or there is no Vulkan loader or device.
    Render(civbb_render::Error),
    /// A Unity reference image is missing, unreadable or of another state.
    Reference(String),
}

impl From<civbb_render::Error> for Error {
    fn from(e: civbb_render::Error) -> Self {
        Self::Render(e)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Render(e) => e.fmt(f),
            Error::Reference(e) => f.write_str(e),
        }
    }
}

/// What a Unity reference render reproduces (ADR 0048), avatar space: `civbb-client rig` writes it, the exporter's
/// `Civbb.Exporter.Reference.Render` reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Handoff {
    /// The camera rig.
    pub rig: Rig,
    /// Unit direction towards the one directional light.
    pub light_towards: Vec3,
    /// What a white Lambert surface facing the light shows, linear.
    pub light_color: Vec3,
    /// Uniform ambient light, linear.
    pub ambient: Vec3,
    /// Seconds per simulation frame.
    pub dt: f32,
    /// Frames stepped per state before it renders.
    pub frames_per_state: u32,
    /// Every animator parameter with the value it starts at.
    pub parameters: Vec<HandoffParameter>,
    /// [`states`] in order: rest, then one parameter set per state on top of the state before.
    pub states: Vec<HandoffState>,
}

/// An animator parameter and a value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandoffParameter {
    /// The parameter's name.
    pub name: String,
    /// Its value.
    pub value: f32,
}

/// One state of [`Handoff::states`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandoffState {
    /// `rest`, `Hat=1`.
    pub name: String,
    /// The parameter this state sets; empty for rest.
    pub parameter: String,
    /// The value it sets.
    pub value: f32,
}

/// The hand-off for a Unity reference render of `avatar` (ADR 0048).
pub fn handoff(avatar: &Document) -> Handoff {
    let len = LIGHT_TOWARDS.iter().map(|x| x * x).sum::<f32>().sqrt();
    let rest = HandoffState {
        name: "rest".into(),
        parameter: String::new(),
        value: 0.0,
    };
    Handoff {
        rig: rig(avatar),
        light_towards: LIGHT_TOWARDS.map(|x| x / len),
        light_color: LIGHT_COLOR,
        ambient: AMBIENT,
        dt: DT,
        frames_per_state: FRAMES_PER_STATE,
        parameters: start(avatar)
            .into_iter()
            .map(|(name, value)| HandoffParameter { name, value })
            .collect(),
        states: std::iter::once(rest)
            .chain(toggles(avatar).into_iter().map(|(p, v)| HandoffState {
                name: format!("{p}={v}"),
                parameter: p,
                value: v,
            }))
            .collect(),
    }
}

/// Each state entry of an avatar with an animator, with the value a fresh local instance starts it at
/// (`Controller::start`; a platform value's `at_rest`). Platform values go under VRChat's names, as Unity sets
/// them (ADR 0096).
fn start(avatar: &Document) -> Vec<(String, f32)> {
    let Some(c) = Controller::new(avatar) else {
        return Vec::new();
    };
    let i = Instance::new(&c, true);
    let name = |e: &str| Platform::from_name(e).map_or(e.to_owned(), |p| p.vrchat_name().to_owned());
    c.state.entries.iter().map(|e| name(&e.name)).zip(i.params).collect()
}

/// Each state entry with the value away from its start it takes in [`states`]. Entries the compiler added are left
/// out, so a compiled avatar has its import's states.
pub fn toggles(avatar: &Document) -> Vec<(String, f32)> {
    start(avatar)
        .into_iter()
        .filter(|(p, _)| !p.starts_with(COMPILER_PARAMETER_PREFIX))
        .map(|(p, v)| (p, if v == 0.0 { 1.0 } else { 0.0 }))
        .collect()
}

/// Steps one island per avatar through the same states: rest, then each of `params` set (by entry name, VRChat's for
/// a platform value; [`toggles`] of the first avatar, or a hand-off's states) on top of the state before, [`FRAMES_PER_STATE`] frames each.
/// `start` is set before the first frame: the values a hand-off's reference started at, which may not be ours any more.
/// Calls `check` with the state number, its name (`rest`, `Hat=1`) and the islands after each.
pub fn states(
    avatars: &[&Document],
    start: &[(String, f32)],
    params: &[(String, f32)],
    mut check: impl FnMut(usize, &str, &[Island]),
) {
    let set = |island: &mut Island, (p, v): &(String, f32)| {
        let i = island.model().controller().and_then(|c| {
            let platform = || Platform::from_vrchat_name(p).and_then(|x| c.param(x.name()));
            c.param(p).or_else(platform)
        });
        if let (Some(i), Some(animator)) = (i, island.animator_mut()) {
            animator.params[i as usize] = *v;
        }
    };
    let mut islands: Vec<Island> = avatars
        .iter()
        .map(|a| Island::new(Arc::new(Model::new(a)), 1, true, Pose::IDENTITY))
        .collect();
    for island in &mut islands {
        start.iter().for_each(|s| set(island, s));
    }
    for state in 0..=params.len() {
        for island in &mut islands {
            if state > 0 {
                set(island, &params[state - 1]);
            }
            for _ in 0..FRAMES_PER_STATE {
                frame::step(std::slice::from_mut(island), |_, _| true, DT);
            }
        }
        let name = match state {
            0 => "rest".to_owned(),
            s => format!("{}={}", params[s - 1].0, params[s - 1].1),
        };
        check(state, &name, &islands);
    }
}

/// The rig for an avatar: front, left, back and right, level with the centre of its [`rest_bounds`], each as far
/// away as the bounds need to fill 90 % of the image (height or width across the view) from their near side.
pub fn rig(avatar: &Document) -> Rig {
    let (lo, hi) = rest_bounds(avatar);
    let centre: [f32; 3] = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
    let size: [f32; 3] = std::array::from_fn(|k| (hi[k] - lo[k]).max(0.01));
    let tan_y = (FOV_Y / 2.0).tan();
    let tan_x = tan_y * WIDTH as f32 / HEIGHT as f32;
    let views = [("front", 0.0_f32), ("left", 90.0), ("back", 180.0), ("right", 270.0)]
        .into_iter()
        .map(|(name, yaw)| {
            // Across and along the view: X and Z from the front and back, Z and X from the sides.
            let (across, along) = if yaw % 180.0 == 0.0 {
                (size[0], size[2])
            } else {
                (size[2], size[0])
            };
            let distance = (size[1] * 0.55 / tan_y).max(across * 0.55 / tan_x) + along / 2.0;
            let (s, c) = yaw.to_radians().sin_cos();
            RigView {
                name: name.into(),
                eye: [centre[0] + distance * s, centre[1], centre[2] + distance * c],
                target: centre,
            }
        })
        .collect();
    Rig {
        width: WIDTH,
        height: HEIGHT,
        fov_y: FOV_Y,
        background: [BACKGROUND[0], BACKGROUND[1], BACKGROUND[2]],
        views,
    }
}

/// The world-space bounds of what the avatar shows at rest: the vertices of meshes on active nodes after
/// [`FRAMES_PER_STATE`] frames, skinned and with shape weights applied. All zero when nothing shows.
pub fn rest_bounds(avatar: &Document) -> (Vec3, Vec3) {
    let mut island = Island::new(Arc::new(Model::new(avatar)), 1, true, Pose::IDENTITY);
    for _ in 0..FRAMES_PER_STATE {
        frame::step(std::slice::from_mut(&mut island), |_, _| true, DT);
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (mesh, vertices) in avatar.meshes.iter().zip(placed(avatar, &island)) {
        if island.active()[mesh.node as usize] {
            for p in vertices {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
    }
    if lo[0] > hi[0] { ([0.0; 3], [0.0; 3]) } else { (lo, hi) }
}

/// Every mesh's vertices in world space after the island's shape weights and skinning, as the GPU places them.
pub fn placed(avatar: &Document, island: &Island) -> Vec<Vec<Vec3>> {
    let mut weights = Vec::new();
    island.shape_weights(&mut weights);
    let mut out = Vec::new();
    for (mesh, weights) in avatar.meshes.iter().zip(&weights) {
        let mut pos = mesh.positions.clone();
        for (s, &w) in mesh.blend_shapes.iter().zip(weights) {
            if w != 0.0 {
                for d in &s.deltas {
                    (0..3).for_each(|k| pos[d.vertex as usize][k] += w * d.position[k]);
                }
            }
        }
        let placed: Vec<Vec3> = match &mesh.skin {
            Some(s) if !s.joints.is_empty() => pos
                .iter()
                .zip(&s.vertex_joints)
                .zip(&s.vertex_weights)
                .map(|((p, js), ws)| {
                    let mut v = [0.0; 3];
                    for (&j, &w) in js.iter().zip(ws).filter(|(_, w)| **w != 0.0) {
                        let bound = transform_point(&s.inverse_bind[j as usize], *p);
                        let q = island.place(s.joints[j as usize], bound);
                        (0..3).for_each(|k| v[k] += w * q[k]);
                    }
                    v
                })
                .collect(),
            _ => pos.iter().map(|p| island.place(mesh.node, *p)).collect(),
        };
        // Signed zeros compare equal but sort apart.
        out.push(placed.iter().map(|p| p.map(|x| x + 0.0)).collect());
    }
    out
}

/// Renders `test` and, for a package, the reference with the reference's [`rig`] (a Unity reference's hand-off rig)
/// in every [`states`] state and scores each view. With `images`, writes `<state>-<view>.png` there (reference, test
/// and the FLIP error map side by side) for the rest state and every state that is not green; a failed write is
/// reported on stderr. Fails with [`civbb_render::Error::NoDevice`] or [`civbb_render::Error::Load`] where there is
/// no device.
pub fn run(reference: Reference, test: Side, images: Option<&Path>) -> Result<Parity, Error> {
    let (rig, source, sides, thresholds) = match &reference {
        Reference::Package(r) => (rig(r.avatar), "source", vec![r, &test], THRESHOLDS),
        Reference::Unity { handoff, .. } => (handoff.rig.clone(), "unity", vec![&test], UNITY_THRESHOLDS),
    };
    let mut renderer = Renderer::headless(cfg!(debug_assertions), WIDTH, HEIGHT)?;
    let packages: Vec<Handle> = (sides.iter())
        .map(|s| Package::new(s.avatar.clone(), s.textures.to_vec()))
        .collect();
    // Single-sampled, as Unity's references are (ADRs 0048, 0120).
    let mut gpus: Vec<Gpu> = sides.iter().map(|_| Gpu::new(&renderer, 1, 1)).collect();
    let mut scratch = [Scratch::default(), Scratch::default()];
    let mut snapshots = [Snapshot::default(), Snapshot::default()];
    let mut scored = Vec::new();
    let mut failed = None;
    if let Some(dir) = images
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        eprintln!("civbb-client: {}: {e}", dir.display());
    }
    let avatars: Vec<&Document> = sides.iter().map(|s| s.avatar).collect();
    // Against Unity, exactly the states it rendered.
    let params = match &reference {
        Reference::Package(r) => toggles(r.avatar),
        Reference::Unity { handoff, .. } => (handoff.states.iter().skip(1))
            .map(|s| (s.parameter.clone(), s.value))
            .collect(),
    };
    // From the values it started at: `rig` wrote them with the rules of its day (#269).
    let begin: Vec<(String, f32)> = match &reference {
        Reference::Package(_) => Vec::new(),
        Reference::Unity { handoff, .. } => (handoff.parameters.iter()).map(|p| (p.name.clone(), p.value)).collect(),
    };
    if !begin.is_empty() {
        for (p, ours) in start(test.avatar) {
            if let Some((_, v)) = begin.iter().find(|(q, v)| *q == p && *v != ours) {
                eprintln!("civbb-client: {p} starts at {ours}, in the reference at {v}");
            }
        }
    }
    states(&avatars, &begin, &params, |state, name, islands| {
        if failed.is_some() {
            return;
        }
        // Synchronous: each state is extracted and drawn on this thread (ADR 0103).
        for (k, package) in packages.iter().enumerate() {
            snapshots[k].extract(std::iter::once((0, package, &islands[k])), Camera::default());
        }
        let mut shots = Vec::with_capacity(rig.views.len());
        let mut views = Vec::with_capacity(rig.views.len());
        for v in &rig.views {
            let mut pair = Vec::with_capacity(2);
            if let Reference::Unity { handoff, dir } = &reference {
                match unity_image(dir, handoff, state, name, &v.name) {
                    Ok(texels) => pair.push(texels),
                    Err(e) => {
                        failed = Some(Error::Reference(e));
                        return;
                    }
                }
            }
            for k in 0..sides.len() {
                snapshots[k].camera = Camera {
                    eye: v.eye,
                    target: v.target,
                    fov_y: FOV_Y,
                    clear: BACKGROUND,
                    stage: None,
                };
                let drawn = gpu::draw(&mut renderer, &mut gpus[k], &snapshots[k], &mut scratch[k])
                    .and_then(|_| renderer.read_last());
                match drawn {
                    Ok(texels) => pair.push(texels),
                    Err(e) => {
                        failed = Some(e.into());
                        return;
                    }
                }
            }
            let (score, error) = compare(&pair[0], &pair[1], WIDTH, HEIGHT);
            views.push(score);
            shots.push((pair, error));
        }
        let light = views.iter().map(|s| light(s, &thresholds)).max().unwrap_or_default();
        if let Some(dir) = images
            && (state == 0 || light != Light::Green)
        {
            for (v, (pair, error)) in rig.views.iter().zip(&shots) {
                let path = dir.join(format!("{state:03}-{}.png", v.name));
                if let Err(e) = side_by_side(&pair[0], &pair[1], error).save(&path) {
                    eprintln!("civbb-client: {}: {e}", path.display());
                }
            }
        }
        scored.push(StateParity {
            name: name.to_owned(),
            light,
            views,
        });
    });
    destroy(&renderer, gpus);
    if let Some(e) = failed {
        return Err(e);
    }
    // Validation runs in debug builds only; an error there is a renderer bug, not the avatar's.
    let errors = renderer.context().validation_errors();
    assert!(errors == 0, "{errors} Vulkan validation errors");
    Ok(Parity {
        reference: source.into(),
        rig,
        pixels_per_degree: PIXELS_PER_DEGREE,
        thresholds,
        light: scored.iter().map(|s| s.light).max().unwrap_or_default(),
        states: scored,
    })
}

/// Unity's render of state `state` (named `name` here) from view `view` as [`civbb_render::HEADLESS_FORMAT`] texels.
fn unity_image(dir: &Path, handoff: &Handoff, state: usize, name: &str, view: &str) -> Result<Vec<u8>, String> {
    match handoff.states.get(state) {
        Some(s) if s.name == name => {}
        other => {
            let theirs = other.map_or("missing", |s| s.name.as_str());
            return Err(format!("state {state} is {name} here but {theirs} in the hand-off"));
        }
    }
    let path = dir.join(format!("{state:03}-{view}.png"));
    let image = image::open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .into_rgb8();
    if image.dimensions() != (WIDTH, HEIGHT) {
        return Err(format!("{}: not {WIDTH}x{HEIGHT}", path.display()));
    }
    Ok(image.pixels().flat_map(|p| [p[2], p[1], p[0], 255]).collect())
}

fn destroy(renderer: &Renderer, gpus: Vec<Gpu>) {
    // SAFETY: after the wait nothing is in flight.
    unsafe {
        let _ = renderer.context().device().device_wait_idle();
        for gpu in gpus {
            gpu.destroy(renderer);
        }
    }
}

/// FLIP of two `width` by `height` images of [`civbb_render::HEADLESS_FORMAT`] texels (BGRA8, sRGB-encoded): the
/// score over the pixels that are not the rig's background in either image, split into interior and silhouette
/// (`ViewScore::interior`), and the full error map.
pub fn compare(reference: &[u8], test: &[u8], width: u32, height: u32) -> (ViewScore, Vec<f32>) {
    let background = background_texel();
    let mask = |texels: &[u8]| -> Vec<bool> {
        let near = |px: &[u8; 4]| (0..3).all(|k| px[k].abs_diff(background[k]) <= 1);
        texels.as_chunks::<4>().0.iter().map(|px| !near(px)).collect()
    };
    let (r, t) = (mask(reference), mask(test));
    let (w, h) = (width as usize, height as usize);
    // A pixel is at an edge of a mask when its 3x3 neighbourhood (clipped to the image) is not all the same.
    let edge = |m: &[bool], i: usize| {
        let (x, y) = (i % w, i / w);
        (y.saturating_sub(1)..(y + 2).min(h))
            .any(|v| (x.saturating_sub(1)..(x + 2).min(w)).any(|u| m[v * w + u] != m[i]))
    };
    let error = flip(&rgb(reference), &rgb(test), width, height);
    let (mut all, mut interior, mut silhouette) = (Vec::new(), Vec::new(), Vec::new());
    for (i, &e) in error.iter().enumerate() {
        if !r[i] && !t[i] {
            continue;
        }
        all.push(e);
        if r[i] && t[i] && !edge(&r, i) && !edge(&t, i) {
            interior.push(e);
        } else {
            silhouette.push(e);
        }
    }
    let region = |errors: &mut Vec<f32>| {
        let s = score(errors);
        Region {
            mean: s.mean,
            p99: s.p99,
            pixels: s.pixels,
        }
    };
    let score = ViewScore {
        interior: region(&mut interior),
        silhouette: region(&mut silhouette),
        ..score(&mut all)
    };
    (score, error)
}

/// FLIP's error map of two sRGB RGB8 images, rows from the top; 0 where equal, up to 1.
pub fn flip(reference: &[u8], test: &[u8], width: u32, height: u32) -> Vec<f32> {
    let image = |px: &[u8]| flip_rs::RgbImage::new(width as usize, height as usize, px.to_vec()).expect("RGB8 size");
    flip_rs::ldr_flip(&image(reference), &image(test), PIXELS_PER_DEGREE)
        .expect("8-bit input and the default viewing distance are valid")
        .into_pixels()
}

/// Mean, 99th percentile, largest and count of `errors` (sorted in place); zeros when empty.
pub fn score(errors: &mut [f32]) -> ViewScore {
    if errors.is_empty() {
        return ViewScore::default();
    }
    errors.sort_by(f32::total_cmp);
    let n = errors.len();
    ViewScore {
        mean: (errors.iter().map(|&e| f64::from(e)).sum::<f64>() / n as f64) as f32,
        p99: errors[((n - 1) as f64 * 0.99).round() as usize],
        max: errors[n - 1],
        pixels: n as u32,
        ..ViewScore::default()
    }
}

/// A view's light under `t`.
pub fn light(s: &ViewScore, t: &Thresholds) -> Light {
    if s.mean > t.red_mean || s.p99 > t.red_p99 {
        Light::Red
    } else if s.mean > t.green_mean || s.p99 > t.green_p99 {
        Light::Yellow
    } else {
        Light::Green
    }
}

/// The background colour as the headless target stores it: linear to sRGB-encoded bytes.
fn background_texel() -> [u8; 3] {
    let encode = |c: f32| {
        let s = if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round() as u8
    };
    [encode(BACKGROUND[2]), encode(BACKGROUND[1]), encode(BACKGROUND[0])]
}

/// BGRA8 texels to RGB8.
fn rgb(bgra: &[u8]) -> Vec<u8> {
    bgra.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0]])
        .collect()
}

/// Reference, test and the error map in FLIP's magma colours, side by side.
fn side_by_side(reference: &[u8], test: &[u8], error: &[f32]) -> image::RgbImage {
    let (r, t) = (rgb(reference), rgb(test));
    image::RgbImage::from_fn(WIDTH * 3, HEIGHT, |x, y| {
        let (panel, x) = (x / WIDTH, x % WIDTH);
        let i = (y * WIDTH + x) as usize;
        match panel {
            0 => image::Rgb([r[3 * i], r[3 * i + 1], r[3 * i + 2]]),
            1 => image::Rgb([t[3 * i], t[3 * i + 1], t[3 * i + 2]]),
            _ => {
                let c = flip_rs::MAGMA[(error[i].clamp(0.0, 1.0) * 255.0).round() as usize];
                image::Rgb(c.map(|v| (v * 255.0).round() as u8))
            }
        }
    })
}
