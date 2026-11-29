//! Pins the wire bytes of every message (a change is a deliberate test update and a version question) and checks
//! that decoding hostile bytes fails cleanly and that whatever decodes re-encodes to the same bytes.

use civbb_protocol::frame::{self, MAX_FRAME};
use civbb_protocol::message::{MAX_BUILD, MAX_POSE};
use civbb_protocol::{
    ClientControl, ClientDatagram, Error, InstanceId, Message, PlayerId, Refusal, ServerControl, ServerDatagram,
    negotiate,
};

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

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
        (ServerControl::PlayerJoined { player: PlayerId(5) }, "03 0500"),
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
    ]
}

fn client_datagrams() -> Vec<(ClientDatagram, &'static str)> {
    vec![(ClientDatagram::Pose { data: vec![0xaa, 0xbb] }, "01 02 aabb")]
}

fn server_datagrams() -> Vec<(ServerDatagram, &'static str)> {
    vec![(
        ServerDatagram::Pose {
            player: PlayerId(1),
            data: vec![0xaa; 200],
        },
        "",
    )]
}

fn check<M: Message + PartialEq + std::fmt::Debug>(cases: Vec<(M, &str)>) {
    for (m, bytes) in cases {
        let encoded = m.encode();
        if !bytes.is_empty() {
            assert_eq!(encoded, hex(bytes), "{m:?}");
        }
        assert_eq!(M::decode(&encoded).as_ref(), Ok(&m));
    }
}

#[test]
fn golden_bytes_round_trip() {
    check(client_controls());
    check(server_controls());
    check(client_datagrams());
    check(server_datagrams());
    // A 200-byte pose takes a two-byte length.
    let long = ServerDatagram::Pose {
        player: PlayerId(1),
        data: vec![0xaa; 200],
    }
    .encode();
    assert_eq!(&long[..5], &hex("01 0100 c801")[..]);
}

#[test]
fn bounds_are_refused_before_reading() {
    // A build one byte over the limit, a pose one over, a length stated far past the input.
    let mut hello = hex("01 0100");
    hello.push(MAX_BUILD as u8 + 1);
    hello.extend(vec![b'a'; MAX_BUILD + 1]);
    assert!(matches!(
        ClientControl::decode(&hello),
        Err(Error::TooLong { what: "build", .. })
    ));
    let mut pose = vec![1];
    pose.extend(hex("8108")); // 1025
    assert_eq!(MAX_POSE, 1024);
    assert!(matches!(
        ClientDatagram::decode(&pose),
        Err(Error::TooLong {
            what: "pose",
            len: 1025,
            ..
        })
    ));
    assert!(matches!(
        ClientDatagram::decode(&hex("01 ffffffff0f")),
        Err(Error::TooLong { .. })
    ));
    assert_eq!(
        ClientDatagram::decode(&hex("01 05 aabb")),
        Err(Error::Truncated("pose"))
    );
}

#[test]
fn non_canonical_and_unknown_bytes_fail() {
    // A two-byte form of a one-byte length, a varint past 32 bits, an unknown tag, trailing bytes, bad UTF-8.
    assert_eq!(ClientDatagram::decode(&hex("01 8200 aabb")), Err(Error::Varint("pose")));
    assert_eq!(
        ClientDatagram::decode(&hex("01 ffffffff1f")),
        Err(Error::Varint("pose"))
    );
    assert_eq!(
        ClientControl::decode(&hex("09")),
        Err(Error::UnknownTag {
            what: "client control",
            tag: 9
        })
    );
    assert_eq!(
        ServerControl::decode(&hex("05 06")),
        Err(Error::UnknownTag {
            what: "refusal",
            tag: 6
        })
    );
    assert_eq!(ClientControl::decode(&hex("03 00")), Err(Error::Trailing(1)));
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
