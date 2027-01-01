//! Pins the wire bytes of every message and, with [`WIRE`], the version they belong to (a change needs a new one, ADR 0181),
//! and checks that decoding hostile bytes fails cleanly and that whatever decodes re-encodes to the same bytes.

use civbb_protocol::frame::{self, MAX_FRAME};
use civbb_protocol::grab::{self, Hold};
use civbb_protocol::message::{MAX_ACKS, MAX_BUILD, MAX_VOICE};
use civbb_protocol::pose::{self, Eyes, Goal, MAX_PARAMS, Platform, Point, Pose, Update};
use civbb_protocol::script::{
    self, MAX_NAME, MAX_OWNERS, MAX_STATE, MAX_STATES, MAX_STATES_BYTES, Owner, SOMEBODY, Script, State, To,
};
use civbb_protocol::thing::{
    Adjust, Grip, Hand, Item, MAX_ITEM_NAME, MAX_ITEMS, MAX_THINGS, Part, Place, Request, Spot, Thing, ThingId,
};
use civbb_protocol::token::{Claims, SigningKey};
use civbb_protocol::{
    AccountId, AvatarId, ClientControl, ClientDatagram, Error, Identity, InstanceId, Message, NodeId, PlayerId,
    Refusal, SeatKey, ServerControl, ServerDatagram, VERSION, negotiate,
};

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

const AVATAR: AvatarId = AvatarId([0xa5; 32]);
const KEY: SeatKey = SeatKey([0x5a; 16]);
const WHO: Identity = Identity([0x55; 16]);

/// Signatures of Ed25519 follow from key and message, so a token's bytes are fixed too.
fn token() -> civbb_protocol::Token {
    let claims = Claims {
        node: NodeId([0x11; 32]),
        run: 0x0102_0304_0506_0708,
        instance: InstanceId(7),
        account: AccountId([0x22; 16]),
        id: [0x33; 16],
        expires: 60_000_000,
    };
    claims.sign(&SigningKey::from_bytes(&[0x44; 32]))
}

const ENTER: &str = "06 1111111111111111111111111111111111111111111111111111111111111111 0807060504030201 0700000000000000 \
    22222222222222222222222222222222 33333333333333333333333333333333 0087930300000000 \
    5862e2829bd7fe4158e257067ff50396ea9683e4da99784f0ea3865f4f66a026 \
    b5364a2aaba2db6a671c74b1dff15b31546035b78e9b4ba86133ac2c2286d400 5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

fn client_controls() -> Vec<(ClientControl, &'static str)> {
    vec![
        (
            ClientControl::Hello {
                version: 1,
                build: "dev".into(),
            },
            "01 0100 03 646576",
        ),
        (
            ClientControl::Join {
                instance: InstanceId(0x0102_0304_0506_0708),
                key: KEY,
            },
            "02 0807060504030201 5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a",
        ),
        (ClientControl::Leave, "03"),
        (
            ClientControl::Avatar { avatar: AVATAR },
            "04 a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5",
        ),
        (
            ClientControl::Ping {
                time: 0x0102_0304_0506_0708,
            },
            "05 0807060504030201",
        ),
        (
            ClientControl::Enter {
                token: token(),
                key: KEY,
            },
            ENTER,
        ),
        (
            asks(Request::Spawn { item: 3, place: PLACE }),
            "07 01 03 01000000feffffff04030201 0d0c0b0a",
        ),
        (
            asks(Request::Take {
                thing: THING,
                grip: grip(Hand::Left),
            }),
            "07 02 0201 00 0100feff2c01 0d0c0b0a",
        ),
        (
            asks(Request::Take {
                thing: THING,
                grip: grip(Hand::Right),
            }),
            "07 02 0201 01 0100feff2c01 0d0c0b0a",
        ),
        (
            asks(Request::PutDown {
                thing: THING,
                place: PLACE,
            }),
            "07 03 0201 01000000feffffff04030201 0d0c0b0a",
        ),
        (asks(Request::PutAway { thing: THING }), "07 04 0201"),
        (asks(Request::Clear), "07 05"),
        (
            asks(Request::Wear {
                thing: THING,
                part: Part::Hips,
                adjust: ADJUST,
            }),
            "07 06 0201 06 01fe03 fc0580 7f",
        ),
        (asks(Request::AskToDress { who: PlayerId(0x0304) }), "07 07 0403"),
        (
            asks(Request::MayDress {
                who: PlayerId(0x0304),
                may: true,
            }),
            "07 08 0403 01",
        ),
        (
            asks(Request::Dress {
                thing: THING,
                who: PlayerId(0x0304),
                part: Part::Hips,
            }),
            "07 09 0201 0403 06",
        ),
        (
            grabs(grab::Request::Grab {
                hand: Hand::Right,
                hold: HOLD,
            }),
            "08 01 01 0403 0605 0807",
        ),
        (
            grabs(grab::Request::LetGo {
                hand: Hand::Left,
                pose: true,
            }),
            "08 02 00 01",
        ),
        (
            grabs(grab::Request::ShakeOff {
                by: PlayerId(0x0304),
                hand: Hand::Right,
            }),
            "08 03 0403 01",
        ),
        (
            ClientControl::World { module: [0x5a; 32] },
            "09 5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a",
        ),
        (scripts(script::Request::State(state())), "0a 01 ac02 05 03 010203"),
        (
            scripts(script::Request::Own(Owner {
                object: 300,
                player: PlayerId(0x0102),
            })),
            "0a 02 ac02 0201",
        ),
        (
            scripts(script::Request::Call {
                of: SCRIPT,
                to: To::Others,
                name: "Go".into(),
            }),
            "0a 03 ac02 05 01 02 476f",
        ),
        (
            scripts(script::Request::Call {
                of: SCRIPT,
                to: To::Owner,
                name: "Go".into(),
            }),
            "0a 03 ac02 05 02 02 476f",
        ),
    ]
}

fn scripts(request: script::Request) -> ClientControl {
    ClientControl::Script { request }
}

const SCRIPT: Script = Script { object: 300, script: 5 };

fn state() -> State {
    State {
        of: SCRIPT,
        bytes: vec![1, 2, 3],
    }
}

fn grabs(request: grab::Request) -> ClientControl {
    ClientControl::Grab { request }
}

const HOLD: Hold = Hold {
    on: PlayerId(0x0304),
    chain: 0x0506,
    bone: 0x0708,
};

const THING: ThingId = ThingId(0x0102);
const PLACE: Place = Place {
    pos: [1, -2, 0x0102_0304],
    rot: 0x0a0b_0c0d,
};

const ADJUST: Adjust = Adjust {
    shift: [1, -2, 3],
    turn: [-4, 5, -128],
    size: 127,
};

fn grip(hand: Hand) -> Grip {
    let offset = Goal {
        pos: Point([1, -2, 300]),
        rot: 0x0a0b_0c0d,
    };
    Grip { hand, offset }
}

fn asks(request: Request) -> ClientControl {
    ClientControl::Thing { request }
}

/// A thing of player 5 in each of the states there are.
fn things() -> Vec<Thing> {
    let held = |hand, waits| Spot::Held {
        by: PlayerId(6),
        grip: grip(hand),
        waits,
    };
    let spots = [
        Spot::Lying(PLACE),
        held(Hand::Left, None),
        held(Hand::Right, Some(PlayerId(7))),
        Spot::Worn {
            by: PlayerId(6),
            part: Part::Head,
            adjust: ADJUST,
        },
    ];
    let thing = |spot| Thing {
        id: THING,
        item: 3,
        owner: PlayerId(5),
        spot,
    };
    spots.map(thing).into()
}

fn server_controls() -> Vec<(ServerControl, &'static str)> {
    vec![
        (ServerControl::Welcome { version: 1 }, "01 0100"),
        (
            ServerControl::Joined {
                instance: InstanceId(7),
                you: PlayerId(0x0203),
            },
            "02 0700000000000000 0302",
        ),
        (
            ServerControl::PlayerJoined {
                player: PlayerId(5),
                who: WHO,
                avatar: None,
                pose: None,
            },
            "03 0500 55555555555555555555555555555555 00",
        ),
        (
            ServerControl::PlayerJoined {
                player: PlayerId(5),
                who: WHO,
                avatar: Some(AVATAR),
                pose: Some((0x0a0b_0c0d, heading(5).into())),
            },
            "03 0500 55555555555555555555555555555555 03 a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5 0d0c0b0a 0500 00 02 0000 3412",
        ),
        (
            ServerControl::Avatar {
                player: PlayerId(5),
                avatar: AVATAR,
            },
            "06 0500 a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5",
        ),
        (ServerControl::PlayerLeft { player: PlayerId(5) }, "04 0500"),
        (
            ServerControl::Refused {
                reason: Refusal::Version { oldest: 1, newest: 2 },
            },
            "05 01 0100 0200",
        ),
        (
            ServerControl::Refused {
                reason: Refusal::NoInstance,
            },
            "05 02",
        ),
        (ServerControl::Refused { reason: Refusal::Full }, "05 03"),
        (
            ServerControl::Refused {
                reason: Refusal::Denied,
            },
            "05 04",
        ),
        (
            ServerControl::Refused {
                reason: Refusal::Protocol,
            },
            "05 05",
        ),
        (
            ServerControl::Refused {
                reason: Refusal::Closed,
            },
            "05 06",
        ),
        (ServerControl::Refused { reason: Refusal::Token }, "05 07"),
        (
            ServerControl::Refused {
                reason: Refusal::Elsewhere,
            },
            "05 08",
        ),
        (
            ServerControl::Pong {
                time: 0x0102_0304_0506_0708,
                server: 0x10,
            },
            "07 0807060504030201 1000000000000000",
        ),
        (
            ServerControl::Items {
                host: true,
                items: vec![Item {
                    package: [0xa5; 32],
                    name: "Tüte".into(),
                }],
            },
            "08 01 01 a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5 05 54c3bc7465",
        ),
        (
            ServerControl::Things { things: things() },
            "09 04 0201 03 0500 01 01000000feffffff04030201 0d0c0b0a \
             0201 03 0500 02 0600 00 0100feff2c01 0d0c0b0a 00 \
             0201 03 0500 02 0600 01 0100feff2c01 0d0c0b0a 01 0700 \
             0201 03 0500 03 0600 01 01fe03 fc0580 7f",
        ),
        (
            ServerControl::ThingsGone {
                things: vec![THING, ThingId(2)],
            },
            "0a 02 0201 0200",
        ),
        (ServerControl::Muted { muted: true }, "0b 01"),
        (ServerControl::Muted { muted: false }, "0b 00"),
        (
            ServerControl::Dressing {
                who: PlayerId(0x0304),
                asks: true,
                lets: false,
                may: true,
            },
            "0c 0403 01 00 01",
        ),
        (
            ServerControl::Grabbed {
                by: PlayerId(0x0102),
                hand: Hand::Right,
                hold: HOLD,
            },
            "0d 0201 01 0403 0605 0807",
        ),
        (
            ServerControl::LetGo {
                by: PlayerId(0x0102),
                hand: Hand::Left,
                pose: true,
            },
            "0e 0201 00 01",
        ),
        (
            ServerControl::World {
                shared: true,
                master: PlayerId(0x0102),
            },
            "0f 01 0201",
        ),
        (
            ServerControl::Owners {
                owners: vec![Owner {
                    object: 300,
                    player: SOMEBODY,
                }],
            },
            "10 01 ac02 ffff",
        ),
        (
            ServerControl::States { states: vec![state()] },
            "11 01 ac02 05 03 010203",
        ),
        (
            ServerControl::Called {
                of: SCRIPT,
                name: "Go".into(),
            },
            "12 ac02 05 02 476f",
        ),
    ]
}

/// A full update holding only a heading: the smallest pose update.
fn heading(seq: u16) -> Update {
    let mut u = Update {
        seq,
        back: 0,
        changed: 1 << 1,
        pose: Pose::default(),
    };
    u.pose.heading = 0x1234;
    u
}

/// An update against the one before it, holding only the eyes.
fn eyes(seq: u16) -> Update {
    let mut u = Update {
        seq,
        back: 1,
        changed: 1 << 15,
        pose: Pose::default(),
    };
    u.pose.eyes = Some(Eyes {
        look: [10, -10],
        closed: 255,
    });
    u
}

/// A full update with every field present and every byte its own value.
fn whole(seq: u16) -> Update {
    let point = |i: i16| Point([i, -i, i * 100]);
    let fingers = |from: i8| Some(std::array::from_fn(|i| from + i as i8));
    let pose = Pose {
        root: [1, -2, 0x0102_0304],
        heading: 0x1234,
        goals: std::array::from_fn(|i| {
            Some(Goal {
                pos: point(i as i16 + 1),
                rot: 0x0a0b_0c00 + i as u32,
            })
        }),
        bends: std::array::from_fn(|i| Some(point(i as i16 + 11))),
        look: -3,
        aside: -7,
        fingers: [fingers(20), fingers(-100)],
        eyes: Some(Eyes {
            look: [4, -5],
            closed: 6,
        }),
        platform: Platform {
            gestures: [1, 2],
            gesture_weights: [3, 4],
            velocity: [5, -6, 7],
            angular_y: -8,
            upright: 9,
            eye_height: 1600,
            tracking: 10,
            viseme: 11,
            voice: 12,
            flags: Platform::GROUNDED | Platform::SCALE_MODIFIED,
        },
        params: vec![0xc1, 0xc2],
    };
    Update::new(seq, &pose, None)
}

fn client_datagrams() -> Vec<(ClientDatagram, &'static str)> {
    vec![
        (
            ClientDatagram::Pose {
                time: 0x0a0b_0c0d,
                update: heading(5).into(),
            },
            "01 0d0c0b0a 0500 00 02 0000 3412",
        ),
        (
            ClientDatagram::Pose {
                time: 0x0a0b_0c0d,
                update: eyes(5).into(),
            },
            "01 0d0c0b0a 0500 01 808002 0020 0af6ff",
        ),
        (
            ClientDatagram::Pose {
                time: 0x0a0b_0c0d,
                update: whole(5).into(),
            },
            WHOLE,
        ),
        (
            ClientDatagram::Ack {
                acks: vec![(PlayerId(1), 7), (PlayerId(2), 0x0102)],
            },
            "02 02 0100 0700 0200 0201",
        ),
        (
            ClientDatagram::Voice {
                seq: 0x0102,
                time: 0x0a0b_0c0d,
                frame: vec![0x78, 1, 2],
            },
            "03 0201 0d0c0b0a 03 780102",
        ),
    ]
}

fn server_datagrams() -> Vec<(ServerDatagram, &'static str)> {
    vec![
        (
            ServerDatagram::Pose {
                player: PlayerId(1),
                time: 0x0a0b_0c0d,
                update: heading(5).into(),
            },
            "01 0100 0d0c0b0a 0500 00 02 0000 3412",
        ),
        (ServerDatagram::Ack { seq: 9 }, "02 0900"),
        (
            ServerDatagram::Voice {
                player: PlayerId(1),
                seq: 0x0102,
                time: 0x0a0b_0c0d,
                frame: vec![0x78, 1, 2],
            },
            "03 0100 0201 0d0c0b0a 03 780102",
        ),
    ]
}

fn check<M: Message + PartialEq + std::fmt::Debug>(cases: Vec<(M, &str)>) {
    for (m, bytes) in cases {
        let encoded = m.encode();
        assert_eq!(encoded, hex(bytes), "{m:?}");
        assert_eq!(M::decode(&encoded).as_ref(), Ok(&m));
    }
}

/// The two halves of a key's use: whoever has it is the player, whom the others know by a hash that doesn't tell it.
#[test]
fn a_seat_key_is_kept_from_the_others() {
    assert_eq!(KEY.identity().0[..], blake3::hash(&KEY.0).as_bytes()[..16]);
    assert_ne!(KEY.identity(), SeatKey([0x5b; 16]).identity());
    assert_eq!(format!("{KEY:?}"), "SeatKey(..)");
}

#[test]
fn golden_bytes_round_trip() {
    check(client_controls());
    check(server_controls());
    check(client_datagrams());
    check(server_datagrams());
}

/// The bytes of [`whole`] in a client's pose.
const WHOLE: &str = "01 0d0c0b0a 0500 00 ffff3f ff3f 01000000feffffff04030201 3412 0100ffff6400000c0b0a 0200feffc800010c0b0a \
    0300fdff2c01020c0b0a 0400fcff9001030c0b0a 0500fbfff401040c0b0a 0600faff5802050c0b0a 0700f9ffbc02060c0b0a \
    0b00f5ff4c040c00f4ffb0040d00f3ff14050e00f2ff7805 1415161718191a1b1c1d1e1f2021222324252627 \
    9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeaf 04fb06 fdff 010203040500faff0700f8ff0940060a0b0c41 02c1c2 f9ff";

/// Every version's wire, as [`wire`] sums it up. **A line that has been pushed is never edited:** other people run that
/// version. When this test fails, raise `VERSION` in `src/lib.rs` and add a line.
const WIRE: &[(u16, u64)] = &[
    (2, 0xa7eb_3ac9_e713_b213),
    (3, 0x36c6_0017_40a2_bdd6),
    (4, 0x2320_5676_9487_66e7),
    (5, 0x8476_cd05_3edd_6ea6),
    (6, 0x77a3_0529_6f3a_2487),
    (7, 0xb047_331c_d297_4dc3),
    (8, 0x9e5b_dfab_672c_f79e),
    (9, 0xecca_3252_f09b_338f),
    (10, 0x5a78_dc35_76e3_a4e9),
    (11, 0x42e1_9fde_f51a_e31b),
];

/// FNV-1a over all that has to be equal for two builds to understand each other: the bytes of every message above, the tags
/// that exist, the bounds, and what the pose's numbers mean.
fn wire() -> u64 {
    fn messages<M: Message>(cases: Vec<(M, &str)>) -> Vec<u8> {
        cases.iter().flat_map(|(m, _)| frame::encode(m)).collect()
    }
    // A message without a golden case still shows here.
    fn tags<M: Message>(before: &[u8]) -> Vec<u8> {
        let known = |tag: &u8| {
            let read = M::decode(&[before, &[*tag]].concat());
            !matches!(read, Err(Error::UnknownTag { .. }))
        };
        (0..=u8::MAX).filter(known).chain([0]).collect()
    }
    let steps = [
        pose::POSITION_STEP,
        pose::ROOT_STEP,
        pose::VELOCITY_STEP,
        pose::ANGULAR_STEP,
        pose::GAZE_STEP,
        Adjust::SHIFT,
        Adjust::TURN,
    ];
    let bounds = [
        MAX_FRAME,
        MAX_BUILD,
        MAX_ACKS,
        MAX_VOICE,
        MAX_PARAMS,
        pose::FINGERS,
        MAX_ITEMS,
        MAX_ITEM_NAME,
        MAX_THINGS,
        MAX_STATE,
        MAX_NAME,
        MAX_OWNERS,
        MAX_STATES,
        MAX_STATES_BYTES,
    ];
    let turned = pose::rotation::encode([0.5, -0.5, 0.5, 0.5]);
    let all = [
        civbb_protocol::ALPN.to_vec(),
        messages(client_controls()),
        messages(server_controls()),
        messages(client_datagrams()),
        messages(server_datagrams()),
        tags::<ClientControl>(&[]),
        tags::<ClientControl>(&[7]),
        tags::<ClientControl>(&[8]),
        tags::<ClientControl>(&[10]),
        tags::<ServerControl>(&[]),
        tags::<ServerControl>(&[5]),
        tags::<ClientDatagram>(&[]),
        tags::<ServerDatagram>(&[]),
        steps.iter().flat_map(|s| s.to_le_bytes()).collect(),
        bounds.iter().flat_map(|&b| (b as u64).to_le_bytes()).collect(),
        pose::ALL.to_le_bytes().to_vec(),
        turned.to_le_bytes().to_vec(),
    ];
    all.iter().flatten().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
fn another_wire_is_another_version() {
    assert!(WIRE.is_sorted_by_key(|&(version, _)| version));
    let now = wire();
    assert_eq!(
        WIRE.last(),
        Some(&(VERSION, now)),
        "the wire is not the one version {VERSION} was given: raise VERSION and add its line, hash {now:#018x} (ADR 0181)"
    );
}

/// The first exchange of any two versions there will ever be: never change these bytes (`ClientControl::Hello`).
#[test]
fn the_hello_and_its_refusal_are_frozen() {
    assert_eq!(civbb_protocol::ALPN, b"civbb");
    let hello = ClientControl::Hello {
        version: 0x0102,
        build: "dev".into(),
    };
    assert_eq!(frame::encode(&hello), hex("07 01 0201 03 646576"));
    let refused = ServerControl::Refused {
        reason: Refusal::Version {
            oldest: 0x0102,
            newest: 0x0304,
        },
    };
    assert_eq!(frame::encode(&refused), hex("06 05 01 0201 0403"));
}

#[test]
fn who_is_too_old_is_told_to_update() {
    let told = |oldest, newest| Refusal::Version { oldest, newest }.to_string();
    assert!(told(VERSION + 1, VERSION + 2).starts_with("please update CIVBB"));
    assert!(told(1, VERSION - 1).contains("its host has to update"));
}

#[test]
fn bounds_are_refused_before_reading() {
    // A build one byte over the limit, acks and parameters one over, a length stated far past the input.
    let mut hello = hex("01 0100");
    hello.push(MAX_BUILD as u8 + 1);
    hello.extend(vec![b'a'; MAX_BUILD + 1]);
    assert!(matches!(
        ClientControl::decode(&hello),
        Err(Error::TooLong { what: "build", .. })
    ));
    assert_eq!((MAX_ACKS, MAX_PARAMS), (256, 128));
    let acks = ClientDatagram::decode(&hex("02 8102"));
    assert!(matches!(
        acks,
        Err(Error::TooLong {
            what: "acks",
            len: 257,
            ..
        })
    ));
    // Things and items one over their limits; a name one byte too long.
    for tag in ["08 00 41", "09 41", "0a 41"] {
        let list = ServerControl::decode(&hex(tag));
        assert!(matches!(list, Err(Error::TooLong { len: 65, .. })), "{list:?}");
    }
    let named = |n: usize| [&hex("08 00 01")[..], &[7; 32], &[n as u8], &vec![b'a'; n]].concat();
    assert!(ServerControl::decode(&named(MAX_ITEM_NAME)).is_ok());
    let name = ServerControl::decode(&named(MAX_ITEM_NAME + 1));
    assert!(
        matches!(name, Err(Error::TooLong { what: "item name", .. })),
        "{name:?}"
    );
    // Owners and states one over their limits; states each within theirs and too long together.
    for (tag, len) in [("10 8110", 2049), ("11 8102", 257)] {
        let list = ServerControl::decode(&hex(tag));
        assert!(
            matches!(list, Err(Error::TooLong { len: l, .. }) if l == len),
            "{list:?}"
        );
    }
    let long = |n: usize| [&[1, 1][..], &[(n & 0x7f) as u8 | 0x80, (n >> 7) as u8], &vec![7; n]].concat();
    let states = |list: &[usize]| {
        let list: Vec<u8> = list.iter().flat_map(|&n| long(n)).collect();
        ServerControl::decode(&[&hex("11 02")[..], &list].concat())
    };
    assert!(states(&[MAX_STATE, MAX_STATES_BYTES - MAX_STATE - 24]).is_ok());
    for list in [[MAX_STATE + 1, 200], [MAX_STATE, MAX_STATES_BYTES - MAX_STATE - 23]] {
        assert!(matches!(states(&list), Err(Error::TooLong { .. })), "{list:?}");
    }
    // Voice: 161 bytes are too many, none too few.
    let voice = |frame: Vec<u8>| ClientDatagram::decode(&[&hex("03 0000 00000000")[..], &frame].concat());
    assert_eq!(
        voice([&hex("a101")[..], &[7; MAX_VOICE + 1]].concat()),
        Err(Error::TooLong {
            what: "voice frame",
            len: 161,
            max: MAX_VOICE
        })
    );
    assert!(voice([&hex("a001")[..], &[7; MAX_VOICE]].concat()).is_ok());
    assert_eq!(voice(vec![0]), Err(Error::Invalid("voice frame")));
    // A full update of only parameters (field bit 18), stating 129 bytes.
    let params = ClientDatagram::decode(&hex("01 00000000 0000 00 808010 0000 8101"));
    assert!(matches!(
        params,
        Err(Error::TooLong {
            what: "params",
            len: 129,
            ..
        })
    ));
    assert_eq!(
        ClientDatagram::decode(&hex("02 05 0100")),
        Err(Error::Truncated("ack seq"))
    );
    assert_eq!(
        ClientDatagram::decode(&hex("01 00000000 0500 00 02 0000 34")),
        Err(Error::Truncated("pose heading"))
    );
}

#[test]
fn non_canonical_and_unknown_bytes_fail() {
    // A two-byte form of a one-byte count, a varint past 32 bits, field bits outside the pose, a present field
    // not marked changed, an unknown tag, trailing bytes, bad UTF-8.
    assert_eq!(ClientDatagram::decode(&hex("02 8200")), Err(Error::Varint("acks")));
    assert_eq!(
        ClientDatagram::decode(&hex("02 ffffffff1f")),
        Err(Error::Varint("acks"))
    );
    assert_eq!(
        ClientDatagram::decode(&hex("01 00000000 0000 00 808040 0000")),
        Err(Error::Invalid("pose field bits"))
    );
    assert_eq!(
        ClientDatagram::decode(&hex("01 00000000 0000 00 00 0100")),
        Err(Error::Invalid("pose field bits"))
    );
    assert_eq!(
        ClientControl::decode(&hex("ff")),
        Err(Error::UnknownTag {
            what: "client control",
            tag: 0xff
        })
    );
    // Things: a third hand, a flag that is neither yes nor no, a spot and parts there are not.
    assert_eq!(
        ClientControl::decode(&hex("07 02 0201 02 0100feff2c01 0d0c0b0a")),
        Err(Error::Invalid("hand"))
    );
    assert_eq!(ServerControl::decode(&hex("08 02 00")), Err(Error::Invalid("host")));
    assert_eq!(ServerControl::decode(&hex("0b 02")), Err(Error::Invalid("muted")));
    assert_eq!(ClientControl::decode(&hex("07 08 0403 02")), Err(Error::Invalid("may")));
    for (flags, what) in [("02 00 00", "asks"), ("00 02 00", "lets"), ("00 00 02", "may")] {
        let bytes = [hex("0c 0403"), hex(flags)].concat();
        assert_eq!(ServerControl::decode(&bytes), Err(Error::Invalid(what)));
    }
    assert_eq!(
        ClientControl::decode(&hex("07 09 0201 0403 07")),
        Err(Error::UnknownTag { what: "part", tag: 7 })
    );
    assert_eq!(
        ServerControl::decode(&hex("09 01 0201 03 0500 04")),
        Err(Error::UnknownTag { what: "spot", tag: 4 })
    );
    for tag in [0, 7] {
        assert_eq!(
            ClientControl::decode(&[&hex("07 06 0201")[..], &[tag], &[0; 7]].concat()),
            Err(Error::UnknownTag { what: "part", tag })
        );
    }
    assert_eq!(
        ServerControl::decode(&hex("05 09")),
        Err(Error::UnknownTag {
            what: "refusal",
            tag: 9
        })
    );
    assert_eq!(ClientControl::decode(&hex("03 00")), Err(Error::Trailing(1)));
    assert_eq!(
        ServerControl::decode(&hex("03 0500 55555555555555555555555555555555 04")),
        Err(Error::Invalid("player joined flags"))
    );
    assert_eq!(
        ClientControl::decode(&hex("01 0100 02 c328")),
        Err(Error::Utf8("build"))
    );
    assert_eq!(ClientControl::decode(&[]), Err(Error::Truncated("client control")));
}

#[test]
fn frames_wait_for_their_bytes_and_refuse_long_lengths() {
    let a = frame::encode(&ClientControl::Hello {
        version: 1,
        build: "dev".into(),
    });
    let b = frame::encode(&ClientControl::Leave);
    let stream = [a.clone(), b.clone()].concat();
    for cut in 0..a.len() {
        assert_eq!(frame::decode::<ClientControl>(&stream[..cut]), Ok(None), "cut at {cut}");
    }
    let (first, used) = frame::decode::<ClientControl>(&stream)
        .expect("valid")
        .expect("complete");
    assert_eq!(
        (first, used),
        (
            ClientControl::Hello {
                version: 1,
                build: "dev".into()
            },
            a.len()
        )
    );
    assert_eq!(
        frame::decode::<ClientControl>(&stream[used..]),
        Ok(Some((ClientControl::Leave, b.len())))
    );
    // One byte over the limit fails on the prefix alone, before any body arrives.
    let mut long = Vec::new();
    civbb_protocol::wire::put_varint(&mut long, MAX_FRAME as u32 + 1);
    assert!(matches!(
        frame::decode::<ClientControl>(&long),
        Err(Error::TooLong { what: "frame", .. })
    ));
    assert!(matches!(
        frame::decode::<ClientControl>(&hex("ffffffffff")),
        Err(Error::Varint("frame"))
    ));
}

/// The fullest lists there are fit a frame, so that a node needs no more than one for each.
#[test]
fn the_fullest_lists_fit_frames() {
    let item = Item {
        package: [7; 32],
        name: "x".repeat(MAX_ITEM_NAME),
    };
    let items = vec![item; MAX_ITEMS];
    let all = [
        ServerControl::Items { host: true, items },
        ServerControl::Things {
            things: vec![things()[2]; MAX_THINGS],
        },
        ServerControl::ThingsGone {
            things: vec![THING; MAX_THINGS],
        },
        ServerControl::Owners {
            owners: vec![
                Owner {
                    object: u32::MAX,
                    player: SOMEBODY
                };
                MAX_OWNERS
            ],
        },
        ServerControl::States {
            states: [MAX_STATE, MAX_STATES_BYTES - MAX_STATE - 24]
                .map(|n| State {
                    of: Script {
                        object: u32::MAX,
                        script: u32::MAX,
                    },
                    bytes: vec![7; n],
                })
                .to_vec(),
        },
    ];
    for m in all {
        let bytes = frame::encode(&m);
        let read = frame::decode(&bytes);
        assert_eq!(read, Ok(Some((m, bytes.len()))));
    }
}

#[test]
fn versions_outside_the_range_are_refused() {
    assert_eq!(negotiate(VERSION), Ok(VERSION));
    let refusal = Refusal::Version {
        oldest: civbb_protocol::OLDEST,
        newest: VERSION,
    };
    assert_eq!(negotiate(0), Err(refusal));
    assert_eq!(negotiate(VERSION - 1), Err(refusal));
    assert_eq!(negotiate(VERSION + 1), Err(refusal));
}

/// Truncates and flips bits of every golden message thousands of times (LESSONS-parsers.md: finds panics in
/// seconds without cargo-fuzz). Whatever decodes must re-encode to exactly the input.
#[test]
fn mutated_bytes_never_panic_and_decode_canonically() {
    fn mutate<M: Message + std::fmt::Debug>(seeds: Vec<Vec<u8>>) {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for seed in &seeds {
            for _ in 0..2000 {
                let mut b = seed.clone();
                for _ in 0..1 + next() % 3 {
                    match next() % 3 {
                        0 if !b.is_empty() => {
                            let i = next() as usize % b.len();
                            b[i] ^= 1 << (next() % 8);
                        }
                        1 if !b.is_empty() => b.truncate(next() as usize % b.len()),
                        _ => b.push(next() as u8),
                    }
                }
                if let Ok(m) = M::decode(&b) {
                    assert_eq!(m.encode(), b, "{m:?} re-encodes differently");
                }
                let _ = frame::decode::<M>(&b);
            }
        }
    }
    mutate::<ClientControl>(client_controls().iter().map(|(m, _)| m.encode()).collect());
    mutate::<ServerControl>(server_controls().iter().map(|(m, _)| m.encode()).collect());
    mutate::<ClientDatagram>(client_datagrams().iter().map(|(m, _)| m.encode()).collect());
    mutate::<ServerDatagram>(server_datagrams().iter().map(|(m, _)| m.encode()).collect());
}
