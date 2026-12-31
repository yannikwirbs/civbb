//! The test world (ADR 0110): ground, stairs and two ramps up to a platform, and a wall, as rigid meshes, CC0.
//!
//! Metres, +Y up; a player at the origin facing +Z looks at the stairs (x -4 to -2), the walkable 30° ramp (x 0 to
//! 2) and the too steep 60° ramp (x 2 to 4), which all end at the platform's front edge (z 6, 1 m high, to z 10).
//! The wall stands at x 6 to 6.2, z 0 to 8, 2 m high. Behind the player a bench faces it, with one station (ADRs 0114, 0271).

use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::material::{AlphaMode, Material, MaterialModel, Pbr};
use civbb_format::math::{Transform, Vec3};
use civbb_format::mesh::{Mesh, Submesh};
use civbb_format::world::{Rules, ScriptObject, Scripts, Station, World};
use civbb_format::{BlobId, Document, Role};

use crate::{cross, normalize, sub};

/// Height of the platform's top.
pub const PLATFORM: f32 = 1.0;
/// Height of each stair step.
pub const STEP: f32 = 0.2;
/// Depth of each stair step.
pub const TREAD: f32 = 0.3;
/// Where the stairs, the ramps and the platform meet.
pub const FRONT: f32 = 6.0;
/// Height of the bench's top.
pub const BENCH: f32 = 0.45;
/// The bench's station: the point on its top below a sitter's hips, facing +Z.
pub const SEAT: Vec3 = [0.0, BENCH, -3.25];
/// Where a player leaving the bench stands.
pub const EXIT: Vec3 = [0.0, 0.0, -2.4];

/// The mirror (ADR 0174): its middle, and from there to its right and its upper edge for who looks into it. It faces
/// the origin across the way to the ramp, 8 m wide and 3 m high; not a mesh, so nobody walks into it.
pub const MIRROR: [Vec3; 3] = [[0.0, 1.5, 3.0], [-4.0, 0.0, 0.0], [0.0, 1.5, 0.0]];

/// The module of [`scripted`]: `turntable/Turntable.cs`, `turntable/Button.cs`, `turntable/Remote.cs` and
/// `turntable/world.json` as the script compiler makes it (ADR 0281). In this folder:
/// `dotnet ../../../script-compiler/bin/Debug/net6.0/script-compiler.dll world.json <folder of the .cs> -o turntable.wasm`
pub const TURNTABLE: &[u8] = include_bytes!("turntable/turntable.wasm");
/// Where the turntable of [`scripted`] turns: above everybody's reach, since what a player walks on stays at rest.
pub const TURNTABLE_AT: Vec3 = [-5.0, 2.6, 3.0];
/// Where the button of [`scripted`] stands, which stops and starts the turntable.
pub const BUTTON_AT: Vec3 = [-5.0, 0.0, 1.8];
/// Where the remote control of [`scripted`] lies, a pickup which stops and starts the turntable from the hand.
pub const REMOTE_AT: Vec3 = [-4.4, 1.1, 1.8];

/// Flat-shaded triangles of one material.
#[derive(Default)]
pub(crate) struct Part {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    indices: Vec<u32>,
}

impl Part {
    /// A planar polygon, corners counter-clockwise seen from the side it faces.
    pub(crate) fn face(&mut self, corners: &[Vec3]) {
        let n = normalize(cross(sub(corners[1], corners[0]), sub(corners[2], corners[0])));
        let first = self.positions.len() as u32;
        self.positions.extend_from_slice(corners);
        self.normals.extend(corners.iter().map(|_| n));
        for k in 1..corners.len() as u32 - 1 {
            self.indices.extend_from_slice(&[first, first + k, first + k + 1]);
        }
    }

    /// An axis-aligned box from `lo` to `hi` without its bottom.
    fn cuboid(&mut self, lo: Vec3, hi: Vec3) {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        self.face(&[[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]]);
        self.face(&[[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]]);
        self.face(&[[x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [x0, y0, z1]]);
        self.face(&[[x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [x0, y0, z0]]);
        self.face(&[[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]]);
    }

    /// A wedge over x `x0` to `x1` rising from the ground at z `z0` to `height` at z `z1`.
    fn ramp(&mut self, x0: f32, x1: f32, z0: f32, z1: f32, height: f32) {
        self.face(&[[x0, 0.0, z0], [x0, height, z1], [x1, height, z1], [x1, 0.0, z0]]);
        self.face(&[[x0, 0.0, z0], [x0, 0.0, z1], [x0, height, z1]]);
        self.face(&[[x1, 0.0, z0], [x1, height, z1], [x1, 0.0, z1]]);
    }

    pub(crate) fn mesh(self, name: &str, material: u32) -> Mesh {
        Mesh {
            name: name.into(),
            node: 0,
            submeshes: vec![Submesh {
                first_index: 0,
                index_count: self.indices.len() as u32,
                material,
            }],
            positions: self.positions,
            normals: self.normals,
            indices: self.indices,
            ..Mesh::default()
        }
    }
}

pub(crate) fn pbr(name: &str, color: Vec3) -> Material {
    Material {
        name: name.into(),
        model: MaterialModel::Pbr(Pbr {
            base_color: [color[0], color[1], color[2], 1.0],
            base_color_tex: None,
            metallic: 0.0,
            roughness: 0.9,
            metallic_roughness_tex: None,
            normal_tex: None,
            normal_scale: 1.0,
            occlusion_tex: None,
            emissive: [0.0; 3],
            emissive_tex: None,
        }),
        alpha: AlphaMode::Opaque,
        double_sided: false,
        order: 0,
    }
}

/// Run of a ramp `PLATFORM` high at `degrees`.
fn run(degrees: f32) -> f32 {
    PLATFORM / degrees.to_radians().tan()
}

/// The test world. Same world on every platform.
pub fn world() -> Document {
    let mut ground = Part::default();
    ground.face(&[
        [-15.0, 0.0, -15.0],
        [-15.0, 0.0, 15.0],
        [15.0, 0.0, 15.0],
        [15.0, 0.0, -15.0],
    ]);
    let mut stone = Part::default();
    stone.cuboid([-4.0, 0.0, FRONT], [4.0, PLATFORM, 10.0]);
    let steps = (PLATFORM / STEP).round() as u32;
    for k in 1..steps {
        let depth = TREAD * (steps - k) as f32;
        stone.cuboid([-4.0, 0.0, FRONT - depth], [-2.0, STEP * k as f32, FRONT]);
    }
    let mut ramps = Part::default();
    ramps.ramp(0.0, 2.0, FRONT - run(30.0), FRONT, PLATFORM);
    let mut steep = Part::default();
    steep.ramp(2.0, 4.0, FRONT - run(60.0), FRONT, PLATFORM);
    let mut wall = Part::default();
    wall.cuboid([6.0, 0.0, 0.0], [6.2, 2.0, 8.0]);
    let mut bench = Part::default();
    bench.cuboid([-1.0, 0.0, -3.5], [1.0, BENCH, -3.05]);
    let node = |name: &str, parent, translation| Node {
        name: name.into(),
        parent,
        rest: Transform {
            translation,
            ..Transform::IDENTITY
        },
        active: true,
    };
    Document {
        name: "Test world".into(),
        hierarchy: Hierarchy {
            nodes: vec![
                node("Test world", None, [0.0; 3]),
                node("Seat", Some(0), SEAT),
                node("Exit", Some(0), EXIT),
            ],
        },
        meshes: vec![
            ground.mesh("Ground", 0),
            stone.mesh("Stairs and platform", 1),
            ramps.mesh("Ramp", 2),
            steep.mesh("Steep ramp", 3),
            wall.mesh("Wall", 4),
            bench.mesh("Bench", 5),
        ],
        materials: vec![
            pbr("Ground", [0.35, 0.37, 0.35]),
            pbr("Stone", [0.7, 0.65, 0.55]),
            pbr("Ramp", [0.3, 0.45, 0.7]),
            pbr("Steep", [0.7, 0.3, 0.25]),
            pbr("Wall", [0.35, 0.6, 0.35]),
            pbr("Bench", [0.5, 0.33, 0.2]),
        ],
        role: Role::World(World {
            rules: Rules {
                flight: true,
                ..Rules::default()
            },
            stations: vec![Station {
                seat: 1,
                exit: 2,
                seated: true,
            }],
            spawn: None,
            scripts: None,
        }),
        ..Document::default()
    }
}

/// [`world`] with a turntable in the air that [`TURNTABLE`] turns, a button on a post that stops and starts it, and a remote
/// control on a stand that does so from the hand: after the world's nodes, the turntable's, the button's and below that
/// the one of its mesh, the remote's and its stand's. The module names them by these numbers.
pub fn scripted() -> Document {
    let mut document = world();
    let node = document.hierarchy.nodes.len() as u32;
    document.hierarchy.nodes.push(Node {
        name: "Turntable".into(),
        parent: Some(0),
        rest: Transform {
            translation: TURNTABLE_AT,
            ..Transform::IDENTITY
        },
        active: true,
    });
    let mut bar = Part::default();
    bar.cuboid([-0.6, 0.0, -0.15], [0.6, 0.2, 0.15]);
    // Seen from below, which a cuboid leaves open.
    bar.face(&[
        [-0.6, 0.0, -0.15],
        [0.6, 0.0, -0.15],
        [0.6, 0.0, 0.15],
        [-0.6, 0.0, 0.15],
    ]);
    let material = document.materials.len() as u32;
    document.materials.push(pbr("Turntable", [0.85, 0.75, 0.2]));
    document.meshes.push(Mesh {
        node,
        ..bar.mesh("Turntable", material)
    });
    let child = |name: &str, parent, translation| Node {
        name: name.into(),
        parent: Some(parent),
        rest: Transform {
            translation,
            ..Transform::IDENTITY
        },
        active: true,
    };
    let button = document.hierarchy.nodes.len() as u32;
    document.hierarchy.nodes.push(child("Button", 0, BUTTON_AT));
    document.hierarchy.nodes.push(child("Cap", button, [0.0, 1.0, 0.0]));
    // On the mesh's node a post down to the ground.
    let mut post = Part::default();
    post.cuboid([-0.12, -1.0, -0.12], [0.12, 0.05, 0.12]);
    let material = document.materials.len() as u32;
    document.materials.push(pbr("Button", [0.8, 0.15, 0.1]));
    document.meshes.push(Mesh {
        node: button + 1,
        ..post.mesh("Button", material)
    });
    let remote = document.hierarchy.nodes.len() as u32;
    document.hierarchy.nodes.push(child("Remote", 0, REMOTE_AT));
    let [x, y, z] = REMOTE_AT;
    // Not a child of the remote: it stays when that is taken.
    document.hierarchy.nodes.push(child("Stand", 0, [x, 0.0, z]));
    let mut case = Part::default();
    case.cuboid([-0.03, -0.02, -0.1], [0.03, 0.02, 0.1]);
    // Seen from below in the hand.
    case.face(&[
        [-0.03, -0.02, -0.1],
        [0.03, -0.02, -0.1],
        [0.03, -0.02, 0.1],
        [-0.03, -0.02, 0.1],
    ]);
    let mut stand = Part::default();
    stand.cuboid([-0.02, 0.0, -0.02], [0.02, y - 0.02, 0.02]);
    for (name, node, part, color) in [
        ("Remote", remote, case, [0.1, 0.1, 0.12]),
        ("Stand", remote + 1, stand, [0.4, 0.4, 0.45]),
    ] {
        let material = document.materials.len() as u32;
        document.materials.push(pbr(name, color));
        document.meshes.push(Mesh {
            node,
            ..part.mesh(name, material)
        });
    }
    if let Role::World(role) = &mut document.role {
        let mut scripts = Scripts::new(BlobId::of(TURNTABLE));
        scripts.objects = vec![ScriptObject {
            node: remote,
            kinds: 1 << 11,
            values: Vec::new(),
        }];
        role.scripts = Some(scripts);
    }
    document
}

#[cfg(test)]
mod tests {
    use civbb_format::{Caps, validate};

    use super::*;

    #[test]
    fn validates_and_faces_outwards() {
        let w = world();
        validate(&w, &Caps::default(), |_| true).unwrap_or_else(|e| panic!("{e:?}"));
        // Every top face points up and the ground covers the origin.
        let ground = &w.meshes[0];
        assert!(ground.normals.iter().all(|n| n[1] > 0.99));
        let ramp = &w.meshes[2];
        assert!((ramp.normals[0][1] - 30f32.to_radians().cos()).abs() < 1e-5);
        assert!(ramp.normals[0][2] < 0.0);
        let scripted = scripted();
        validate(&scripted, &Caps::default(), |id| id == BlobId::of(TURNTABLE)).unwrap_or_else(|e| panic!("{e:?}"));
        let [.., turntable, button, remote, stand] = scripted.meshes.as_slice() else {
            panic!("{}", scripted.meshes.len())
        };
        let nodes = &scripted.hierarchy.nodes;
        assert_eq!(turntable.node as usize, nodes.len() - 5);
        assert_eq!(nodes[button.node as usize].parent, Some(button.node - 1));
        assert!(turntable.normals.iter().any(|n| n[1] < -0.99), "it is seen from below");
        assert!(remote.normals.iter().any(|n| n[1] > 0.99) && remote.normals.iter().any(|n| n[1] < -0.99));
        assert_eq!(nodes[stand.node as usize].parent, Some(0), "the stand stays behind");
    }
}
