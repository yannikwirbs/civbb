//! Pins the wire bytes of every message (a change is a deliberate test update and a version question) and checks
//! that decoding hostile bytes fails cleanly and that whatever decodes re-encodes to the same bytes.

use civbb_protocol::frame::{self, MAX_FRAME};
use civbb_protocol::message::{MAX_ACKS, MAX_BUILD, MAX_VOICE};
use civbb_protocol::pose::{Eyes, MAX_PARAMS, Pose, Update};
use civbb_protocol::{
    AvatarId, ClientControl, ClientDatagram, Error, InstanceId, Message, PlayerId, Refusal, ServerControl,
    ServerDatagram, negotiate,
};

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

const AVATAR: AvatarId = AvatarId([0xa5; 32]);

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
            },
            "02 0807060504030201",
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
    ]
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
                avatar: None,
                pose: None,
            },
            "03 0500 00",
        ),
        (
            ServerControl::PlayerJoined {
                player: PlayerId(5),
                avatar: Some(AVATAR),
                pose: Some((0x0a0b_0c0d, heading(5).into())),
            },
            "03 0500 03 a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5 0d0c0b0a 0500 00 02 0000 3412",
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
        (
            ServerControl::Pong {
                time: 0x0102_0304_0506_0708,
                server: 0x10,
            },
            "07 0807060504030201 1000000000000000",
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

#[test]
fn golden_bytes_round_trip() {
    check(client_controls());
    check(server_controls());
    check(client_datagrams());
    check(server_datagrams());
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
    // A full update of only parameters (field bit 18), stating 129 bytes.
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
        ClientDatagram::decode(&hex("01 00000000 0000 00 808020 0000")),
        Err(Error::Invalid("pose field bits"))
    );
    assert_eq!(
        ClientDatagram::decode(&hex("01 00000000 0000 00 00 0100")),
        Err(Error::Invalid("pose field bits"))
    );
    assert_eq!(
        ClientControl::decode(&hex("09")),
        Err(Error::UnknownTag {
            what: "client control",
            tag: 9
        })
    );
    assert_eq!(
        ServerControl::decode(&hex("05 07")),
        Err(Error::UnknownTag {
            what: "refusal",
            tag: 7
        })
    );
    assert_eq!(ClientControl::decode(&hex("03 00")), Err(Error::Trailing(1)));
    assert_eq!(
        ServerControl::decode(&hex("03 0500 04")),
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

#[test]
fn versions_outside_the_range_are_refused() {
    assert_eq!(negotiate(civbb_protocol::VERSION), Ok(civbb_protocol::VERSION));
    let refusal = Refusal::Version {
        oldest: civbb_protocol::OLDEST,
        newest: civbb_protocol::VERSION,
    };
    assert_eq!(negotiate(0), Err(refusal));
    assert_eq!(negotiate(civbb_protocol::VERSION + 1), Err(refusal));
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
