//! A node that lies (#249): whatever it announces or says the time is, the client ends the connection and keeps running.

use std::time::{Duration, Instant};

use civbb_client::net::{Connect, Event, Link};
use civbb_protocol::thing::{Place, Spot, Thing, ThingId};
use civbb_protocol::{ClientControl, Identity, InstanceId, PlayerId, ServerControl, frame};

/// What the lying node does: its clock at each ping, and whether it announces every player, or every thing, that there can be.
#[derive(Clone, Copy)]
struct Lies {
    clock: fn(usize) -> u64,
    crowd: bool,
    hoard: bool,
}

/// Connects to a node telling `lies`; returns what the client heard, up to the end of the connection.
fn hear(lies: Lies) -> Vec<Event> {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let _guard = rt.enter();
    let (certificate, config) = civbb_node::dev::server_config(None).expect("a certificate");
    let endpoint = quinn::Endpoint::server(config, "127.0.0.1:0".parse().expect("address")).expect("a socket");
    let addr = endpoint.local_addr().expect("bound");
    rt.spawn(async move {
        let conn = endpoint.accept().await.expect("a client").await.expect("connected");
        let (mut send, mut recv) = conn.accept_bi().await.expect("the control stream");
        let (mut buf, mut pings) = (Vec::new(), 0);
        let mut chunk = [0; 1024];
        while let Ok(Some(n)) = recv.read(&mut chunk).await {
            buf.extend_from_slice(&chunk[..n]);
            while let Some((m, used)) = frame::decode::<ClientControl>(&buf).expect("honest clients") {
                buf.drain(..used);
                let answer = match m {
                    ClientControl::Hello { version, .. } => ServerControl::Welcome { version },
                    ClientControl::Ping { time } => {
                        pings += 1;
                        let server = (lies.clock)(pings);
                        ServerControl::Pong { time, server }
                    }
                    ClientControl::Join { instance, .. } => ServerControl::Joined {
                        instance,
                        you: PlayerId(0),
                    },
                    _ => continue,
                };
                let joined = matches!(answer, ServerControl::Joined { .. });
                let mut bytes = frame::encode(&answer);
                if joined && lies.crowd {
                    for player in (1..=u16::MAX).map(PlayerId) {
                        bytes.extend(frame::encode(&ServerControl::PlayerJoined {
                            player,
                            who: Identity::default(),
                            avatar: None,
                            pose: None,
                        }));
                    }
                }
                if joined && lies.hoard {
                    for id in (0..=u16::MAX).map(ThingId) {
                        let thing = Thing {
                            id,
                            item: u8::MAX,
                            owner: PlayerId(1),
                            spot: Spot::Lying(Place { pos: [0; 3], rot: 0 }),
                        };
                        bytes.extend(frame::encode(&ServerControl::Things { things: vec![thing] }));
                    }
                }
                // Fails once the client has had enough.
                let _ = send.write_all(&bytes).await;
            }
        }
        // The client is gone.
        drop(endpoint);
    });
    let mut link = Link::connect(Connect {
        addr,
        certificate: certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    })
    .expect("network thread");
    let (start, mut events) = (Instant::now(), Vec::new());
    while !matches!(events.last(), Some(Event::Ended(_))) {
        assert!(start.elapsed() < Duration::from_secs(10), "{} events", events.len());
        match link.poll() {
            Some(e) => events.push(e),
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    events
}

#[test]
fn a_node_that_announces_everyone_there_can_be_ends_the_connection() {
    let events = hear(Lies {
        clock: |_| 0,
        crowd: true,
        hoard: false,
    });
    let players = events
        .iter()
        .filter(|e| matches!(e, Event::PlayerJoined { .. }))
        .count();
    assert_eq!(players, 512);
    assert_eq!(
        events.last(),
        Some(&Event::Ended("the node announced too many players".into()))
    );
}

#[test]
fn a_node_that_announces_things_without_end_ends_the_connection() {
    let events = hear(Lies {
        clock: |_| 0,
        crowd: false,
        hoard: true,
    });
    let things = events.iter().filter(|e| matches!(e, Event::Things(_))).count();
    assert!((64..=128).contains(&things), "{things}");
    assert_eq!(
        events.last(),
        Some(&Event::Ended("the node announced too many things".into()))
    );
}

#[test]
fn a_node_whose_clock_cannot_be_ends_the_connection() {
    let ended = Some(Event::Ended("the node sent an impossible time".into()));
    // Before the join, and after it.
    for (clock, joins) in [
        ((|_| 1 << 63) as fn(usize) -> u64, false),
        (|n| if n < 2 { 0 } else { u64::MAX }, true),
    ] {
        let events = hear(Lies {
            clock,
            crowd: false,
            hoard: false,
        });
        assert_eq!(events.last(), ended.as_ref());
        assert_eq!(events.contains(&Event::Joined { you: PlayerId(0) }), joins);
    }
}
