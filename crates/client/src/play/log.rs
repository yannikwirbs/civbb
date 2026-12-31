//! The log of a run (ADR 0312): JSON lines of values, written when they change, and of events.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{self, Write};

use serde_json::Value;

use super::clock::Clock;

/// The events an expectation can ask for, beside those of the steps; who writes a new one adds it here.
pub(super) const EVENTS: [&str; 13] = [
    "blink", "line", "trouble", "picture", "film", "error", "key", "cursor", "motion", "wheel", "button", "focus",
    "size",
];

/// What the first line says was played.
#[derive(Clone, Debug)]
pub struct Header {
    /// The scenario's name.
    pub scenario: String,
    /// Frames a second; 0 where a recording says how long each lasts.
    pub rate: u32,
    /// The run's seed.
    pub seed: u64,
    /// The avatars as the scenario names them.
    pub avatars: Vec<String>,
}

/// What a value can be.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen<'a> {
    /// A number; bools are 0 or 1.
    Number(f32),
    /// A word.
    Word(Cow<'a, str>),
    /// A list of numbers.
    List(Cow<'a, [f32]>),
    /// Nothing.
    Null,
}

impl From<f32> for Seen<'_> {
    fn from(v: f32) -> Self {
        Seen::Number(v)
    }
}

impl From<bool> for Seen<'_> {
    fn from(v: bool) -> Self {
        Seen::Number(f32::from(u8::from(v)))
    }
}

impl<'a> From<&'a str> for Seen<'a> {
    fn from(v: &'a str) -> Self {
        Seen::Word(Cow::Borrowed(v))
    }
}

impl From<String> for Seen<'_> {
    fn from(v: String) -> Self {
        Seen::Word(Cow::Owned(v))
    }
}

impl<'a> From<&'a [f32]> for Seen<'a> {
    fn from(v: &'a [f32]) -> Self {
        Seen::List(Cow::Borrowed(v))
    }
}

impl<'a, T: Into<Seen<'a>>> From<Option<T>> for Seen<'a> {
    fn from(v: Option<T>) -> Self {
        v.map_or(Seen::Null, Into::into)
    }
}

impl Seen<'_> {
    /// Whether `self` is within `tolerance` of `last`.
    fn near(&self, last: &Seen<'_>, tolerance: f32) -> bool {
        let near = |a: f32, b: f32| a == b || (a.is_nan() && b.is_nan()) || (a - b).abs() <= tolerance;
        match (self, last) {
            (Seen::Number(a), Seen::Number(b)) => near(*a, *b),
            (Seen::List(a), Seen::List(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| near(*a, *b)),
            _ => self == last,
        }
    }

    fn owned(self) -> Seen<'static> {
        match self {
            Seen::Number(v) => Seen::Number(v),
            Seen::Word(w) => Seen::Word(Cow::Owned(w.into_owned())),
            Seen::List(l) => Seen::List(Cow::Owned(l.into_owned())),
            Seen::Null => Seen::Null,
        }
    }

    fn json(&self, tolerance: f32) -> String {
        match self {
            Seen::Number(v) => number(*v, tolerance).to_string(),
            Seen::Word(w) => Value::from(w.as_ref()).to_string(),
            Seen::List(l) => Value::Array(l.iter().map(|&v| number(v, tolerance)).collect()).to_string(),
            Seen::Null => "null".into(),
        }
    }
}

/// `v` rounded to the digits of `tolerance`; without one, as short as an `f32` is written. What JSON has no number
/// for is a word.
fn number(v: f32, tolerance: f32) -> Value {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf" } else { "-inf" }.into();
    }
    let t = f64::from(tolerance);
    let digits = (0..9).find(|&d| {
        let scaled = t * 10f64.powi(d);
        scaled >= 0.5 && (scaled - scaled.round()).abs() < 1e-4
    });
    let rounded = match digits {
        Some(d) => (f64::from(v) * 10f64.powi(d)).round() / 10f64.powi(d),
        None => v.to_string().parse().unwrap_or(f64::from(v)),
    };
    // -0 as 0.
    Value::from(rounded + 0.0)
}

/// Writes a run's log to `W`. A write that fails is said by [`Log::finish`].
pub struct Log<W: Write> {
    out: W,
    frame: u32,
    time: f64,
    /// The value last written, per who and key.
    last: BTreeMap<String, BTreeMap<String, Seen<'static>>>,
    failed: Option<io::Error>,
}

impl<W: Write> Log<W> {
    /// A log into `out`, at frame 0.
    pub fn new(out: W) -> Self {
        Self {
            out,
            frame: 0,
            time: 0.0,
            last: BTreeMap::new(),
            failed: None,
        }
    }

    /// Writes the first line.
    pub fn begin(&mut self, header: &Header) {
        let line = format!(
            "{{\"format\":1,\"scenario\":{},\"rate\":{},\"seed\":{},\"avatars\":{}}}",
            Value::from(header.scenario.as_str()),
            header.rate,
            header.seed,
            Value::from(header.avatars.clone()),
        );
        self.line(&line);
    }

    /// What follows happened in `frame` of `rate` a second.
    pub fn at(&mut self, frame: u32, rate: u32) {
        self.at_time(frame, Clock::Rate(rate).time(frame));
    }

    /// What follows happened in `frame`, `seconds` after the start.
    pub fn at_time(&mut self, frame: u32, seconds: f64) {
        self.frame = frame;
        self.time = (seconds * 1e4).round() / 1e4;
    }

    /// Writes `who`'s value of `key` if it is further than `tolerance` from the one written last, or there is none.
    pub fn value<'a>(&mut self, who: &str, key: &str, value: impl Into<Seen<'a>>, tolerance: f32) {
        let value = value.into();
        let last = self.last.get(who).and_then(|k| k.get(key));
        if last.is_some_and(|last| value.near(last, tolerance)) {
            return;
        }
        let line = format!(
            "{},\"key\":{},\"value\":{}}}",
            self.start(who),
            Value::from(key),
            value.json(tolerance)
        );
        self.line(&line);
        let keys = self.last.entry(who.into()).or_default();
        keys.insert(key.into(), value.owned());
    }

    /// Writes that `event` happened to `who`, with `fields` in this order.
    pub fn event(&mut self, who: &str, event: &str, fields: &[(&str, Value)]) {
        let mut line = format!("{},\"event\":{}", self.start(who), Value::from(event));
        for (name, value) in fields {
            line.push_str(&format!(",{}:{value}", Value::from(*name)));
        }
        line.push('}');
        self.line(&line);
    }

    /// The writer, all flushed; the first failure if there was one.
    pub fn finish(mut self) -> io::Result<W> {
        match self.failed {
            Some(e) => Err(e),
            None => self.out.flush().map(|()| self.out),
        }
    }

    fn start(&self, who: &str) -> String {
        format!(
            "{{\"f\":{},\"t\":{},\"who\":{}",
            self.frame,
            Value::from(self.time),
            Value::from(who)
        )
    }

    fn line(&mut self, line: &str) {
        if self.failed.is_none() {
            self.failed = writeln!(self.out, "{line}").err();
        }
    }
}
