//! Questions to a run's log (ADR 0312): a summary, the lines a filter keeps, or what changed in a span.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde_json::Value;

/// How many times of one event the summary names.
const TIMES: usize = 8;

/// The events that say a run went wrong.
const BAD: [&str; 3] = ["failed", "error", "trouble"];

/// One line of a log after the first.
pub(super) struct Line<'a> {
    pub(super) text: &'a str,
    /// The frame.
    pub(super) f: u32,
    t: f64,
    pub(super) who: String,
    /// The key of a value, or the event.
    pub(super) name: String,
    pub(super) value: Option<Value>,
}

#[derive(Default)]
struct Filter {
    who: Option<String>,
    span: Option<(f64, f64)>,
    words: Vec<String>,
}

impl Filter {
    fn has(&self, line: &Line<'_>) -> bool {
        self.who.as_ref().is_none_or(|w| *w == line.who) && self.words.iter().all(|w| line.name.contains(w))
    }

    fn within(&self, t: f64) -> bool {
        self.span.is_none_or(|(a, b)| a <= t && t <= b)
    }
}

/// Answers `args` about `log`. Without any: the first line, the last time, what went wrong, and per who its events and
/// the range of its numbers. `avatar=2`, `who=player`, `a..b` (seconds) and words that the key or event contains keep
/// the lines that fit them all; `changed` says per key what it was and became in the span.
pub fn query(log: &str, args: &[String]) -> Result<String, String> {
    let mut filter = Filter::default();
    let mut changed = false;
    for arg in args {
        if let Some(n) = arg.strip_prefix("avatar=") {
            filter.who = Some(format!("avatar {n}"));
        } else if let Some(who) = arg.strip_prefix("who=") {
            filter.who = Some(who.into());
        } else if arg == "changed" {
            changed = true;
        } else if let Some((a, b)) = arg.split_once("..") {
            let time = |s: &str| s.parse::<f64>().map_err(|_| format!("{arg}: not a span of seconds"));
            filter.span = Some((time(a)?, time(b)?));
        } else {
            filter.words.push(arg.clone());
        }
    }
    let (header, lines) = parse(log)?;
    Ok(if changed {
        changes(&lines, &filter)
    } else if args.is_empty() {
        summary(header, &lines)
    } else {
        let kept = lines.iter().filter(|l| filter.has(l) && filter.within(l.t));
        kept.map(|l| format!("{}\n", l.text)).collect()
    })
}

/// The first line of a log, and the others.
pub(super) fn parse(log: &str) -> Result<(&str, Vec<Line<'_>>), String> {
    let mut header = "";
    let mut lines = Vec::new();
    for (k, text) in log.lines().enumerate() {
        let wrong = |e: &str| format!("line {}: {e}", k + 1);
        let json: Value = serde_json::from_str(text).map_err(|e| wrong(&e.to_string()))?;
        if k == 0 {
            if json["format"] != 1 {
                return Err(wrong("not a log of format 1"));
            }
            header = text;
            continue;
        }
        let f = json["f"].as_u64().and_then(|f| u32::try_from(f).ok());
        let (Some(f), Some(t), Some(who)) = (f, json["t"].as_f64(), json["who"].as_str()) else {
            return Err(wrong("has no `f`, `t` or `who`"));
        };
        let (name, value) = match (json["key"].as_str(), json["event"].as_str()) {
            (Some(key), _) => (key, Some(json["value"].clone())),
            (None, Some(event)) => (event, None),
            _ => return Err(wrong("has neither `key` nor `event`")),
        };
        lines.push(Line {
            text,
            f,
            t,
            who: who.into(),
            name: name.into(),
            value,
        });
    }
    Ok((header, lines))
}

#[derive(Default)]
struct Who<'a> {
    events: BTreeMap<&'a str, Vec<f64>>,
    ranges: BTreeMap<&'a str, (f64, f64)>,
}

fn summary(header: &str, lines: &[Line<'_>]) -> String {
    let mut out = format!("{header}\n");
    let _ = writeln!(out, "last t {}", lines.last().map_or(0.0, |l| l.t));
    let mut whos: BTreeMap<&str, Who<'_>> = BTreeMap::new();
    for line in lines {
        let who = whos.entry(&line.who).or_default();
        match &line.value {
            None => {
                if BAD.contains(&line.name.as_str()) {
                    let _ = writeln!(out, "{}", line.text);
                }
                who.events.entry(&line.name).or_default().push(line.t);
            }
            Some(value) => {
                if let Some(v) = value.as_f64() {
                    let range = who.ranges.entry(&line.name).or_insert((v, v));
                    *range = (range.0.min(v), range.1.max(v));
                }
            }
        }
    }
    for (name, who) in whos {
        let _ = writeln!(out, "{name}:");
        for (event, times) in who.events {
            let first: Vec<String> = times.iter().take(TIMES).map(f64::to_string).collect();
            let more = if times.len() > TIMES { " ..." } else { "" };
            let _ = writeln!(out, "  {event} x{} at {}{more}", times.len(), first.join(" "));
        }
        for (key, (least, most)) in who.ranges {
            let _ = writeln!(out, "  {key} {least}..{most}");
        }
    }
    out
}

/// A key's value before a span and at its end.
type Change<'a> = (Option<&'a Value>, Option<&'a Value>);

/// Per who and key with a line in the span: the value before it and the one at its end.
fn changes(lines: &[Line<'_>], filter: &Filter) -> String {
    let (from, to) = filter.span.unwrap_or((0.0, f64::INFINITY));
    let mut keys: BTreeMap<(&str, &str), Change<'_>> = BTreeMap::new();
    for line in lines.iter().filter(|l| filter.has(l) && l.t <= to) {
        let Some(value) = &line.value else {
            continue;
        };
        let (before, after) = keys.entry((&line.who, &line.name)).or_default();
        if line.t <= from {
            *before = Some(value);
        } else {
            *after = Some(value);
        }
    }
    let mut out = String::new();
    for ((who, key), (before, after)) in keys {
        if let Some(after) = after {
            let before = before.map_or_else(|| "-".into(), Value::to_string);
            let _ = writeln!(out, "{who} {key}: {before} -> {after}");
        }
    }
    out
}
