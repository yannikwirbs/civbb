//! Writes seed inputs for every fuzz target into `fuzz/corpus/<target>/`, generated from the CC0 corpus.

#[path = "../../../crates/client/tests/hostile/avatar.rs"]
mod avatar;

use std::fs;
use std::path::Path;

use civbb_format::package::Platform;
use civbb_format::{SigningKey, cbor};
use civbb_pipeline::{Limits, import, package};

/// A minimal VRM 1.0 document with a humanoid, an expression and a spring, so the VRM paths get seeded too.
const VRM: &str = r#"{"asset":{"version":"2.0"},"extensionsUsed":["VRMC_vrm","VRMC_springBone"],
"scenes":[{"nodes":[0]}],"nodes":[{"name":"Root","children":[1]},{"name":"Hips","children":[2]},
{"name":"Head","translation":[0,1.5,0]}],"extensions":{"VRMC_vrm":{"specVersion":"1.0",
"humanoid":{"humanBones":{"hips":{"node":1},"head":{"node":2}}},"expressions":{"preset":{"happy":{}}}},
"VRMC_springBone":{"specVersion":"1.0","springs":[{"joints":[{"node":1},{"node":2}]}]}}}"#;

/// One triangle drawn once per material, each material an `X_toon_material` of another shader family (ADR 0043):
/// lilToon by GUID, Poiyomi, UTS2, MToon, Standard with emission, VRChat Mobile and unlit; their textures name a
/// texture the document lacks.
const TOON: &str = include_str!("../../../crates/pipeline/tests/fixtures/toon-materials.gltf");

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus");
    let write = |target: &str, name: &str, bytes: &[u8]| {
        let d = dir.join(target);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(name), bytes).unwrap();
    };
    let lean = civbb_corpus::generate(&civbb_corpus::lean());
    let glb = civbb_corpus::gltf::to_glb(&lean);
    write("gltf_import", "lean.glb", &glb);
    write("gltf_import", "lean-source.glb", &civbb_corpus::gltf::to_source_glb(&lean));
    write("gltf_import", "vrm1.gltf", VRM.as_bytes());
    let toon = import(TOON.as_bytes(), &Limits::default(), |_| None).expect("the toon seed imports");
    assert_eq!(toon.avatar.materials.len(), 7, "every toon seed material maps");
    write("gltf_import", "toon-materials.gltf", TOON.as_bytes());
    // The stages need what the importer accepts: the same seeds, the source GLB first (toggles, chains, contacts).
    write("compile", "lean-source.glb", &civbb_corpus::gltf::to_source_glb(&lean));
    write("compile", "lean.glb", &glb);
    write("compile", "toon-materials.gltf", TOON.as_bytes());
    write("avatar_validate", "lean.cbor", &cbor::to_vec(&lean));
    // For `avatar_run`: every way to change a number and one to repeat a list, in every part of the document.
    let base = avatar::Base::new();
    avatar::show(base.change(&[]).expect("valid as it is"));
    let mut valid = 0;
    for how in (0u8..17).chain([200]) {
        for part in 0..10 {
            let change = |n: u8| -> [u8; avatar::CHANGE] { [part, how.wrapping_mul(31).wrapping_add(n), 0, how, 3 + n, 0, 0, 0] };
            valid += u32::from(base.change(&change(0)).is_some());
            write("avatar_run", &format!("{part}-{how}.bin"), &[change(0), change(97)].concat());
        }
    }
    assert!(valid > 60, "only {valid} of the changes are valid");
    let imported = import(&glb, &Limits::default(), |_| None).expect("lean imports");
    let signed = package(imported, Platform::Desktop).encode_signed(&SigningKey::from_bytes(&[7; 32]));
    write("package_decode", "lean.civpkg", &signed);
    let image = image::RgbaImage::from_fn(16, 8, |x, y| image::Rgba([x as u8 * 16, y as u8 * 32, 128, 255]));
    use civbb_pipeline::texture::Codec;
    for (name, codec) in [("uastc.ktx2", Codec::Uastc), ("xuastc.ktx2", Codec::Xuastc(75))] {
        let ktx2 = civbb_pipeline::texture::encode_ktx2(&image, true, codec).expect("encodes");
        write("ktx2_transcode", name, &ktx2);
    }
    use civbb_protocol::pose::{Eyes, Goal, Point, Pose, Update};
    use civbb_protocol::{
        ClientControl, ClientDatagram, Identity, InstanceId, Message, PlayerId, Refusal, SeatKey, ServerControl,
    };
    let key = SeatKey([0x5a; 16]);
    // A pose with every optional field, full and as a delta against the default pose.
    let goal = Some(Goal { pos: Point([1, 2, 3]), rot: 0x4000_0000 });
    let pose = Pose {
        root: [1, 2, 3],
        heading: 7,
        goals: [goal; 7],
        bends: [Some(Point([4, 5, 6])); 4],
        look: -3,
        aside: 5,
        fingers: [Some([1; 20]), Some([-1; 20])],
        eyes: Some(Eyes { look: [8, -9], closed: 10 }),
        params: vec![0x5a; 8],
        ..Pose::default()
    };
    use civbb_protocol::thing::{Adjust, Grip, Hand, Item, Part, Place, Request, Spot, Thing, ThingId};
    let (thing, place) = (ThingId(1), Place { pos: [1, 2, 3], rot: 0x4000_0000 });
    let grip = Grip { hand: Hand::Right, offset: Goal { pos: Point([1, 2, 3]), rot: 0x4000_0000 } };
    let lying = Thing { id: thing, item: 1, owner: PlayerId(1), spot: Spot::Lying(place) };
    let held = Spot::Held { by: PlayerId(1), grip, waits: Some(PlayerId(2)) };
    let held = Thing { spot: held, ..lying };
    let (part, adjust) = (Part::Face, Adjust { shift: [1, -2, 3], turn: [4, 5, -6], size: 7 });
    let worn = Thing { spot: Spot::Worn { by: PlayerId(1), part, adjust }, ..lying };
    let asks = |request| ClientControl::Thing { request }.encode();
    use civbb_protocol::grab::{self, Hold};
    use civbb_protocol::script;
    let hold = Hold { on: PlayerId(1), chain: 2, bone: 3 };
    let grabs = |request| ClientControl::Grab { request }.encode();
    let scripts = |request| ClientControl::Script { request }.encode();
    let state = script::State { of: script::Script { object: 300, script: 5 }, bytes: vec![1, 2, 3] };
    let owner = script::Owner { object: 300, player: PlayerId(2) };
    let messages = [
        ClientDatagram::Pose { time: 1_000_000, update: Update::new(9, &pose, None).into() }.encode(),
        ClientDatagram::Pose { time: 1_033_333, update: Update::new(9, &pose, Some((8, &Pose::default()))).into() }.encode(),
        ClientControl::Ping { time: 5 }.encode(),
        ServerControl::Pong { time: 5, server: 1_000_000 }.encode(),
        ClientDatagram::Ack { acks: vec![(PlayerId(1), 9)] }.encode(),
        ClientDatagram::Voice { seq: 1, time: 1_000_000, frame: vec![0x78; 80] }.encode(),
        ClientControl::Hello { version: 1, build: "dev".into() }.encode(),
        ClientControl::Join { instance: InstanceId(7), key }.encode(),
        ClientControl::Enter { token: civbb_protocol::Token([0x5a; civbb_protocol::Token::LEN]), key }.encode(),
        ServerControl::Refused { reason: Refusal::Token }.encode(),
        ServerControl::Joined { instance: InstanceId(7), you: PlayerId(1) }.encode(),
        ServerControl::PlayerJoined { player: PlayerId(1), who: Identity([0x5a; 16]), avatar: None, pose: None }.encode(),
        ServerControl::Refused { reason: Refusal::Version { oldest: 1, newest: 1 } }.encode(),
        civbb_protocol::frame::encode(&ClientControl::Leave),
        asks(Request::Spawn { item: 1, place }),
        asks(Request::Take { thing, grip }),
        asks(Request::PutDown { thing, place }),
        asks(Request::PutAway { thing }),
        asks(Request::Clear),
        asks(Request::Wear { thing, part, adjust }),
        asks(Request::AskToDress { who: PlayerId(2) }),
        asks(Request::MayDress { who: PlayerId(2), may: true }),
        asks(Request::Dress { thing, who: PlayerId(2), part }),
        grabs(grab::Request::Grab { hand: Hand::Right, hold }),
        grabs(grab::Request::LetGo { hand: Hand::Left, pose: true }),
        grabs(grab::Request::ShakeOff { by: PlayerId(2), hand: Hand::Left }),
        ServerControl::Items { host: true, items: vec![Item { package: [0x5a; 32], name: "Cup".into() }] }.encode(),
        ServerControl::Things { things: vec![lying, held, worn] }.encode(),
        ServerControl::ThingsGone { things: vec![thing] }.encode(),
        ServerControl::Muted { muted: true }.encode(),
        ServerControl::Dressing { who: PlayerId(2), asks: true, lets: false, may: true }.encode(),
        ServerControl::Grabbed { by: PlayerId(2), hand: Hand::Right, hold }.encode(),
        ServerControl::LetGo { by: PlayerId(2), hand: Hand::Right, pose: true }.encode(),
        ClientControl::World { module: [0x5a; 32] }.encode(),
        scripts(script::Request::State(state.clone())),
        scripts(script::Request::Own(owner)),
        scripts(script::Request::Call { of: state.of, to: script::To::Owner, name: "Go".into() }),
        ServerControl::World { shared: true, master: PlayerId(2) }.encode(),
        ServerControl::Owners { owners: vec![owner; 2] }.encode(),
        ServerControl::States { states: vec![state.clone(); 2] }.encode(),
        ServerControl::Called { of: state.of, name: "Go".into() }.encode(),
    ];
    for (i, m) in messages.iter().enumerate() {
        write("protocol_decode", &format!("message-{i}.bin"), m);
    }
    // Half a second of a voice-like buzz, as `voice_decode` reads it: length, two offsets of 0 and the packet.
    let (mut encoder, mut voice) = (civbb_audio::opus::Encoder::default(), Vec::new());
    let mut packets = Vec::new();
    for f in 0..25 {
        let frame = std::array::from_fn(|i| ((f * civbb_audio::opus::FRAME + i) % 320) as f32 / 640.0 - 0.25);
        let packet = encoder.encode(&frame).expect("a buzz is no silence");
        voice.extend([packet.len() as u8, 0, 0]);
        voice.extend(packet);
        packets.push(packet.to_vec());
    }
    write("voice_decode", "buzz.bin", &voice);
    // The same as a clip, as `clip_play` reads it: from the beginning, looping, at speed 1.
    let blob = civbb_format::audio::OpusClip::write(1, 312, 25 * 960 - 312, &packets).expect("a clip");
    write("clip_play", "buzz.bin", &[&[0, 65], &blob[..]].concat());
    // The script host's: a module as it is (first byte even), and two lists of host calls (odd).
    let module = wat::parse_str(r#"(module (memory (export "memory") 1) (func (export "update") (loop $l br $l)))"#)
        .expect("a module");
    write("script_module", "loop.bin", &[&[0], &module[..]].concat());
    for (i, step) in [7u8, 31].into_iter().enumerate() {
        let calls: Vec<u8> = (0..200u8).map(|n| n.wrapping_mul(step)).collect();
        write("script_module", &format!("calls-{i}.bin"), &[&[1], &calls[..]].concat());
    }
    println!("seeds written to {}", dir.display());
}
