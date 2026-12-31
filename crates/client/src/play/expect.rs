//! What a scenario expects (ADR 0316): reading `expect`, and judging a run's log and pictures by it.

use std::collections::BTreeMap;
use std::path::Path;

use image::RgbaImage;
use serde::Deserialize;
use serde_json::Value;

use super::clock::Clock;
use super::log::EVENTS;
use super::measure::{brightness, share};
use super::query::{Line, parse};
use super::scenario::{finite, one_of};

/// The most words or values a failure names.
const NAMED: usize = 5;

/// One entry of `expect`.
#[derive(Clone, Debug, PartialEq)]
pub struct Expect {
    name: Option<String>,
    what: What,
    span: Span,
    known: Option<u32>,
}

/// What an expectation looks at, and what has to hold of it.
#[derive(Clone, Debug, PartialEq)]
enum What {
    Key {
        who: Vec<String>,
        key: String,
        part: Option<usize>,
        test: KeyTest,
    },
    Event {
        who: Vec<String>,
        event: String,
        test: EventTest,
    },
    Bright {
        picture: String,
        area: Option<[u32; 4]>,
        test: Bounds,
    },
    Differ {
        pictures: [String; 2],
        area: Option<[u32; 4]>,
        changes: Option<f64>,
        stays: Option<f64>,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum Want {
    Number(f64),
    Word(String),
    List(Vec<f64>),
}

/// `is`, `within`, `least` and `most`.
#[derive(Clone, Debug, PartialEq)]
struct Bounds {
    is: Option<Want>,
    within: f64,
    least: Option<f64>,
    most: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Holds {
    Always,
    Once,
    Never,
}

#[derive(Clone, Debug, PartialEq)]
struct KeyTest {
    bounds: Bounds,
    holds: Holds,
    changes: Option<f64>,
    stays: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
struct EventTest {
    is: Option<f64>,
    least: Option<f64>,
    most: Option<f64>,
    apart: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
enum Moment {
    Time(f64),
    Mark(String),
}

/// `None` is the run's start or end; `at` is the same moment twice.
#[derive(Clone, Debug, PartialEq)]
struct Span {
    from: Option<Moment>,
    to: Option<Moment>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawExpect {
    name: Option<String>,
    who: Option<String>,
    key: Option<String>,
    event: Option<String>,
    part: Option<usize>,
    picture: Option<String>,
    pictures: Option<[String; 2]>,
    area: Option<[u32; 4]>,
    at: Option<toml::Value>,
    from: Option<toml::Value>,
    to: Option<toml::Value>,
    is: Option<toml::Value>,
    within: Option<f64>,
    least: Option<f64>,
    most: Option<f64>,
    holds: Option<Holds>,
    changes: Option<f64>,
    stays: Option<f64>,
    apart: Option<f64>,
    known: Option<u32>,
}

fn number(value: &toml::Value) -> Option<f64> {
    match value {
        toml::Value::Integer(n) => Some(*n as f64),
        toml::Value::Float(n) => Some(*n),
        toml::Value::Boolean(b) => Some(f64::from(u8::from(*b))),
        _ => None,
    }
}

fn want(value: &toml::Value) -> Result<Want, String> {
    let wrong = || "`is` is a number, a bool, a word or a list of numbers".to_owned();
    let finite = |n: f64| n.is_finite().then_some(n).ok_or("`is` is not a finite number");
    Ok(match value {
        toml::Value::String(word) => Want::Word(word.clone()),
        toml::Value::Array(list) => {
            let numbers = list
                .iter()
                .map(|v| finite(number(v).ok_or_else(wrong)?).map_err(Into::into));
            Want::List(numbers.collect::<Result<_, String>>()?)
        }
        other => Want::Number(finite(number(other).ok_or_else(wrong)?)?),
    })
}

fn moment(value: Option<toml::Value>, marks: &[&str]) -> Result<Option<Moment>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    if let toml::Value::String(name) = value {
        if !marks.contains(&name.as_str()) {
            return Err(format!("no step has the mark `{name}`"));
        }
        return Ok(Some(Moment::Mark(name)));
    }
    match number(&value) {
        Some(t) if t.is_finite() && t >= 0.0 => Ok(Some(Moment::Time(t))),
        _ => Err("`at`, `from` and `to` are seconds from 0, or a mark's name".into()),
    }
}

/// Everybody `who` names.
fn everybody(who: &str, avatars: usize) -> Result<Vec<String>, String> {
    let avatar = |n: usize| format!("avatar {n}");
    if who == "avatars" {
        return Ok((1..=avatars).map(avatar).collect());
    }
    if let Some(n) = who.strip_prefix("avatar ").and_then(|n| n.parse::<usize>().ok()) {
        if !(1..=avatars).contains(&n) {
            return Err(format!("there is no avatar {n}, only 1 to {avatars}"));
        }
        return Ok(vec![avatar(n)]);
    }
    if ["player", "menu", "scripts", "client", "input"].contains(&who) {
        return Ok(vec![who.into()]);
    }
    Err(format!(
        "`who` is avatars, avatar 1 to {avatars}, player, menu, scripts, client or input, not `{who}`"
    ))
}

impl RawExpect {
    /// The expectation, in a scenario of `avatars` avatars whose steps set `marks`.
    pub(super) fn checked(mut self, avatars: usize, marks: &[&str]) -> Result<Expect, String> {
        let kinds = [
            self.key.as_ref().map(|_| 0),
            self.event.as_ref().map(|_| 1),
            self.picture.as_ref().map(|_| 2),
            self.pictures.as_ref().map(|_| 3),
        ];
        let kind = one_of(kinds, "`key`, `event`, `picture`, `pictures`")?;
        let given = [
            ("part", self.part.is_some(), kind == 0),
            ("holds", self.holds.is_some(), kind == 0),
            ("within", self.within.is_some(), kind != 1 && kind != 3),
            ("changes", self.changes.is_some(), kind == 0 || kind == 3),
            ("stays", self.stays.is_some(), kind == 0 || kind == 3),
            ("is", self.is.is_some(), kind != 3),
            ("least", self.least.is_some(), kind != 3),
            ("most", self.most.is_some(), kind != 3),
            ("apart", self.apart.is_some(), kind == 1),
            ("area", self.area.is_some(), kind >= 2),
            ("who", self.who.is_some(), kind < 2),
            ("at", self.at.is_some(), kind < 2),
            ("from", self.from.is_some(), kind < 2),
            ("to", self.to.is_some(), kind < 2),
        ];
        let kind_name = ["a `key`", "an `event`", "a `picture`", "`pictures`"][kind];
        if let Some((name, ..)) = given.iter().find(|(_, given, fits)| *given && !fits) {
            return Err(format!("`{name}` does not go with {kind_name}"));
        }
        let numbers = [
            ("within", self.within),
            ("least", self.least),
            ("most", self.most),
            ("changes", self.changes),
            ("stays", self.stays),
            ("apart", self.apart),
        ];
        for (name, n) in numbers {
            finite(&[n.unwrap_or(0.0) as f32], name)?;
        }
        if self.within.is_some() && self.is.is_none() {
            return Err("`within` goes with `is`".into());
        }
        if self.within.is_some_and(|w| w < 0.0) {
            return Err("`within` is negative".into());
        }
        if self.area.is_some_and(|[_, _, w, h]| w == 0 || h == 0) {
            return Err("`area` is x, y, width, height, the last two more than 0".into());
        }
        let span = self.span(marks)?;
        let who = match &self.who {
            Some(who) => everybody(who, avatars)?,
            None if kind < 2 => return Err("`who` is missing".into()),
            None => Vec::new(),
        };
        let bounds = Bounds {
            is: self.is.as_ref().map(want).transpose()?,
            within: self.within.unwrap_or(0.0),
            least: self.least,
            most: self.most,
        };
        let bounded = bounds.is.is_some() || bounds.least.is_some() || bounds.most.is_some();
        let what = match (
            self.key.take(),
            self.event.take(),
            self.picture.take(),
            self.pictures.take(),
        ) {
            (Some(key), ..) => {
                if !bounded && self.changes.is_none() && self.stays.is_none() {
                    return Err("needs `is`, `least`, `most`, `changes` or `stays`".into());
                }
                if self.holds.is_some() && !bounded {
                    return Err("`holds` goes with `is`, `least` or `most`".into());
                }
                if self.part.is_some() && matches!(bounds.is, Some(Want::List(_))) {
                    return Err("`part` is one number, `is` a list".into());
                }
                let test = KeyTest {
                    bounds,
                    holds: self.holds.unwrap_or(Holds::Always),
                    changes: self.changes,
                    stays: self.stays,
                };
                let part = self.part;
                What::Key { who, key, part, test }
            }
            (None, Some(event), ..) => {
                if !EVENTS.contains(&event.as_str()) {
                    return Err(format!("no event is called `{event}`, only {}", EVENTS.join(", ")));
                }
                let is = match bounds.is {
                    Some(Want::Number(n)) => Some(n),
                    Some(_) => return Err("`is` of an `event` is how often it came".into()),
                    None => None,
                };
                // Without any condition: it came.
                let least = bounds.least.or((!bounded && self.apart.is_none()).then_some(1.0));
                let test = EventTest {
                    is,
                    least,
                    most: bounds.most,
                    apart: self.apart,
                };
                What::Event { who, event, test }
            }
            (None, None, Some(picture), _) => {
                if !bounded || matches!(bounds.is, Some(Want::Word(_) | Want::List(_))) {
                    return Err("a `picture` needs a number as `is`, `least` or `most`".into());
                }
                let area = self.area;
                What::Bright {
                    picture,
                    area,
                    test: bounds,
                }
            }
            (None, None, None, pictures) => {
                if self.changes.is_none() && self.stays.is_none() {
                    return Err("`pictures` needs `changes` or `stays`".into());
                }
                What::Differ {
                    pictures: pictures.unwrap_or_default(),
                    area: self.area,
                    changes: self.changes,
                    stays: self.stays,
                }
            }
        };
        if self.known == Some(0) {
            return Err("`known` is an issue's number".into());
        }
        Ok(Expect {
            name: self.name,
            what,
            span,
            known: self.known,
        })
    }

    fn span(&mut self, marks: &[&str]) -> Result<Span, String> {
        if self.at.is_some() && (self.from.is_some() || self.to.is_some()) {
            return Err("`at` is one moment, without `from` and `to`".into());
        }
        if let Some(at) = moment(self.at.take(), marks)? {
            return Ok(Span {
                from: Some(at.clone()),
                to: Some(at),
            });
        }
        let from = moment(self.from.take(), marks)?;
        let to = moment(self.to.take(), marks)?;
        if let (Some(Moment::Time(a)), Some(Moment::Time(b))) = (&from, &to)
            && a > b
        {
            return Err("`from` is after `to`".into());
        }
        Ok(Span { from, to })
    }
}

/// What the expectations of a run came to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Verdict {
    /// What does not hold.
    pub failed: Vec<Failure>,
    /// What fails as its open issue says it does.
    pub known: Vec<String>,
    /// Picture expectations of a run that has no pictures.
    pub unchecked: usize,
}

/// One thing that does not hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    /// One line.
    pub text: String,
    /// Seconds around which to look; empty when there is nothing to look at.
    pub times: Vec<f64>,
}

/// What one expectation found.
#[derive(Default)]
struct Found {
    /// What it expected and the run did otherwise.
    wrong: Vec<Failure>,
    /// What the run does not have, which `known` does not excuse.
    missing: Vec<Failure>,
}

impl Found {
    fn miss(&mut self, text: String) {
        self.missing.push(Failure {
            text,
            times: Vec::new(),
        });
    }
}

/// Seconds as a message gives them.
fn short(seconds: f64) -> f64 {
    (seconds * 100.0).round() / 100.0
}

/// A run's log, ready to be asked.
struct Run<'a> {
    clock: Clock,
    frames: u32,
    lines: Vec<Line<'a>>,
    folder: Option<&'a Path>,
}

/// A span in frames, both ends in it, and how a message says it.
struct Frames {
    from: u32,
    to: u32,
    text: String,
}

impl Run<'_> {
    fn seconds(&self, frame: u32) -> f64 {
        self.clock.time(frame)
    }

    /// Start, middle and end of a span, for what never came.
    fn around(&self, span: &Frames) -> Vec<f64> {
        let middle = span.from + (span.to - span.from) / 2;
        let mut frames = vec![span.from, middle, span.to];
        frames.dedup();
        frames.into_iter().map(|f| self.seconds(f)).collect()
    }

    /// The frame of a moment, as [`Pictures`](super::pictures) finds it for a time.
    fn frame(&self, moment: &Moment) -> Result<u32, String> {
        match moment {
            Moment::Time(t) => Ok(self.clock.frame(*t)),
            Moment::Mark(name) => {
                let mark = |l: &&Line<'_>| {
                    l.who == "client"
                        && l.name == "mark"
                        && serde_json::from_str::<Value>(l.text).is_ok_and(|v| v["name"] == name.as_str())
                };
                let line = self.lines.iter().find(mark);
                line.map(|l| l.f)
                    .ok_or_else(|| format!("the run never got to the mark `{name}`"))
            }
        }
    }

    fn span(&self, span: &Span) -> Result<Frames, String> {
        let end = |m: &Option<Moment>, default| m.as_ref().map_or(Ok(default), |m| self.frame(m));
        let (from, to) = (end(&span.from, 0)?, end(&span.to, self.frames)?);
        let said = |f: u32, m: &Option<Moment>| match m {
            Some(Moment::Mark(name)) => format!("{} s ({name})", short(self.seconds(f))),
            _ => format!("{} s", short(self.seconds(f))),
        };
        if from > self.frames {
            let ended = short(self.seconds(self.frames));
            return Err(format!("the run ended at {ended} s, before {}", said(from, &span.from)));
        }
        let to = to.min(self.frames);
        if from > to {
            return Err(format!("{} is after {}", said(from, &span.from), said(to, &span.to)));
        }
        let text = if span.from.is_some() && span.from == span.to {
            format!("at {}", said(from, &span.from))
        } else {
            format!("{} to {}", said(from, &span.from), said(to, &span.to))
        };
        Ok(Frames { from, to, text })
    }

    /// The values of `who`'s `key` by frame, the last one of each.
    fn values(&self, who: &str, key: &str) -> Vec<(u32, &Value)> {
        let mut values: Vec<(u32, &Value)> = Vec::new();
        for line in &self.lines {
            if let Some(value) = &line.value
                && line.who == who
                && line.name == key
            {
                match values.last_mut() {
                    Some(last) if last.0 == line.f => last.1 = value,
                    _ => values.push((line.f, value)),
                }
            }
        }
        values
    }

    fn key(&self, who: &[String], key: &str, part: Option<usize>, test: &KeyTest, span: &Frames, found: &mut Found) {
        // Who fails the same way shares a line.
        let mut wrong: Vec<(String, Vec<&str>, Vec<f64>)> = Vec::new();
        let mut add = |body: String, who, times: Vec<f64>| match wrong.iter_mut().find(|w| w.0 == body) {
            Some(same) => {
                same.1.push(who);
                same.2.extend(times);
            }
            None => wrong.push((body, vec![who], times)),
        };
        let named = part.map_or_else(|| key.to_owned(), |p| format!("{key} part {p}"));
        for who in who {
            let values = self.values(who, key);
            if values.is_empty() {
                let mut has: Vec<&str> = (self.lines.iter())
                    .filter(|l| l.value.is_some() && l.who == *who)
                    .map(|l| l.name.as_str())
                    .collect();
                has.sort_unstable();
                has.dedup();
                let has = if has.is_empty() { "none".into() } else { has.join(", ") };
                found.miss(format!("{who} has no key `{key}`; its keys: {has}"));
                continue;
            }
            // The value at the start is the last one written before it.
            let start = values.partition_point(|v| v.0 <= span.from).saturating_sub(1);
            let inside = values[start..].iter().take_while(|v| v.0 <= span.to);
            let mut seen = Vec::new();
            let mut lacks = None;
            for &(f, value) in inside {
                let value = match part {
                    Some(p) if !value.is_null() => match value.get(p) {
                        Some(value) => value,
                        None => {
                            lacks = Some(value);
                            break;
                        }
                    },
                    _ => value,
                };
                seen.push((f.max(span.from), value));
            }
            if let Some(value) = lacks {
                found.miss(format!("{who} {key}: {value} has no part {}", part.unwrap_or(0)));
                continue;
            }
            if seen.is_empty() {
                let body = format!("expected a value, found none yet, {}", span.text);
                add(body, who.as_str(), self.around(span));
                continue;
            }
            for (body, frame) in judge_values(key, test, &seen) {
                let times = frame.map_or_else(|| self.around(span), |f| vec![self.seconds(f)]);
                let at = frame
                    .filter(|_| span.from != span.to)
                    .map_or_else(String::new, |f| format!(" at {} s", short(self.seconds(f))));
                add(
                    body.replace("{span}", &span.text).replace("{at}", &at),
                    who.as_str(),
                    times,
                );
            }
        }
        for (body, who, mut times) in wrong {
            times.sort_by(f64::total_cmp);
            times.dedup();
            let text = format!("{} {named}: {body}", who.join(", "));
            found.wrong.push(Failure { text, times });
        }
    }

    fn event(&self, who: &[String], event: &str, test: &EventTest, span: &Frames, found: &mut Found) {
        let frames: Vec<Vec<u32>> = (who.iter())
            .map(|who| {
                let lines = self.lines.iter().filter(|l| {
                    l.value.is_none() && l.who == *who && l.name == event && (span.from..=span.to).contains(&l.f)
                });
                lines.map(|l| l.f).collect()
            })
            .collect();
        let times = |n: f64| if n == 1.0 { "" } else { " times" };
        let conditions = [
            test.is.map(|n| ("", n)),
            test.least.map(|n| ("at least ", n)),
            test.most.map(|n| ("at most ", n)),
        ];
        for (k, condition) in conditions.into_iter().enumerate() {
            let Some((word, n)) = condition else {
                continue;
            };
            let breaks = |count: usize| {
                let count = count as f64;
                match k {
                    0 => count != n,
                    1 => count < n,
                    _ => count > n,
                }
            };
            let mut counts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for (i, f) in frames.iter().enumerate().filter(|(_, f)| breaks(f.len())) {
                counts.entry(f.len()).or_default().push(i);
            }
            for (count, them) in counts {
                let names: Vec<&str> = them.iter().map(|&i| who[i].as_str()).collect();
                let anybody = count == 0 && who.len() > 1 && them.len() == who.len();
                let by = if anybody { "anybody".into() } else { names.join(", ") };
                let count_text = if count == 0 { "none".into() } else { count.to_string() };
                let expected = if word.is_empty() {
                    format!("{n}{} {event}", times(n))
                } else {
                    format!("{word}{n} {event}")
                };
                // Where there were too many, the first one too many.
                let surplus = them.iter().filter_map(|&i| frames[i].get(n.max(0.0) as usize));
                let mut at: Vec<f64> = surplus.map(|&f| self.seconds(f)).collect();
                if at.is_empty() {
                    at = self.around(span);
                }
                at.sort_by(f64::total_cmp);
                at.dedup();
                found.wrong.push(Failure {
                    text: format!("expected {expected}, found {count_text} by {by}, {}", span.text),
                    times: at,
                });
            }
        }
        let Some(apart) = test.apart else {
            return;
        };
        let without: Vec<&str> = (who.iter().zip(&frames))
            .filter(|(_, f)| f.is_empty())
            .map(|(who, _)| who.as_str())
            .collect();
        let expected = format!("expected the first {event} of each at least {apart} s apart");
        if !without.is_empty() {
            found.wrong.push(Failure {
                text: format!("{expected}, found none by {}, {}", without.join(", "), span.text),
                times: self.around(span),
            });
            return;
        }
        let mut firsts: Vec<u32> = frames.iter().filter_map(|f| f.first().copied()).collect();
        firsts.sort_unstable();
        let (first, last) = (firsts.first().copied(), firsts.last().copied());
        let lie = self.seconds(last.unwrap_or(0) - first.unwrap_or(0));
        if lie < apart - 1e-9 {
            firsts.dedup();
            found.wrong.push(Failure {
                text: format!("{expected}, found {} s, {}", short(lie), span.text),
                times: firsts.into_iter().map(|f| self.seconds(f)).collect(),
            });
        }
    }

    /// The picture called `name`, or what is wrong.
    fn picture(&self, folder: &Path, name: &str) -> Result<Result<RgbaImage, String>, String> {
        let mut files = Vec::new();
        let mut names = Vec::new();
        for line in self.lines.iter().filter(|l| l.value.is_none() && l.name == "picture") {
            let json: Value = serde_json::from_str(line.text).map_err(|e| e.to_string())?;
            let file = json["file"].as_str().unwrap_or_default().to_owned();
            let stem = file.strip_suffix(".png").and_then(|f| f.split_once('-'));
            if let Some((_, stem)) = stem {
                if stem == name {
                    files.push(file.clone());
                }
                names.push(stem.to_owned());
            }
        }
        Ok(match files.as_slice() {
            [file] => {
                let path = folder.join(file);
                let image = image::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                Ok(image.to_rgba8())
            }
            [] => {
                let there = if names.is_empty() {
                    "none".into()
                } else {
                    names.join(", ")
                };
                Err(format!("no picture `{name}`; there are: {there}"))
            }
            _ => Err(format!("{} pictures are called `{name}`", files.len())),
        })
    }

    fn pictures(&self, what: &What, folder: &Path, found: &mut Found) -> Result<(), String> {
        let wrong = match what {
            What::Bright { picture, area, test } => {
                let light = match self.picture(folder, picture)? {
                    Ok(image) => brightness(&image, *area),
                    Err(why) => Err(why),
                };
                match light {
                    Ok(light) => {
                        let value = Value::from(light);
                        let what = format!("brightness of `{picture}`: expected {}", test.said());
                        (!test.holds("", &value)).then(|| format!("{what}, found {light:.4}"))
                    }
                    Err(why) => {
                        found.miss(why);
                        return Ok(());
                    }
                }
            }
            What::Differ {
                pictures: [a, b],
                area,
                changes,
                stays,
            } => {
                let shared = match (self.picture(folder, a)?, self.picture(folder, b)?) {
                    (Ok(a), Ok(b)) => share(&a, &b, *area),
                    (Err(why), _) | (_, Err(why)) => Err(why),
                };
                let share = match shared {
                    Ok(share) => share,
                    Err(why) => {
                        found.miss(why);
                        return Ok(());
                    }
                };
                let changed = changes.filter(|&n| share <= n).map(|n| format!("more than {n}"));
                let stayed = stays.filter(|&n| share > n).map(|n| format!("at most {n}"));
                let expected: Vec<String> = changed.into_iter().chain(stayed).collect();
                (!expected.is_empty()).then(|| {
                    let expected = expected.join(" and ");
                    format!("`{a}` and `{b}`: expected {expected} of the pixels to differ, found {share:.4}")
                })
            }
            What::Key { .. } | What::Event { .. } => None,
        };
        found.wrong.extend(wrong.map(|text| Failure {
            text,
            times: Vec::new(),
        }));
        Ok(())
    }
}

/// How far apart two values are; words that differ are further than any number. Degrees of `yaw` go round.
fn distance(key: &str, a: &Value, b: &Value) -> f64 {
    let numbers = |a: f64, b: f64| {
        let d = a - b;
        if key == "yaw" {
            (d - 360.0 * (d / 360.0).round()).abs()
        } else {
            d.abs()
        }
    };
    match (a.as_f64(), b.as_f64(), a.as_array(), b.as_array()) {
        (Some(a), Some(b), ..) => numbers(a, b),
        (.., Some(a), Some(b)) if a.len() == b.len() => {
            a.iter().zip(b).map(|(a, b)| distance(key, a, b)).fold(0.0, f64::max)
        }
        _ if a == b => 0.0,
        _ => f64::INFINITY,
    }
}

/// Room for what a number loses as text.
const EPSILON: f64 = 1e-9;

impl Bounds {
    /// Whether a value fits them all; null fits none.
    fn holds(&self, key: &str, value: &Value) -> bool {
        let is = self.is.as_ref().is_none_or(|want| {
            let want = match want {
                Want::Number(n) => Value::from(*n),
                Want::Word(w) => Value::from(w.as_str()),
                Want::List(l) => Value::from(l.clone()),
            };
            distance(key, value, &want) <= self.within + EPSILON
        });
        let least = self
            .least
            .is_none_or(|n| value.as_f64().is_some_and(|v| v >= n - EPSILON));
        let most = self
            .most
            .is_none_or(|n| value.as_f64().is_some_and(|v| v <= n + EPSILON));
        !value.is_null() && is && least && most
    }

    fn said(&self) -> String {
        let is = self.is.as_ref().map(|want| {
            let want = match want {
                Want::Number(n) => n.to_string(),
                Want::Word(w) => Value::from(w.as_str()).to_string(),
                Want::List(l) => format!("{l:?}"),
            };
            match self.within {
                0.0 => want,
                within => format!("{want} within {within}"),
            }
        });
        let least = self.least.map(|n| format!("at least {n}"));
        let most = self.most.map(|n| format!("at most {n}"));
        let all: Vec<String> = [is, least, most].into_iter().flatten().collect();
        all.join(" and ")
    }
}

/// What the values of a span, each from its frame on, do wrong: a body with `{span}` and `{at}` to fill in, and the
/// frame where it broke, `None` for what never came.
fn judge_values(key: &str, test: &KeyTest, seen: &[(u32, &Value)]) -> Vec<(String, Option<u32>)> {
    let mut wrong = Vec::new();
    let bounds = &test.bounds;
    if bounds.is.is_some() || bounds.least.is_some() || bounds.most.is_some() {
        let fits = |v: &&(u32, &Value)| bounds.holds(key, v.1);
        let said = bounds.said();
        match test.holds {
            Holds::Always => {
                if let Some((f, value)) = seen.iter().find(|v| !fits(v)) {
                    wrong.push((format!("expected {said} {{span}}, found {value}{{at}}"), Some(*f)));
                }
            }
            Holds::Never => {
                if let Some((f, value)) = seen.iter().find(fits) {
                    wrong.push((format!("expected never {said} {{span}}, found {value}{{at}}"), Some(*f)));
                }
            }
            Holds::Once => {
                if !seen.iter().any(|v| fits(&v)) {
                    let there = there(seen);
                    wrong.push((format!("expected {said} once {{span}}, found only {there}"), None));
                }
            }
        }
    }
    let Some(&(_, start)) = seen.first() else {
        return wrong;
    };
    if let Some(n) = test.changes {
        let far = |v: &(u32, &Value)| !v.1.is_null() && distance(key, v.1, start) > n + EPSILON;
        if start.is_null() {
            wrong.push((format!("expected a change of more than {n} {{span}}, found null"), None));
        } else if !seen.iter().any(far) {
            let there = there(seen);
            wrong.push((
                format!("expected a change of more than {n} {{span}}, found only {there}"),
                None,
            ));
        }
    }
    if let Some(n) = test.stays {
        let gone = |v: &&(u32, &Value)| v.1.is_null() || distance(key, v.1, start) > n + EPSILON;
        if let Some((f, value)) = seen.iter().find(gone) {
            let body = format!("expected to stay within {n} of {start} {{span}}, found {value}{{at}}");
            wrong.push((body, Some(*f)));
        }
    }
    wrong
}

/// The range of the numbers there were, or the first values.
fn there(seen: &[(u32, &Value)]) -> String {
    let numbers: Option<Vec<f64>> = seen.iter().map(|v| v.1.as_f64()).collect();
    if let Some(numbers) = numbers {
        let least = numbers.iter().copied().fold(f64::INFINITY, f64::min);
        let most = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        return if least == most {
            least.to_string()
        } else {
            format!("{least}..{most}")
        };
    }
    let mut words: Vec<String> = Vec::new();
    for (_, value) in seen {
        let word = value.to_string();
        if words.len() < NAMED && !words.contains(&word) {
            words.push(word);
        }
    }
    words.join(", ")
}

/// Judges a run of `frames` frames on `clock` by its `log` and the pictures in `folder`; a run without one, in
/// a window, has its picture expectations counted as unchecked.
pub fn judge(
    expect: &[Expect],
    log: &str,
    frames: u32,
    clock: impl Into<Clock>,
    folder: Option<&Path>,
) -> Result<Verdict, String> {
    let (_, lines) = parse(log)?;
    let run = Run {
        clock: clock.into(),
        frames,
        lines,
        folder,
    };
    let mut verdict = Verdict::default();
    for (k, expect) in expect.iter().enumerate() {
        let label = match &expect.name {
            Some(name) => format!("expect {} ({name})", k + 1),
            None => format!("expect {}", k + 1),
        };
        let mut found = Found::default();
        match &expect.what {
            What::Key { who, key, part, test } => match run.span(&expect.span) {
                Ok(span) => run.key(who, key, *part, test, &span, &mut found),
                Err(why) => found.miss(why),
            },
            What::Event { who, event, test } => match run.span(&expect.span) {
                Ok(span) => run.event(who, event, test, &span, &mut found),
                Err(why) => found.miss(why),
            },
            pictures => match run.folder {
                Some(folder) => run.pictures(pictures, folder, &mut found)?,
                None => {
                    verdict.unchecked += 1;
                    continue;
                }
            },
        }
        let labelled = |f: Failure| Failure {
            text: format!("{label}: {}", f.text),
            ..f
        };
        match expect.known {
            None => {
                let all = found.missing.into_iter().chain(found.wrong);
                verdict.failed.extend(all.map(labelled));
            }
            Some(issue) if !found.missing.is_empty() => {
                verdict.failed.extend(found.missing.into_iter().map(labelled));
                let still = found.wrong.into_iter().map(labelled);
                verdict
                    .known
                    .extend(still.map(|f| format!("known #{issue}: {}", f.text)));
            }
            Some(issue) if found.wrong.is_empty() => verdict.failed.push(Failure {
                text: format!("{label}: #{issue} seems fixed: take `known` out"),
                times: Vec::new(),
            }),
            Some(issue) => {
                let still = found.wrong.into_iter().map(labelled);
                verdict
                    .known
                    .extend(still.map(|f| format!("known #{issue}: {}", f.text)));
            }
        }
    }
    Ok(verdict)
}
