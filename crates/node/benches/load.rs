//! Load test of one full instance (#190): simulated players against a `civbb-node` process on loopback, and what the
//! instance costs it: egress on the wire, CPU, and the latency of a relayed pose.
//!
//! `cargo bench -p civbb-node --bench load -- [--players 20,40,80] [--seconds 10] [--spacing 8]
//! [--speakers 0] [--things 0.2]` prints one table row per player count. With `--things` as many players as may each hold a thing
//! (ADR 0217) and let go of it or take it again so many times a second.
//! Method and results: `docs/load-test.md`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use civbb_format::{BlobId, FORMAT_VERSION, Package, package};
use civbb_node::dev;
use civbb_protocol::pose::{self, Goal, Platform, Point, Pose, rotation};
use civbb_protocol::thing::{Grip, Hand, MAX_THINGS, Place, Request, Spot, ThingId};
use civbb_protocol::token::SigningKey;
use civbb_protocol::{
    ClientControl, ClientDatagram, InstanceId, Message, PlayerId, SeatKey, ServerControl, ServerDatagram, VERSION,
    frame,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

/// Time between a player's poses, and between its acknowledgements (ADR 0149).
const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 30);
/// Time between a speaker's frames, and their size: Opus at 32 kbit/s (ADR 0159).
const FRAME: Duration = Duration::from_millis(20);
const FRAME_BYTES: usize = 80;
/// Time for joins, congestion windows and acknowledged bases to settle before measuring.
const WARM_UP: Duration = Duration::from_secs(4);
/// IPv4 and UDP headers, which QUIC's own byte counts leave out.
const IP_UDP: u64 = 28;

/// The node under test, killed when dropped.
struct Server {
    process: Child,
    addr: SocketAddr,
    certificate: Vec<u8>,
}

impl Server {
    fn start(players: usize, things: bool) -> Result<Server, Error> {
        let cert = concat!(env!("CARGO_TARGET_TMPDIR"), "/load.der");
        // All players come from this address, more than a node takes from one unless told (ADR 0251).
        let config = concat!(env!("CARGO_TARGET_TMPDIR"), "/load.toml");
        let limits = format!("[limits]\nconnections_per_address = {}\n", players + 8);
        std::fs::write(config, limits)?;
        let mut process = Command::new(env!("CARGO_BIN_EXE_civbb-node"))
            .args([
                "serve",
                "--config",
                config,
                "--instance",
                "1",
                "--listen",
                "127.0.0.1:0",
            ])
            .args(["--cert", cert, "--max-players"])
            .arg(players.to_string())
            .args(things.then(items).transpose()?.iter().flat_map(|dir| ["--items", dir]))
            .stderr(Stdio::piped())
            .spawn()?;
        let mut line = String::new();
        BufReader::new(process.stderr.take().ok_or("no stderr")?).read_line(&mut line)?;
        let addr = line.split_once("listening on ").and_then(|(_, r)| r.split_once(','));
        Ok(Server {
            addr: addr.ok_or_else(|| format!("the node said {line:?}"))?.0.parse()?,
            certificate: std::fs::read(cert)?,
            process,
        })
    }

    /// CPU seconds the node has used, and the wall clock in seconds when that was read.
    fn cpu(&self) -> Result<(f64, f64), Error> {
        let id = self.process.id();
        let out = if cfg!(windows) {
            let script = format!(
                "$c=[Globalization.CultureInfo]::InvariantCulture;$p=Get-Process -Id {id};\
                 $p.TotalProcessorTime.TotalSeconds.ToString($c)+' '+([DateTime]::UtcNow.Ticks/1e7).ToString('F4',$c)"
            );
            Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .output()?
        } else {
            // Fields 14 and 15 of `stat`: user and system time in ticks of 10 ms.
            let script = format!("awk -v now=$(date +%s.%N) '{{print ($14+$15)/100, now}}' /proc/{id}/stat");
            Command::new("sh").args(["-c", &script]).output()?
        };
        let text = String::from_utf8(out.stdout)?;
        let (cpu, now) = text.trim().split_once(' ').ok_or("no CPU time")?;
        Ok((cpu.parse()?, now.parse()?))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// A folder with one item, of which the node reads only the head.
fn items() -> Result<&'static str, Error> {
    let dir = concat!(env!("CARGO_TARGET_TMPDIR"), "/load-items");
    std::fs::create_dir_all(dir)?;
    let header = package::Header {
        format_version: FORMAT_VERSION,
        compiler: "load".into(),
        kind: package::ContentKind::Item,
        platform: package::Platform::Desktop,
        root: BlobId([0; 32]),
        cost: None,
    };
    let item = Package {
        header,
        blobs: Default::default(),
    };
    std::fs::write(
        format!("{dir}/Thing.civpkg"),
        item.encode_signed(&SigningKey::from_bytes(&[7; 32])),
    )?;
    Ok(dir)
}

/// Player `i`'s pose at `t` seconds. Groups of five stand in a square grid `spacing` metres apart, everyone wandering about
/// 0.5 m/s. Of five players one has full-body tracking, two have a headset and controllers, two are on desktop.
fn pose(i: usize, players: usize, spacing: f32, t: f32) -> Pose {
    let side = (players.div_ceil(5) as f32).sqrt().ceil() as usize;
    let (group, seat) = (i / 5, i % 5);
    let corner = [(group % side) as f32 * spacing, (group / side) as f32 * spacing];
    let (seat_angle, turn) = (seat as f32 * std::f32::consts::TAU / 5.0, t + i as f32);
    let wave = |k: usize| (t * 2.0 + (i + k) as f32).sin() * 0.3;
    let goal = |k: usize| Goal {
        pos: Point::from_metres([wave(k), 1.0 + wave(k + 1), wave(k + 2)]),
        rot: rotation::encode([wave(k), wave(k + 3), 0.1, 1.0]),
    };
    let goals = [7, 3, 3, 0, 0][seat];
    Pose {
        root: Pose::root_from_metres([
            corner[0] + seat_angle.cos() + 0.5 * turn.cos(),
            0.0,
            corner[1] + seat_angle.sin() + 0.5 * turn.sin(),
        ]),
        heading: (turn * 5000.0) as u32 as u16,
        goals: std::array::from_fn(|k| (k < goals).then(|| goal(k))),
        bends: std::array::from_fn(|k| (goals == 7).then(|| goal(k + 7).pos)),
        look: if goals == 0 { (wave(0) * 10_000.0) as i16 } else { 0 },
        aside: 0,
        fingers: [None, None],
        eyes: None,
        platform: Platform {
            velocity: [-0.5 * turn.sin(), 0.0, 0.5 * turn.cos()].map(|v| pose::quantise(v, pose::VELOCITY_STEP)),
            upright: 255,
            eye_height: 1600,
            tracking: [6, 3, 3, 0, 0][seat],
            flags: Platform::GROUNDED,
            ..Platform::default()
        },
        // 64 synced bits, one of the bytes changing every second.
        params: [t as u8, 1, 2, 3, 4, 5, 6, 7].to_vec(),
    }
}

/// What one player sent and received since the measurement began, and its streams' state.
#[derive(Default)]
struct State {
    poses: pose::Sender,
    others: HashMap<PlayerId, pose::Receiver>,
    /// The newest applied update per player since the last acknowledgement.
    acks: HashMap<PlayerId, u16>,
    sent: u64,
    /// Relayed poses received, those that applied, and their encoded bytes.
    received: u64,
    applied: u64,
    bytes: u64,
    /// Microseconds from sampling each pose at its sender to receiving it here.
    latencies: Vec<u32>,
    /// The same for each voice frame.
    voice: Vec<u32>,
    /// How many states of things the node told it, and the number of its own thing.
    told: u64,
    thing: Option<ThingId>,
    /// When the node's last datagram came.
    heard: Option<Instant>,
}

struct Player {
    conn: quinn::Connection,
    /// Its requests about things, if it makes any.
    requests: tokio::sync::mpsc::UnboundedSender<Request>,
    state: Mutex<State>,
}

/// The generator's clock in the node's time, which poses are stamped with; one for all players, so an error in the
/// offset does not show in the latencies.
#[derive(Clone, Copy)]
struct Time {
    start: Instant,
    offset: i64,
}

impl Time {
    fn now(self) -> u32 {
        (self.start.elapsed().as_micros() as i64 + self.offset) as u32
    }
}

impl Player {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, m: ClientDatagram) {
        let _ = self.conn.send_datagram(m.encode().into());
    }

    /// Sends `pose` sampled now.
    fn pose(&self, pose: &Pose, time: Time) {
        let mut s = self.state();
        s.sent += 1;
        let update = s.poses.update(pose).into();
        self.send(ClientDatagram::Pose {
            time: time.now(),
            update,
        });
    }

    /// Acknowledges what was applied since the last time.
    fn ack(&self) {
        let acks: Vec<_> = self.state().acks.drain().collect();
        if !acks.is_empty() {
            self.send(ClientDatagram::Ack { acks });
        }
    }

    /// Applies what the node sends until the connection ends.
    async fn receive(self: Arc<Self>, time: Time) {
        while let Ok(bytes) = self.conn.read_datagram().await {
            let now = time.now();
            let mut guard = self.state();
            let s = &mut *guard;
            s.heard = Some(Instant::now());
            match ServerDatagram::decode(&bytes) {
                Ok(ServerDatagram::Ack { seq }) => s.poses.ack(seq),
                Ok(ServerDatagram::Pose { player, time, update }) => {
                    s.received += 1;
                    s.bytes += bytes.len() as u64;
                    s.latencies.push(now.wrapping_sub(time));
                    if s.others.entry(player).or_default().receive(&update).is_some() {
                        s.applied += 1;
                        s.acks.insert(player, update.seq);
                    }
                }
                Ok(ServerDatagram::Voice { time, .. }) => s.voice.push(now.wrapping_sub(time)),
                Err(e) => eprintln!("load: a bad datagram: {e:?}"),
            }
        }
    }
}

/// What the node says on the control stream.
struct Reading {
    recv: quinn::RecvStream,
    buf: Vec<u8>,
}

impl Reading {
    async fn next(&mut self) -> Result<ServerControl, Error> {
        loop {
            if let Some((m, used)) = frame::decode(&self.buf).map_err(|e| format!("{e:?}"))? {
                self.buf.drain(..used);
                return Ok(m);
            }
            let mut chunk = [0u8; 4096];
            let n = self.recv.read(&mut chunk).await?.ok_or("the node closed the stream")?;
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

/// Connects one player from its own socket, as real ones are, and joins it; the first one also reads the clock.
async fn join(server: &Server, time: &mut Option<Time>) -> Result<Arc<Player>, Error> {
    let mut endpoint = quinn::Endpoint::client("127.0.0.1:0".parse()?)?;
    endpoint.set_default_client_config(dev::client_config(server.certificate.clone().into())?);
    let conn = endpoint.connect(server.addr, dev::SERVER_NAME)?.await?;
    let (mut send, recv) = conn.open_bi().await?;
    let mut control = Reading { recv, buf: Vec::new() };
    let build = "load".into();
    let hello = ClientControl::Hello {
        version: VERSION,
        build,
    };
    send.write_all(&frame::encode(&hello)).await?;
    control.next().await?;
    if time.is_none() {
        let start = Instant::now();
        send.write_all(&frame::encode(&ClientControl::Ping { time: 0 })).await?;
        let ServerControl::Pong { server, .. } = control.next().await? else {
            return Err("expected a pong".into());
        };
        let offset = server as i64 - start.elapsed().as_micros() as i64 / 2;
        *time = Some(Time { start, offset });
    }
    let instance = InstanceId(1);
    let mut key = [0; 16];
    getrandom::fill(&mut key)?;
    let key = SeatKey(key);
    send.write_all(&frame::encode(&ClientControl::Join { instance, key }))
        .await?;
    let you = match control.next().await? {
        ServerControl::Joined { you, .. } => you,
        other => return Err(format!("expected to join, got {other:?}").into()),
    };
    let (requests, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let player = Arc::new(Player {
        conn,
        requests,
        state: Mutex::default(),
    });
    tokio::spawn(player.clone().receive(time.ok_or("no clock")?));
    // Joins and leaves of the others: read, or the node closes a client whose control queue fills up.
    let listener = player.clone();
    tokio::spawn(async move {
        while let Ok(m) = control.next().await {
            if let ServerControl::Things { things } = m {
                let mut s = listener.state();
                s.told += things.len() as u64;
                if let Some(own) = things.iter().find(|t| t.owner == you) {
                    s.thing = Some(own.id);
                    assert!(
                        matches!(own.spot, Spot::Lying(_)) || matches!(own.spot, Spot::Held { by, .. } if by == you)
                    );
                }
            }
        }
    });
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if send
                .write_all(&frame::encode(&ClientControl::Thing { request }))
                .await
                .is_err()
            {
                return;
            }
        }
    });
    Ok(player)
}

/// Sends every player's poses and acknowledgements at 30 Hz, evenly spread over the period as independent players'
/// are, until `stop`. A thread of its own: Tokio's timers are as coarse as 15.6 ms on Windows.
fn drive(players: &[Arc<Player>], spacing: f32, time: Time, stop: &AtomicBool) {
    let start = Instant::now();
    let n = players.len();
    let slot = PERIOD / (2 * n as u32);
    for k in 0u32.. {
        let due = start + slot * k;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        if stop.load(Ordering::Relaxed) {
            return;
        }
        // Pose slots alternate with the acknowledgements of the player half a period away.
        let i = (k / 2) as usize % n;
        if k % 2 == 0 {
            players[i].pose(&pose(i, n, spacing, (due - start).as_secs_f32()), time);
        } else {
            players[(i + n / 2) % n].ack();
        }
    }
}

/// Sends the voices of `speakers` players, spread over the groups and over each 20 ms, until `stop`.
fn speak(players: &[Arc<Player>], speakers: usize, time: Time, stop: &AtomicBool) {
    let start = Instant::now();
    for k in 0u32.. {
        std::thread::sleep((start + FRAME / speakers as u32 * k).saturating_duration_since(Instant::now()));
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let i = k as usize % speakers;
        players[i * players.len() / speakers].send(ClientDatagram::Voice {
            seq: (k as usize / speakers) as u16,
            time: time.now(),
            frame: vec![i as u8; FRAME_BYTES],
        });
    }
}

/// Has as many players as may take a thing each, before the measurement, and then let go of it or take it again `rate` times a
/// second each, spread evenly, until `stop`.
fn play(players: &[Arc<Player>], spacing: f32, rate: f64, stop: &AtomicBool) {
    let start = Instant::now();
    let holders = &players[..players.len().min(MAX_THINGS)];
    let place = |i| Place {
        pos: pose(i, players.len(), spacing, 0.0).root,
        rot: rotation::encode([0.0, 0.0, 0.0, 1.0]),
    };
    let ask = |i: usize, take: bool| {
        let Some(thing) = holders[i].state().thing else { return };
        let offset = Goal {
            pos: Point::from_metres([0.0, -0.02, -0.06]),
            rot: rotation::encode([0.0, 0.0, 0.0, 1.0]),
        };
        let hand = Hand::Right;
        let _ = holders[i].requests.send(match take {
            true => Request::Take {
                thing,
                grip: Grip { hand, offset },
            },
            false => Request::PutDown { thing, place: place(i) },
        });
    };
    // Once the node knows where they stand.
    std::thread::sleep(WARM_UP / 4);
    for (i, p) in holders.iter().enumerate() {
        let _ = p.requests.send(Request::Spawn {
            item: 0,
            place: place(i),
        });
    }
    std::thread::sleep(WARM_UP / 4);
    (0..holders.len()).for_each(|i| ask(i, true));
    if rate == 0.0 {
        return;
    }
    for k in holders.len().. {
        let due =
            start + WARM_UP / 2 + Duration::from_secs_f64((k - holders.len()) as f64 / (rate * holders.len() as f64));
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        if stop.load(Ordering::Relaxed) {
            return;
        }
        ask(k % holders.len(), (k / holders.len()).is_multiple_of(2));
    }
}

/// UDP datagrams and bytes, headers included: from the node, to the node.
fn wire(players: &[Arc<Player>]) -> [u64; 4] {
    players.iter().fold([0; 4], |a, p| {
        let s = p.conn.stats();
        let (rx, tx) = (s.udp_rx, s.udp_tx);
        [
            a[0] + rx.datagrams,
            a[1] + rx.bytes + IP_UDP * rx.datagrams,
            a[2] + tx.datagrams,
            a[3] + tx.bytes + IP_UDP * tx.datagrams,
        ]
    })
}

async fn measure(count: usize, seconds: u64, spacing: f32, speakers: usize, things: Option<f64>) -> Result<(), Error> {
    let server = Server::start(count, things.is_some())?;
    let mut time = None;
    let mut players = Vec::new();
    for _ in 0..count {
        players.push(join(&server, &mut time).await?);
    }
    let time = time.ok_or("no players")?;
    let players: Arc<[Arc<Player>]> = players.into();
    let stop = Arc::new(AtomicBool::new(false));
    let driver = std::thread::spawn({
        let (players, stop) = (players.clone(), stop.clone());
        move || drive(&players, spacing, time, &stop)
    });
    let speech = (speakers > 0).then(|| {
        let (players, stop) = (players.clone(), stop.clone());
        std::thread::spawn(move || speak(&players, speakers.min(count), time, &stop))
    });
    let toys = things.map(|rate| {
        let (players, stop) = (players.clone(), stop.clone());
        std::thread::spawn(move || play(&players, spacing, rate, &stop))
    });
    tokio::time::sleep(WARM_UP).await;

    let cpu = server.cpu()?;
    for p in players.iter() {
        let mut s = p.state();
        (s.sent, s.received, s.applied, s.bytes, s.told) = (0, 0, 0, 0, 0);
        s.latencies.clear();
        s.voice.clear();
    }
    let (began, before) = (Instant::now(), wire(&players));
    tokio::time::sleep(Duration::from_secs(seconds)).await;
    let (took, after) = (began.elapsed().as_secs_f64(), wire(&players));
    let (mut sent, mut received, mut applied, mut bytes, mut latencies, mut voice) =
        (0, 0, 0, 0, Vec::new(), Vec::new());
    let (mut told, mut holding) = (0, 0);
    for p in players.iter() {
        let mut s = p.state();
        sent += s.sent;
        received += s.received;
        applied += s.applied;
        bytes += s.bytes;
        told += s.told;
        holding += usize::from(s.thing.is_some());
        latencies.append(&mut s.latencies);
        voice.append(&mut s.voice);
    }
    let cpu_after = server.cpu()?;
    stop.store(true, Ordering::Relaxed);
    driver.join().map_err(|_| "the driver panicked")?;
    if let Some(speech) = speech {
        speech.join().map_err(|_| "the speakers panicked")?;
    }
    if let Some(toys) = toys {
        toys.join().map_err(|_| "the players of things panicked")?;
    }
    // Which side went silent, and whether its packets were lost or not sent (#227).
    let mut ended = None;
    for (i, p) in players.iter().enumerate() {
        if let Some(reason) = p.conn.close_reason() {
            let (heard, s) = (p.state().heard.map(|t| t.elapsed()), p.conn.stats());
            eprintln!("load: player {i} ended: {reason}; last datagram {heard:?} ago; {s:?}");
            ended = Some(reason);
        }
    }
    if let Some(reason) = ended {
        return Err(format!("a player was disconnected: {reason}").into());
    }

    let rate = |i: usize| (after[i] - before[i]) as f64 / took;
    let cores = (cpu_after.0 - cpu.0) / (cpu_after.1 - cpu.1);
    let pairs = (count * (count - 1)) as f64;
    latencies.sort_unstable();
    let at = |q: f64| f64::from(latencies[((latencies.len() - 1) as f64 * q) as usize]) / 1000.0;
    println!(
        "| {count} | {:.1} | {:.1} | {:.1} % | {:.0} | {:.0} | {:.1} | {:.2} | {:.2} | {:.2} | {:.2} | {:.1} | {:.2} / {:.2} / {:.2} |",
        sent as f64 / took / count as f64,
        received as f64 / took / pairs,
        100.0 * applied as f64 / (received as f64).max(1.0),
        bytes as f64 / (received as f64).max(1.0),
        rate(0),
        received as f64 / took / rate(0),
        bytes as f64 / took / 1e6,
        rate(1) / 1e6,
        rate(3) / 1e6,
        cores,
        cores * 1000.0 / 30.0,
        at(0.5),
        at(0.95),
        at(0.99),
    );
    if things.is_some() {
        println!(
            "things: {holding}, {:.1} changes/s, {:.0} told/s to all",
            told as f64 / took / count as f64,
            told as f64 / took,
        );
    }
    if !voice.is_empty() {
        voice.sort_unstable();
        let at = |q: f64| f64::from(voice[((voice.len() - 1) as f64 * q) as usize]) / 1000.0;
        println!(
            "voice: {speakers} speakers, {:.2} heard per player, latency ms {:.2} / {:.2} / {:.2}",
            voice.len() as f64 / took / count as f64 * FRAME.as_secs_f64(),
            at(0.5),
            at(0.95),
            at(0.99),
        );
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let (mut counts, mut seconds, mut spacing, mut speakers, mut things) = (vec![20, 40, 80], 10, 8.0, 0, None);
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            // Cargo passes this one to every benchmark.
            "--bench" => {}
            "--players" => {
                let list = args.next().ok_or("--players needs a list")?;
                counts = list.split(',').map(str::parse).collect::<Result<_, _>>()?;
            }
            "--seconds" => seconds = args.next().ok_or("--seconds needs a number")?.parse()?,
            "--spacing" => spacing = args.next().ok_or("--spacing needs metres")?.parse()?,
            "--speakers" => speakers = args.next().ok_or("--speakers needs a number")?.parse()?,
            "--things" => things = Some(args.next().ok_or("--things needs changes per second")?.parse()?),
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    println!(
        "| Players | Sent/s each | Received/s per pair | Applied | B per pose | Packets/s out | Poses per packet | \
         Payload MB/s | Out MB/s | In MB/s | CPU cores | CPU ms per 1/30 s | Latency ms p50 / p95 / p99 |"
    );
    println!("|{}", " --- |".repeat(13));
    for count in counts {
        if count < 2 {
            return Err("an instance needs two players".into());
        }
        measure(count, seconds, spacing, speakers, things).await?;
    }
    Ok(())
}
