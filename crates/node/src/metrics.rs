//! What the node counts: dropped messages, bytes on the wire and tick times, and their Prometheus text.

use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use crate::validate::Counters;

/// IPv4 and UDP headers per datagram, which QUIC's own byte counts leave out.
const IP_UDP: u64 = 28;
/// Upper bounds of the tick time histogram, in microseconds; a tick may take 16.7 ms.
const TICK_BOUNDS: [u64; 7] = [100, 250, 500, 1_000, 4_000, 8_000, 16_000];

/// The node's counters since it started, shared by its connections and instances.
#[derive(Debug, Default)]
pub struct Metrics {
    /// Dropped messages by reason.
    pub dropped: Counters,
    /// Bytes to and from clients, IP and UDP headers included.
    pub sent: AtomicU64,
    /// See [`Metrics::sent`].
    pub received: AtomicU64,
    /// Bytes per second sent, over the last few seconds.
    pub egress: AtomicU64,
    /// Ticks per bucket of [`TICK_BOUNDS`], the last for longer ones, and their total nanoseconds.
    ticks: [AtomicU64; TICK_BOUNDS.len() + 1],
    tick_nanos: AtomicU64,
}

impl Metrics {
    /// Counts one instance tick that took `time`.
    pub fn tick(&self, time: Duration) {
        let bucket = TICK_BOUNDS.partition_point(|&b| time > Duration::from_micros(b));
        self.ticks[bucket].fetch_add(1, Relaxed);
        self.tick_nanos.fetch_add(time.as_nanos() as u64, Relaxed);
    }

    /// The counters in Prometheus' text format, with the numbers of open instances and seated players.
    pub fn text(&self, instances: usize, players: usize) -> String {
        let mut out = String::new();
        let mut metric = |name: &str, kind: &str, help: &str, values: &[(String, f64)]| {
            let _ = writeln!(out, "# HELP civbb_node_{name} {help}\n# TYPE civbb_node_{name} {kind}");
            for (suffix, value) in values {
                let _ = writeln!(out, "civbb_node_{name}{suffix} {value}");
            }
        };
        let one = |v: f64| [(String::new(), v)];
        let load = |a: &AtomicU64| a.load(Relaxed) as f64;
        metric("instances", "gauge", "Open instances.", &one(instances as f64));
        metric("players", "gauge", "Players in instances.", &one(players as f64));
        let help = "Bytes sent to clients, IP and UDP headers included.";
        metric("sent_bytes_total", "counter", help, &one(load(&self.sent)));
        let help = "Bytes received from clients, IP and UDP headers included.";
        metric("received_bytes_total", "counter", help, &one(load(&self.received)));
        let help = "Bytes per second sent over the last seconds, which the egress limit compares.";
        metric("egress_bytes_per_second", "gauge", help, &one(load(&self.egress)));
        let d = self.dropped.dropped();
        let dropped = [
            ("malformed", d.malformed),
            ("rate", d.rate),
            ("range", d.range),
            ("speed", d.speed),
            ("stale", d.stale),
            ("spoofed", d.spoofed),
            ("busy", d.busy),
            ("flight", d.flight),
            ("muted", d.muted),
        ]
        .map(|(reason, n)| (format!("{{reason=\"{reason}\"}}"), n as f64));
        metric("dropped_total", "counter", "Messages dropped, by reason.", &dropped);
        let mut ticks = Vec::new();
        let mut sum = 0.0;
        for (i, n) in self.ticks.iter().enumerate() {
            sum += load(n);
            let le = (TICK_BOUNDS.get(i)).map_or("+Inf".into(), |&b| (b as f64 / 1e6).to_string());
            ticks.push((format!("_bucket{{le=\"{le}\"}}"), sum));
        }
        ticks.push(("_sum".into(), load(&self.tick_nanos) / 1e9));
        ticks.push(("_count".into(), sum));
        metric("tick_seconds", "histogram", "Time an instance's tick took.", &ticks);
        out
    }
}

/// Adds one connection's traffic to the node's.
pub struct Meter {
    conn: quinn::Connection,
    sent: u64,
    received: u64,
}

impl Meter {
    /// A meter that has counted nothing of `conn` yet.
    pub fn new(conn: quinn::Connection) -> Meter {
        Meter {
            conn,
            sent: 0,
            received: 0,
        }
    }

    /// Counts what went over the wire since the last time.
    pub fn sample(&mut self, metrics: &Metrics) {
        let stats = self.conn.stats();
        let sent = stats.udp_tx.bytes + IP_UDP * stats.udp_tx.datagrams;
        let received = stats.udp_rx.bytes + IP_UDP * stats.udp_rx.datagrams;
        metrics.sent.fetch_add(sent - self.sent, Relaxed);
        metrics.received.fetch_add(received - self.received, Relaxed);
        (self.sent, self.received) = (sent, received);
    }
}
