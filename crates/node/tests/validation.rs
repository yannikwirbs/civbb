//! The node drops what ADR 0146 doesn't accept (#186): oversized, malformed, too fast, spoofed, out-of-range and
//! too far messages are counted by reason and never forwarded, valid traffic passes, repeated violations end the
//! connection and avatar changes over the rate wait with the newest winning. Flying is dropped where the node forbids
//! it (ADR 0147, #159), while walking up a slope and jumping pass.

use crate::client;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use civbb_node::{Clock, Config, Dropped, Node, dev};
use civbb_protocol::message::MAX_ACKS;
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::script::UNSHARED_MODULE;
use civbb_protocol::{
    AvatarId, ClientControl, ClientDatagram, InstanceId, Message, PlayerId, Refusal, ServerControl, ServerDatagram,
    VERSION, frame,
};
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(5);

/// A joined test client.
struct Client {
    conn: quinn::Connection,
    send: quinn::SendStream,
    recv: quinn::RecvStream,
    buf: Vec<u8>,
    you: PlayerId,
    clock: Clock,
}

impl Client {
    async fn join(node: &Node) -> Client {
        client::prioritise();
        let mut endpoint = quinn::Endpoint::client("127.0.0.1:0".parse().expect("address")).expect("endpoint");
        endpoint.set_default_client_config(dev::client_config(node.certificate.clone()).expect("client config"));
        let conn = endpoint
            .connect(node.addr, dev::SERVER_NAME)
            .expect("connect")
            .await
            .expect("handshake");
        let (send, recv) = conn.open_bi().await.expect("control stream");
        let mut c = Client {
            conn,
            send,
            recv,
            buf: Vec::new(),
            you: PlayerId(0),
            clock: node.clock(),
        };
        c.control(ClientControl::Hello {
            version: VERSION,
            build: "test".into(),
        })
        .await;
        assert_eq!(c.next().await, Some(ServerControl::Welcome { version: VERSION }));
        c.control(ClientControl::Join {
            instance: InstanceId(1),
            key: client::key(),
        })
        .await;
        match c.next().await {
            Some(ServerControl::Joined { you, .. }) => c.you = you,
            other => panic!("expected Joined, got {other:?}"),
        }
        c
    }

    async fn control(&mut self, m: ClientControl) {
        self.send.write_all(&frame::encode(&m)).await.expect("send");
    }

    /// The next control message, `None` when the node finished the stream.
    async fn next(&mut self) -> Option<ServerControl> {
        timeout(WAIT, async {
            loop {
                if let Some((m, used)) = frame::decode(&self.buf).expect("valid frame") {
                    self.buf.drain(..used);
                    return Some(m);
                }
                let mut chunk = [0u8; 1024];
                match self.recv.read(&mut chunk).await {
                    Ok(Some(n)) => self.buf.extend_from_slice(&chunk[..n]),
                    _ => return None,
                }
            }
        })
        .await
        .expect("a control message in time")
    }

    fn datagram(&self, bytes: Vec<u8>) {
        self.conn.send_datagram(bytes.into()).expect("datagram");
    }

    fn pose(&self, tx: &mut pose::Sender, pose: &Pose) -> u16 {
        self.pose_at(tx, pose, self.clock.now() as u32)
    }

    /// Sends `pose` stamped with server time `time`.
    fn pose_at(&self, tx: &mut pose::Sender, pose: &Pose, time: u32) -> u16 {
        let update = tx.update(pose);
        let seq = update.seq;
        self.datagram(
            ClientDatagram::Pose {
                time,
                update: update.into(),
            }
            .encode(),
        );
        seq
    }

    /// Sends `pose` until the node acknowledges it.
    async fn until_acked(&self, tx: &mut pose::Sender, pose: &Pose) {
        timeout(WAIT, async {
            loop {
                let seq = self.pose(tx, pose);
                while let Ok(Ok(d)) = timeout(Duration::from_millis(20), self.conn.read_datagram()).await {
                    if let Ok(ServerDatagram::Ack { seq: acked }) = ServerDatagram::decode(&d) {
                        tx.ack(acked);
                        if acked == seq {
                            return;
                        }
                    }
                }
            }
        })
        .await
        .expect("the node acknowledges the pose");
    }

    /// The sequence numbers the node acknowledges within 100 ms.
    async fn acks(&self, tx: &mut pose::Sender) -> Vec<u16> {
        let mut seqs = Vec::new();
        while let Ok(Ok(d)) = timeout(Duration::from_millis(100), self.conn.read_datagram()).await {
            if let Ok(ServerDatagram::Ack { seq }) = ServerDatagram::decode(&d) {
                tx.ack(seq);
                seqs.push(seq);
            }
        }
        seqs
    }
}

fn node(flight: bool) -> Node {
    Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        max_players: 80,
        flight,
        ..Config::default()
    })
    .expect("node starts")
}

/// Applies and acknowledges every pose the client is relayed, keeping them, until the connection ends.
fn receive_all(c: &Client) -> Arc<Mutex<Vec<Pose>>> {
    let (conn, seen) = (c.conn.clone(), Arc::new(Mutex::new(Vec::new())));
    let out = seen.clone();
    tokio::spawn(async move {
        let mut rx = pose::Receiver::default();
        while let Ok(d) = conn.read_datagram().await {
            if let Ok(ServerDatagram::Pose { player, update, .. }) = ServerDatagram::decode(&d)
                && let Some(p) = rx.receive(&update)
            {
                out.lock().expect("not poisoned").push(p.clone());
                let ack = ClientDatagram::Ack {
                    acks: vec![(player, update.seq)],
                };
                let _ = conn.send_datagram(ack.encode().into());
            }
        }
    });
    seen
}

/// Waits until `count` of the node's counters reaches `n`.
async fn dropped(node: &Node, count: impl Fn(Dropped) -> u64, n: u64) {
    timeout(WAIT, async {
        while count(node.dropped()) < n {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{n} drops expected, counters {:?}", node.dropped()));
}

/// A pose at `x` metres along the world's x axis.
fn at(x: f32) -> Pose {
    at_height(x, 0.0)
}

/// A pose at `x` metres along the world's x axis and `y` up.
fn at_height(x: f32, y: f32) -> Pose {
    Pose {
        root: Pose::root_from_metres([x, y, 0.0]),
        ..Pose::default()
    }
}

/// A player walks, jumps and walks up a 30° slope, all applied; then rises straight up in 25 cm steps. Returns
/// which of the rising poses the node acknowledged.
async fn walk_jump_climb_then_rise(node: &Node) -> Vec<bool> {
    let a = Client::join(node).await;
    let mut tx = pose::Sender::default();
    for x in 0..5 {
        a.until_acked(&mut tx, &at(x as f32)).await;
    }
    for y in [0.3, 0.45, 0.3, 0.0] {
        a.until_acked(&mut tx, &at_height(4.0, y)).await;
    }
    for i in 1..=10 {
        a.until_acked(&mut tx, &at_height(4.0 + i as f32, i as f32 * 0.577))
            .await;
    }
    let mut acked = Vec::new();
    // One at a time: the node acknowledges only the newest of poses that arrive within a tick.
    for i in 1..=8 {
        let seq = a.pose(&mut tx, &at_height(14.0, 5.77 + i as f32 * 0.25));
        acked.push(a.acks(&mut tx).await.contains(&seq));
    }
    acked
}

#[tokio::test]
async fn flying_is_dropped_where_the_node_forbids_it() {
    // Without flight: a jump's height and a step (1.26 m at scale 1) pass, rising further does not.
    let grounded = node(false);
    let acked = walk_jump_climb_then_rise(&grounded).await;
    assert_eq!(acked, [true, true, true, true, true, false, false, false]);
    assert_eq!(grounded.dropped().flight, 3);

    let flying = node(true);
    let acked = walk_jump_climb_then_rise(&flying).await;
    assert_eq!(acked, [true; 8]);
    assert_eq!(flying.dropped().flight, 0);
}

/// Whether the node acknowledges a pose at `x` and `y` metres.
async fn passes(a: &Client, tx: &mut pose::Sender, x: f32, y: f32) -> bool {
    let seq = a.pose(tx, &at_height(x, y));
    a.acks(tx).await.contains(&seq)
}

#[tokio::test]
async fn who_climbs_a_stair_while_its_line_stalls_goes_on() {
    let node = node(false);
    let a = Client::join(&node).await;
    let mut tx = pose::Sender::default();
    for i in 0..3 {
        a.until_acked(&mut tx, &at_height(i as f32 * 0.3, i as f32 * 0.2)).await;
    }
    // Two turns of a spiral stair: 5 m higher, almost where it was.
    tokio::time::sleep(Duration::from_secs(2)).await;
    for i in 0..10 {
        let (x, y) = (0.7 + i as f32 * 0.3, 5.4 + i as f32 * 0.2);
        assert!(passes(&a, &mut tx, x, y).await, "step {i} after the stall");
    }
    assert_eq!((node.dropped().flight, node.dropped().speed), (0, 0));
    // It took a teleport of the three.
    for i in 1..=2 {
        a.until_acked(&mut tx, &at(1000.0 * i as f32)).await;
    }
    assert!(!passes(&a, &mut tx, 3000.0, 0.0).await);
}

#[tokio::test]
async fn silences_do_not_add_up_to_flight() {
    let node = node(false);
    let a = Client::join(&node).await;
    let mut tx = pose::Sender::default();
    a.until_acked(&mut tx, &at(0.0)).await;
    let mut height = 0.0;
    // Short ones of 100 ms, as jitter makes them, allow a jump and a step.
    for i in 1..=8 {
        if passes(&a, &mut tx, 0.0, i as f32).await {
            height = i as f32;
        }
    }
    assert_eq!(height, 1.0);
    // Longer ones take a teleport each, as a jump would: three at once, then one per two seconds.
    let mut hops = 0;
    for _ in 0..12 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if passes(&a, &mut tx, 0.0, height + 1.9).await {
            (height, hops) = (height + 1.9, hops + 1);
        }
    }
    assert!((3..=7).contains(&hops), "{hops} hops in some 7 s");
    assert!(node.dropped().flight >= 7);
}

/// Says that `a` runs the script module `module` and waits for the answer: a pose could overtake the request.
async fn runs_scripts(a: &mut Client, module: [u8; 32]) {
    a.control(ClientControl::World { module }).await;
    loop {
        match a.next().await {
            Some(ServerControl::World { shared, .. }) => {
                return assert_eq!(shared, module != UNSHARED_MODULE);
            }
            None => panic!("no answer about the world"),
            Some(_) => {}
        }
    }
}

/// Rises from the floor at `speed` metres per second for `seconds`, one pose at a time. Returns which the node
/// acknowledged and the height reached.
async fn rise(a: &Client, tx: &mut pose::Sender, speed: f32, seconds: f32) -> (Vec<bool>, f32) {
    let (start, mut acked) = (Instant::now(), Vec::new());
    loop {
        let t = start.elapsed().as_secs_f32();
        acked.push(passes(a, tx, 0.0, speed * t).await);
        if t >= seconds {
            return (acked, speed * t);
        }
    }
}

#[tokio::test]
async fn a_lift_carries_who_rides_it_where_scripts_run() {
    for module in [Some([1; 32]), Some(UNSHARED_MODULE), None] {
        let node = node(false);
        let mut a = Client::join(&node).await;
        let mut tx = pose::Sender::default();
        if let Some(module) = module {
            runs_scripts(&mut a, module).await;
        }
        let (acked, _) = rise(&a, &mut tx, 3.0, 3.0).await;
        let dropped = node.dropped();
        if module.is_some() {
            assert!(acked.iter().all(|&a| a), "{acked:?}");
            assert_eq!((dropped.flight, dropped.speed), (0, 0));
        } else {
            assert!(dropped.flight > 0);
        }
    }
}

#[tokio::test]
async fn rising_faster_than_a_lift_costs_teleports() {
    let node = node(false);
    let mut a = Client::join(&node).await;
    let mut tx = pose::Sender::default();
    runs_scripts(&mut a, [1; 32]).await;
    let (acked, height) = rise(&a, &mut tx, 20.0, 4.0).await;
    let hops = acked.iter().filter(|&&a| a).count();
    assert!((3..=6).contains(&hops), "{hops} poses passed");
    assert!(node.dropped().speed > 0);
    // Still up there: a teleport comes back.
    let start = Instant::now();
    while !passes(&a, &mut tx, 0.0, height).await {
        assert!(start.elapsed() < Duration::from_secs(3), "frozen");
    }
    assert_eq!(node.dropped().flight, 0);
}

#[tokio::test]
async fn invalid_messages_are_dropped_counted_and_never_forwarded() {
    let node = node(false);
    let a = Client::join(&node).await;
    let mut b = Client::join(&node).await;
    b.next().await.expect("A's announcement");
    let seen = receive_all(&b);
    let mut tx = pose::Sender::default();
    a.until_acked(&mut tx, &at(0.0)).await;

    // Oversized: one acknowledgement past the protocol's bound; malformed: an unknown tag.
    let mut big = ClientDatagram::Ack {
        acks: vec![(b.you, 0); MAX_ACKS],
    }
    .encode();
    assert_eq!(big[1..3], [0x80, 0x02], "the count's varint");
    big[1] = 0x81;
    big.extend_from_slice(&[0; 4]);
    a.datagram(big);
    a.datagram(vec![9, 0, 0]);
    dropped(&node, |d| d.malformed, 2).await;

    // Out of range: a gesture past 7, a hand 10 m from the origin and a gaze no client writes; none acknowledged.
    let mut bad = at(0.0);
    bad.platform.gestures[0] = 9;
    let gesture = a.pose(&mut tx, &bad);
    let mut far = at(0.0);
    far.goals[1] = Some(pose::Goal {
        pos: pose::Point::from_metres([10.0, 0.0, 0.0]),
        rot: 0,
    });
    let reach = a.pose(&mut tx, &far);
    let mut askew = at(0.0);
    askew.eyes = Some(pose::Eyes {
        look: [0, i8::MIN],
        closed: 0,
    });
    let gaze = a.pose(&mut tx, &askew);
    // A head turned more than a quarter turn from the body (ADR 0333).
    let mut owl = at(0.0);
    owl.aside = 16385;
    let turn = a.pose(&mut tx, &owl);
    // Times 2 s ahead of the node's clock and behind it (ADR 0148, ADR 0171).
    let now = a.clock.now() as u32;
    let early = a.pose_at(&mut tx, &at(0.0), now.wrapping_add(2_000_000));
    let late = a.pose_at(&mut tx, &at(0.0), now.wrapping_sub(2_000_000));
    dropped(&node, |d| d.range, 5).await;
    dropped(&node, |d| d.stale, 1).await;
    let acked = a.acks(&mut tx).await;
    assert!(
        [gesture, reach, gaze, turn, early, late]
            .iter()
            .all(|seq| !acked.contains(seq)),
        "acknowledged {acked:?}"
    );

    // Spoofed: acknowledgements of updates B never sent A and of a player that doesn't exist.
    a.datagram(
        ClientDatagram::Ack {
            acks: vec![(b.you, 1234), (PlayerId(999), 0)],
        }
        .encode(),
    );
    dropped(&node, |d| d.spoofed, 2).await;

    // Too far: three teleports pass, the fourth jump at once is dropped.
    for i in 1..=3 {
        a.until_acked(&mut tx, &at(1000.0 * i as f32)).await;
    }
    let jump = a.pose(&mut tx, &at(4000.0));
    dropped(&node, |d| d.speed, 1).await;
    assert!(!a.acks(&mut tx).await.contains(&jump));

    // Too fast: 200 poses at once; the bucket's 60 and its refill pass, the rest is dropped.
    for i in 0..200 {
        a.pose(&mut tx, &at(3000.0 + i as f32 * 0.001));
    }
    dropped(&node, |d| d.rate, 120).await;

    // Valid traffic still passes, and B saw nothing that was dropped.
    let last = at(3001.0);
    a.until_acked(&mut tx, &last).await;
    timeout(WAIT, async {
        while seen.lock().expect("not poisoned").last() != Some(&last) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("B gets A's last pose");
    for p in seen.lock().expect("not poisoned").iter() {
        assert!(
            p.platform.gestures[0] <= 7 && p.goals[1].is_none() && p.eyes.is_none(),
            "B was relayed {p:?}"
        );
        assert!(p.root_metres()[0] < 3500.0, "B was relayed the dropped jump");
    }
    let d = node.dropped();
    assert_eq!((d.malformed, d.range, d.spoofed, d.speed), (2, 5, 2, 1), "{d:?}");
}

#[tokio::test]
async fn repeated_violations_end_the_connection() {
    let node = node(false);
    let mut c = Client::join(&node).await;
    // The node closes the connection after the 21st; sending then fails.
    for _ in 0..40 {
        if c.conn.send_datagram(vec![9].into()).is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(
        c.next().await,
        Some(ServerControl::Refused {
            reason: Refusal::Protocol
        })
    );
    assert_eq!(c.next().await, None);
}

#[tokio::test]
async fn late_messages_are_no_violations_but_times_ahead_are() {
    let node = node(false);
    let mut c = Client::join(&node).await;
    let mut tx = pose::Sender::default();
    // What a line held for two seconds: more than the strikes allow, and past the burst it counts against the rate.
    for _ in 0..200 {
        let time = (c.clock.now() as u32).wrapping_sub(2_000_000);
        c.pose_at(&mut tx, &at(0.0), time);
    }
    dropped(&node, |d| d.rate, 120).await;
    let d = node.dropped();
    assert!(d.stale >= 40 && d.range == 0, "{d:?}");
    c.until_acked(&mut tx, &at(0.0)).await;
    for seq in 0..40 {
        let time = (c.clock.now() as u32).wrapping_add(2_000_000);
        let frame = vec![7; 80];
        let voice = ClientDatagram::Voice { seq, time, frame }.encode();
        if c.conn.send_datagram(voice.into()).is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let reason = Refusal::Protocol;
    assert_eq!(c.next().await, Some(ServerControl::Refused { reason }));
}

#[tokio::test]
async fn avatar_changes_over_the_rate_wait_and_the_newest_wins() {
    let node = node(false);
    let mut a = Client::join(&node).await;
    let mut b = Client::join(&node).await;
    b.next().await.expect("A's announcement");
    for i in 0..8 {
        a.control(ClientControl::Avatar {
            avatar: AvatarId([i; 32]),
        })
        .await;
    }
    // The burst's five at once, then only the newest of the rest.
    for i in [0, 1, 2, 3, 4, 7] {
        assert_eq!(
            b.next().await,
            Some(ServerControl::Avatar {
                player: a.you,
                avatar: AvatarId([i; 32]),
            })
        );
    }
}

#[tokio::test]
async fn pings_get_the_node_clock_within_their_rate() {
    let node = node(false);
    let mut a = Client::join(&node).await;
    for time in 0..8 {
        a.control(ClientControl::Ping { time }).await;
    }
    // The burst's five are answered at once, each with the node's clock between sending and receiving.
    for time in 0..5 {
        let before = node.clock().now();
        match a.next().await {
            Some(ServerControl::Pong { time: echoed, server }) => {
                assert_eq!(echoed, time);
                assert!(
                    server <= node.clock().now() && server + 1_000_000 > before,
                    "{server} {before}"
                );
            }
            other => panic!("expected a pong, got {other:?}"),
        }
    }
    dropped(&node, |d| d.rate, 3).await;
}

/// A connection on which nothing was sent yet.
async fn connect(node: &Node) -> quinn::Connection {
    let mut endpoint = quinn::Endpoint::client("127.0.0.1:0".parse().expect("address")).expect("endpoint");
    endpoint.set_default_client_config(dev::client_config(node.certificate.clone()).expect("client config"));
    let connecting = endpoint.connect(node.addr, dev::SERVER_NAME).expect("connect");
    connecting.await.expect("handshake")
}

#[tokio::test]
async fn a_client_gets_one_stream_and_little_buffer_and_must_join_in_time() {
    let node = node(false);
    let short = Duration::from_millis(200);
    let conn = connect(&node).await;
    let (mut control, _recv) = conn.open_bi().await.expect("the control stream");
    assert!(timeout(short, conn.open_bi()).await.is_err(), "a second stream opened");
    assert!(
        timeout(short, conn.open_uni()).await.is_err(),
        "a one-way stream opened"
    );
    // A valid hello, then silence: connected but never joined.
    let hello = ClientControl::Hello {
        version: VERSION,
        build: "test".into(),
    };
    control.write_all(&frame::encode(&hello)).await.expect("hello");
    // Another that never even opens its control stream.
    let silent = connect(&node).await;
    let joined = Client::join(&node).await;
    let late = civbb_node::JOIN + Duration::from_secs(4);
    let (a, b) = tokio::join!(timeout(late, conn.closed()), timeout(late, silent.closed()));
    assert!(
        a.is_ok() && b.is_ok(),
        "idle connections outlived the join deadline: {a:?} {b:?}"
    );
    assert!(
        joined.conn.close_reason().is_none(),
        "a joined player is not subject to the deadline"
    );
}
