//! The pose message (ADR 0139): quantisation within its steps, deltas against acknowledged states, fallback to full
//! states after loss, the measured sizes, and canonical decoding of mutated updates.

use civbb_protocol::pose::{
    self, Eyes, FINGERS, Goal, POSITION_STEP, Platform, Point, Pose, ROOT_STEP, Receiver, Sender, Update, rotation,
};
use civbb_protocol::{ClientDatagram, Message, PlayerId, ServerDatagram};

fn normalise(q: [f32; 4]) -> [f32; 4] {
    let len = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    q.map(|c| c / len)
}

/// The angle between two unit quaternions, radians.
fn angle(a: [f32; 4], b: [f32; 4]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    2.0 * dot.abs().min(1.0).acos()
}

/// A 10-point pose at time `t` seconds: every goal and bend point moving, a usual parameter block (64 synced bits).
fn ten_point(t: f32) -> Pose {
    let wave = |i: usize| (t * 2.0 + i as f32).sin() * 0.3;
    let goal = |i: usize| Goal {
        pos: Point::from_metres([wave(i), 1.0 + wave(i + 1), wave(i + 2)]),
        rot: rotation::encode(normalise([wave(i), wave(i + 3), 0.1, 1.0])),
    };
    Pose {
        root: Pose::root_from_metres([t * 1.4, 0.0, -t]),
        heading: (t * 3000.0) as u16,
        goals: std::array::from_fn(|i| Some(goal(i))),
        bends: std::array::from_fn(|i| Some(Point::from_metres([wave(i + 7), 0.5, 0.3]))),
        look: 0,
        aside: 0,
        fingers: [None, None],
        eyes: None,
        platform: Platform {
            gestures: [1, 0],
            gesture_weights: [255, 0],
            velocity: [
                pose::quantise(1.4, pose::VELOCITY_STEP),
                0,
                pose::quantise(-1.0, pose::VELOCITY_STEP),
            ],
            angular_y: 0,
            upright: 255,
            eye_height: 1600,
            tracking: 6,
            viseme: 0,
            voice: 0,
            flags: Platform::GROUNDED | Platform::VR,
        },
        params: vec![0x5a; 8],
    }
}

#[test]
fn quantisation_stays_within_its_steps() {
    for m in [[0.0, 1.0, -0.5], [0.123_45, -1.987_6, 15.9], [-16.0, 3.3, 0.000_2]] {
        let back = Point::from_metres(m).metres();
        for (a, b) in m.iter().zip(back) {
            assert!((a - b).abs() <= POSITION_STEP / 2.0 + 1e-6, "{m:?} -> {back:?}");
        }
    }
    // Out of range clamps instead of wrapping.
    assert_eq!(Point::from_metres([100.0, -100.0, f32::NAN]).0, [i16::MAX, i16::MIN, 0]);
    let world = [1234.567, -0.001, 98_765.4];
    let back = Pose {
        root: Pose::root_from_metres(world),
        ..Pose::default()
    }
    .root_metres();
    for (a, b) in world.iter().zip(back) {
        assert!((a - b).abs() <= ROOT_STEP / 2.0 + 0.01 * ROOT_STEP, "{a} -> {b}");
    }
    // Rotations within 0.25 degrees, the sign of the quaternion irrelevant.
    let mut worst = 0.0f32;
    for i in 0..2000 {
        let f = i as f32;
        let q = normalise([(f * 0.37).sin(), (f * 0.11).cos(), (f * 0.53).sin(), (f * 0.07).cos()]);
        let q = if i % 2 == 0 { q } else { q.map(|c| -c) };
        worst = worst.max(angle(q, rotation::decode(rotation::encode(q))));
    }
    assert!(
        worst < 0.25f32.to_radians(),
        "worst rotation error {} degrees",
        worst.to_degrees()
    );
    assert_eq!(rotation::decode(rotation::encode([0.0; 4])), [0.0, 0.0, 0.0, 1.0]);
    // Any code decodes to a unit quaternion.
    for code in [0, u32::MAX, 0x4000_0000, 0xdead_beef] {
        let q = rotation::decode(code);
        assert!(
            (q.iter().map(|c| c * c).sum::<f32>() - 1.0).abs() < 1e-5,
            "{code:#x}: {q:?}"
        );
    }
}

#[test]
fn deltas_carry_only_changes_and_apply_back() {
    let a = ten_point(0.0);
    let mut b = a.clone();
    b.goals[1] = None;
    b.bends[0].as_mut().expect("set").0[2] += 1;
    b.fingers[0] = Some([-127; FINGERS]);
    b.eyes = Some(Eyes::default());
    let d = Update::new(10, &b, Some((9, &a)));
    assert_eq!((d.back, d.base()), (1, Some(9)));
    assert_eq!(
        d.changed.count_ones(),
        4,
        "the hand, the elbow, the fingers and the eyes"
    );
    assert_eq!(d.apply(&a), b);
    let lost = Update::new(11, &a, Some((10, &b)));
    assert_eq!(lost.apply(&b).eyes, None, "no longer tracked");
    let bytes = ClientDatagram::Pose {
        time: 7,
        update: d.clone().into(),
    }
    .encode();
    assert_eq!(
        ClientDatagram::decode(&bytes),
        Ok(ClientDatagram::Pose {
            time: 7,
            update: d.into()
        })
    );
    // An unchanged pose is a header only; a full state ignores the base it is applied to.
    let same = Update::new(11, &b, Some((10, &b)));
    assert_eq!((same.changed, same.encode_len()), (0, 13));
    let full = Update::new(12, &b, None);
    assert_eq!(full.apply(&a), b);
}

trait Len {
    fn encode_len(&self) -> usize;
}

impl Len for Update {
    fn encode_len(&self) -> usize {
        ServerDatagram::Pose {
            player: PlayerId(0),
            time: 0,
            update: self.clone().into(),
        }
        .encode()
        .len()
    }
}

#[test]
fn lost_updates_fall_back_to_acknowledged_bases_and_full_states() {
    let mut tx = Sender::default();
    let mut rx = Receiver::default();
    let poses: Vec<Pose> = (0..200).map(|i| ten_point(i as f32 / 30.0)).collect();
    // Nothing acknowledged yet: full states.
    let u0 = tx.update(&poses[0]);
    assert_eq!(u0.back, 0);
    assert_eq!(rx.receive(&u0), Some(&poses[0]));
    tx.ack(u0.seq);
    let u1 = tx.update(&poses[1]);
    assert_eq!(u1.base(), Some(u0.seq));
    // u1 is lost; u2 is still against u0, the newest acknowledged.
    let u2 = tx.update(&poses[2]);
    assert_eq!(u2.base(), Some(u0.seq));
    assert_eq!(rx.receive(&u2), Some(&poses[2]));
    // The late u1 is older than what the receiver has: ignored, not acknowledged.
    assert_eq!(rx.receive(&u1), None);
    tx.ack(u2.seq);
    tx.ack(u0.seq);
    let u3 = tx.update(&poses[3]);
    assert_eq!(u3.base(), Some(u2.seq), "an older ack does not move the base back");
    assert_eq!(rx.receive(&u3), Some(&poses[3]));
    // Acks lost for longer than the history: the base fell out, so the sender sends a full state.
    let mut last = u3;
    for p in &poses[4..4 + pose::HISTORY] {
        last = tx.update(p);
        assert!(rx.receive(&last).is_some());
    }
    assert_eq!(last.back, 0, "the acknowledged base left the history");
    // A receiver that lost its base drops the update instead of applying it to the wrong state.
    let mut fresh = Receiver::default();
    assert_eq!(fresh.receive(&u2), None);
    // Sequence numbers wrap.
    assert!(pose::newer(0, u16::MAX) && !pose::newer(u16::MAX, 0));
}

/// Prints the sizes ADR 0139 records (`cargo test -p civbb-protocol --test pose -- --nocapture`).
#[test]
fn sizes_against_the_bandwidth_estimate() {
    let len = |u: &Update| u.encode_len();
    let full = len(&Update::new(0, &ten_point(0.0), None));
    let moving = len(&Update::new(1, &ten_point(1.0 / 30.0), Some((0, &ten_point(0.0)))));
    // A desktop player: no goals, walking (root, heading, velocity change), parameters unchanged.
    let desk = |t: f32| Pose {
        root: Pose::root_from_metres([t * 1.4, 0.0, 0.0]),
        platform: Platform {
            velocity: [(t * 100.0) as i16, 0, 0],
            ..Platform::default()
        },
        params: vec![0x5a; 8],
        ..Pose::default()
    };
    let desktop = len(&Update::new(1, &desk(1.0 / 30.0), Some((0, &desk(0.0)))));
    let three = {
        let mut a = ten_point(0.0);
        let mut b = ten_point(1.0 / 30.0);
        for p in [&mut a, &mut b] {
            p.goals[3..].fill(None);
            p.bends = [None; 4];
        }
        len(&Update::new(1, &b, Some((0, &a))))
    };
    let eyes = {
        let look = |look| Pose {
            eyes: Some(Eyes { look, closed: 0 }),
            ..ten_point(0.0)
        };
        len(&Update::new(1, &look([3, 4]), Some((0, &look([1, 2])))))
            - len(&Update::new(1, &ten_point(0.0), Some((0, &ten_point(0.0)))))
    };
    // Its three bytes, and two more of field bits as nothing else changed.
    assert_eq!(eyes, 5);
    println!(
        "pose datagram bytes: 10-point full {full}, 10-point moving {moving}, 3-point moving {three}, desktop walking {desktop}, tracked eyes alone {eyes}"
    );
    assert!(
        full <= 160 && moving <= 150 && three <= 90 && desktop <= 50,
        "{full} {moving} {three} {desktop}"
    );
}

/// Truncates and flips bits of rich updates (LESSONS-parsers.md); whatever decodes must re-encode identically.
#[test]
fn mutated_updates_decode_canonically() {
    let mut rich = ten_point(0.5);
    rich.fingers = [Some([3; FINGERS]), Some([-9; FINGERS])];
    rich.eyes = Some(Eyes {
        look: [40, -7],
        closed: 9,
    });
    let seeds = [
        ClientDatagram::Pose {
            time: 0x0102_0304,
            update: Update::new(3, &rich, None).into(),
        }
        .encode(),
        ClientDatagram::Pose {
            time: 0x0102_0304,
            update: Update::new(3, &ten_point(0.6), Some((1, &rich))).into(),
        }
        .encode(),
    ];
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut decoded = 0;
    for seed in &seeds {
        for _ in 0..5000 {
            let mut b = seed.clone();
            let i = next() as usize % b.len();
            match next() % 3 {
                0 => b[i] ^= 1 << (next() % 8),
                1 => b.truncate(i),
                _ => b.insert(i, next() as u8),
            }
            if let Ok(m) = ClientDatagram::decode(&b) {
                decoded += 1;
                assert_eq!(m.encode(), b, "{m:?} re-encodes differently");
            }
        }
    }
    assert!(decoded > 1000, "only {decoded} mutants decoded: the test checks little");
}
