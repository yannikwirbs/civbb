//! Voice through the node (#221, ADR 0159): each listener gets exactly the nearest players talking, as they sent it, and
//! nobody before it has a place; floods and frames out of bounds are dropped and counted; who is heard moves at the full rate; and a receiver too slow
//! for everything loses poses, not voice.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use civbb_node::{Config, Node};
use civbb_protocol::message::MAX_VOICE;
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::{ClientDatagram, InstanceId, Message, PlayerId, ServerDatagram};
use tokio::time::timeout;

use crate::client::{Client, WAIT, send_until_acked};

fn node() -> Node {
    Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        ..Config::default()
    })
    .expect("node starts")
}

fn at(x: f32) -> Pose {
    Pose {
        root: Pose::root_from_metres([x, 0.0, 0.0]),
        ..Pose::default()
    }
}

/// A joined player standing `x` metres along.
pub struct Someone {
    pub c: Client,
    pub id: PlayerId,
    pub poses: pose::Sender,
}

async fn someone(node: &Node, x: f32) -> Someone {
    let (c, id) = Client::join(node).await;
    let mut s = Someone {
        c,
        id,
        poses: pose::Sender::default(),
    };
    s.go(x).await;
    s
}

impl Someone {
    pub async fn go(&mut self, x: f32) {
        send_until_acked(&self.c, &mut self.poses, &at(x)).await;
    }

    /// Everything received until 300 ms pass without anything.
    pub async fn received(&self) -> Vec<ServerDatagram> {
        let mut all = Vec::new();
        while let Ok(Ok(d)) = timeout(Duration::from_millis(300), self.c.conn.read_datagram()).await {
            all.push(ServerDatagram::decode(&d).expect("valid datagram"));
        }
        all
    }

    /// The frames received by speaker, as sequence numbers.
    pub async fn heard(&self) -> BTreeMap<PlayerId, Vec<u16>> {
        let mut heard = BTreeMap::<_, Vec<_>>::new();
        for m in self.received().await {
            if let ServerDatagram::Voice { player, seq, frame, .. } = m {
                assert_eq!(frame, frame_of(player, seq), "changed on the way");
                heard.entry(player).or_default().push(seq);
            }
        }
        heard
    }
}

/// A frame that names its speaker and number, 80 bytes as at 32 kbit/s.
fn frame_of(player: PlayerId, seq: u16) -> Vec<u8> {
    [player.0.to_le_bytes(), seq.to_le_bytes()].concat().repeat(20)
}

/// Sleeps until step `i` of `period` since `start`; Tokio's timer is too coarse for 50 Hz on Windows.
fn pace(start: Instant, period: Duration, i: u32) {
    std::thread::sleep((start + period * i).saturating_duration_since(Instant::now()));
}

const FRAME: Duration = Duration::from_millis(20);

/// All of `speakers` say the frames `seqs`, 20 ms apart, the first of the list first.
pub fn talk<'a>(speakers: impl Iterator<Item = &'a Someone> + Clone, seqs: std::ops::Range<u16>) {
    let start = Instant::now();
    for (i, seq) in seqs.enumerate() {
        for s in speakers.clone() {
            s.c.voice(seq, frame_of(s.id, seq));
        }
        pace(start, FRAME, i as u32 + 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn listeners_get_exactly_the_nearest_speakers() {
    let node = node();
    let here = someone(&node, 0.0).await;
    let there = someone(&node, 34.0).await;
    let mut speakers = Vec::new();
    // Wherever a place is contested the distances differ by more than the hysteresis, so who is heard first is no matter.
    for metres in (0..11).map(|i| 1.0 + i as f32 * 0.5).chain([8.0, 10.0, 20.0, 30.0]) {
        speakers.push(someone(&node, metres).await);
    }
    let (_, _) = (here.received().await, there.received().await);

    talk(speakers.iter(), 0..25);
    let ids = |s: &[Someone]| s.iter().map(|s| s.id).collect::<BTreeSet<_>>();
    // From the second frame on everyone talks: `here` hears the 12 nearest of the 14 within 25 m, `there` the last
    // three, the one 30 m from `here` included.
    let settled = |heard: BTreeMap<PlayerId, Vec<u16>>| -> BTreeMap<PlayerId, usize> {
        let count = |seqs: Vec<u16>| seqs.iter().filter(|&&s| s % 25 > 0).count();
        let heard = heard.into_iter().map(|(id, seqs)| (id, count(seqs)));
        heard.filter(|&(_, n)| n > 0).collect()
    };
    for (who, want) in [(&here, ids(&speakers[..12])), (&there, ids(&speakers[12..]))] {
        let heard = settled(who.heard().await);
        assert_eq!(heard.keys().copied().collect::<BTreeSet<_>>(), want);
        // Loopback may lose a few.
        assert!(heard.values().all(|&n| n >= 22), "{heard:?}");
    }
    let own = settled(speakers[0].heard().await);
    assert!(!own.contains_key(&speakers[0].id), "nobody hears themselves");

    // The 14th comes close: it takes the place of the 12th.
    speakers[13].go(0.5).await;
    here.received().await;
    talk(speakers.iter(), 25..50);
    let heard = settled(here.heard().await);
    let want: BTreeSet<_> = ids(&speakers[..11]).into_iter().chain([speakers[13].id]).collect();
    assert_eq!(heard.keys().copied().collect::<BTreeSet<_>>(), want);
}

#[tokio::test(flavor = "multi_thread")]
async fn who_has_no_place_hears_nobody_until_the_first_pose() {
    let node = node();
    let (c, id) = Client::join(&node).await;
    let mut listener = Someone {
        c,
        id,
        poses: pose::Sender::default(),
    };
    let speakers = [someone(&node, 0.0).await, someone(&node, 1000.0).await];
    talk(speakers.iter(), 0..25);
    assert_eq!(listener.heard().await, BTreeMap::new());
    listener.go(1.0).await;
    talk(speakers.iter(), 25..50);
    let heard = listener.heard().await;
    assert_eq!(heard.keys().copied().collect::<Vec<_>>(), [speakers[0].id]);
}

#[tokio::test]
async fn floods_and_frames_out_of_bounds_are_dropped_and_counted() {
    let node = node();
    let listener = someone(&node, 0.0).await;
    let speaker = someone(&node, 1.0).await;
    let dropped = async |count: fn(civbb_node::Dropped) -> u64, want: u64| {
        let waited = timeout(WAIT, async {
            while count(node.dropped()) < want {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        waited
            .await
            .unwrap_or_else(|_| panic!("{want} drops, got {:?}", node.dropped()));
    };
    let raw = |bytes: Vec<u8>| speaker.c.conn.send_datagram(bytes.into()).expect("datagram");
    // One byte too long (the length is a two-byte varint), empty, two seconds ahead, and two seconds old.
    let full = ClientDatagram::Voice {
        seq: 0,
        time: 0,
        frame: vec![7; MAX_VOICE],
    };
    let mut long = full.encode();
    assert_eq!(long[7..9], [0xa0, 0x01]);
    long[7] += 1;
    long.push(7);
    raw(long);
    raw(vec![3, 0, 0, 0, 0, 0, 0, 0]);
    dropped(|d| d.malformed, 2).await;
    let now = node.clock().now() as u32;
    for time in [now.wrapping_add(2_000_000), now.wrapping_sub(2_000_000)] {
        let frame = vec![7; 80];
        raw(ClientDatagram::Voice { seq: 0, time, frame }.encode());
    }
    dropped(|d| d.range, 1).await;
    dropped(|d| d.stale, 1).await;
    // 200 at once: the burst and a little refill pass.
    for seq in 0..200 {
        speaker.c.voice(seq, frame_of(speaker.id, seq));
    }
    dropped(|d| d.rate, 150).await;
    let heard = listener.heard().await;
    let n = heard[&speaker.id].len();
    assert!((20..=50).contains(&n), "{n} frames passed");
}

#[tokio::test(flavor = "multi_thread")]
async fn who_is_heard_moves_at_the_full_rate() {
    let node = node();
    let listener = someone(&node, 0.0).await;
    let mut speaker = someone(&node, 15.0).await;
    for (talks, want) in [(false, 26..=34), (true, 50..=60)] {
        listener.received().await;
        // Two seconds of poses at 30 Hz; voice at the same pace keeps the speaker talking.
        let start = Instant::now();
        for i in 0..60 {
            let mut pose = at(15.0);
            pose.heading = i as u16 + 1;
            speaker.c.pose(speaker.poses.update(&pose));
            if talks {
                speaker.c.voice(i as u16, frame_of(speaker.id, i as u16));
            }
            pace(start, Duration::from_secs(1) / 30, i + 1);
        }
        let all = listener.received().await;
        let poses = all.iter().filter(|m| matches!(m, ServerDatagram::Pose { .. })).count();
        assert!(want.contains(&poses), "talking {talks}: {poses} poses");
    }
}

/// Forwards one client's packets to `node` and back, the way back at `rate` bytes a second behind a queue of `queue`
/// bytes that drops what does not fit, as a slow line does. Ends when nothing comes for a second.
fn slow_line(node: SocketAddr, rate: f64, queue: usize) -> SocketAddr {
    let line = UdpSocket::bind("127.0.0.1:0").expect("socket");
    let addr = line.local_addr().expect("address");
    let up = UdpSocket::bind("127.0.0.1:0").expect("socket");
    line.set_nonblocking(true).expect("non-blocking");
    up.set_nonblocking(true).expect("non-blocking");
    std::thread::spawn(move || {
        let mut buf = [0; 2048];
        let (mut client, mut waiting) = (None, VecDeque::<Vec<u8>>::new());
        let (mut free, mut last) = (Instant::now(), Instant::now());
        while last.elapsed() < Duration::from_secs(1) {
            while let Ok((n, from)) = line.recv_from(&mut buf) {
                client = Some(from);
                last = Instant::now();
                let _ = up.send_to(&buf[..n], node);
            }
            while let Ok((n, _)) = up.recv_from(&mut buf) {
                if waiting.iter().map(Vec::len).sum::<usize>() + n <= queue {
                    waiting.push_back(buf[..n].to_vec());
                }
            }
            while free <= Instant::now()
                && let (Some(packet), Some(to)) = (waiting.pop_front(), client)
            {
                let _ = line.send_to(&packet, to);
                free = free.max(Instant::now() - Duration::from_millis(5))
                    + Duration::from_secs_f64(packet.len() as f64 / rate);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    addr
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_receiver_loses_poses_before_voice() {
    let node = node();
    // 30 kB/s, a fraction of the 20 movers' poses.
    let line = slow_line(node.addr, 30_000.0, 8_000);
    let (c, id) = Client::connect_through(&node, line).await.enter().await;
    let mut slow = Someone {
        c,
        id,
        poses: pose::Sender::default(),
    };
    slow.go(0.0).await;
    let speaker = someone(&node, 1.0).await;
    let mut movers = Vec::new();
    for i in 0..20 {
        movers.push(someone(&node, 2.0 + i as f32 * 0.2).await);
    }
    let conn = slow.c.conn.clone();
    let count = tokio::spawn(async move {
        let (mut poses, mut voice) = (BTreeMap::<PlayerId, u32>::new(), 0);
        while let Ok(Ok(d)) = timeout(Duration::from_millis(900), conn.read_datagram()).await {
            match ServerDatagram::decode(&d).expect("valid datagram") {
                ServerDatagram::Pose { player, .. } => *poses.entry(player).or_default() += 1,
                ServerDatagram::Voice { .. } => voice += 1,
                ServerDatagram::Ack { .. } => {}
            }
        }
        (poses, voice)
    });
    // Four seconds; full states, as nothing is acknowledged: 20 × 30 Hz × 60 B and more.
    let start = Instant::now();
    for i in 0..200u32 {
        speaker.c.voice(i as u16, frame_of(speaker.id, i as u16));
        if i % 5 < 3 {
            for (k, m) in movers.iter_mut().enumerate() {
                let mut pose = at(2.0 + k as f32 * 0.2);
                pose.heading = i as u16 + 1;
                pose.params = vec![i as u8; 40];
                m.c.pose(m.poses.update(&pose));
            }
        }
        pace(start, FRAME, i + 1);
    }
    let (poses, voice) = count.await.expect("the receiver");
    let each: Vec<_> = movers.iter().map(|m| poses.get(&m.id).copied().unwrap_or(0)).collect();
    let total: u32 = each.iter().sum();
    println!("{voice} of 200 frames, {total} of 2400 poses, per mover {each:?}");
    assert!(voice >= 160, "{voice} of 200 frames");
    assert!(total < 2000, "the line was not slow: {total} of 2400 poses");
    let (least, most) = (each.iter().min(), each.iter().max());
    assert!(
        least.is_some_and(|&n| n * 3 > total / 20),
        "from {least:?} to {most:?} poses per mover"
    );
}
