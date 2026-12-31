//! Reading `expect` (ADR 0316): one entry of a scenario's file into an [`Expect`].

use serde::Deserialize;

use super::super::diff;
use super::super::log::EVENTS;
use super::super::scenario::{finite, one_of};
use super::{Bounds, EventTest, Expect, Holds, KeyTest, Moment, Span, Want, What};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::play) struct RawExpect {
    name: Option<String>,
    who: Option<String>,
    key: Option<String>,
    event: Option<String>,
    part: Option<usize>,
    picture: Option<String>,
    pictures: Option<[String; 2]>,
    diff: Option<String>,
    mesh: Option<String>,
    material: Option<String>,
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

/// The avatars `who` of a `diff` names, or the world.
fn seen(who: &str, avatars: usize) -> Result<Vec<String>, String> {
    if who == "world" {
        return Ok(vec![who.into()]);
    }
    let found = everybody(who, avatars).ok();
    let found = found.filter(|_| who.starts_with("avatar"));
    found.ok_or_else(|| format!("`who` of a `diff` is world, avatars or avatar 1 to {avatars}, not `{who}`"))
}

impl RawExpect {
    /// The expectation, in a scenario of `avatars` avatars whose steps set `marks` and that compares `diffs`.
    pub(in crate::play) fn checked(mut self, avatars: usize, marks: &[&str], diffs: &[&str]) -> Result<Expect, String> {
        let kinds = [
            self.key.as_ref().map(|_| 0),
            self.event.as_ref().map(|_| 1),
            self.picture.as_ref().map(|_| 2),
            self.pictures.as_ref().map(|_| 3),
            self.diff.as_ref().map(|_| 4),
        ];
        let kind = one_of(kinds, "`key`, `event`, `picture`, `pictures`, `diff`")?;
        let given = [
            ("part", self.part.is_some(), kind == 0),
            ("holds", self.holds.is_some(), kind == 0),
            ("within", self.within.is_some(), kind == 0 || kind == 2),
            ("changes", self.changes.is_some(), kind == 0 || kind == 3),
            ("stays", self.stays.is_some(), kind == 0 || kind == 3),
            ("is", self.is.is_some(), kind < 3),
            ("least", self.least.is_some(), kind != 3),
            ("most", self.most.is_some(), kind != 3),
            ("apart", self.apart.is_some(), kind == 1),
            ("area", self.area.is_some(), kind == 2 || kind == 3),
            ("who", self.who.is_some(), kind < 2 || kind == 4),
            ("mesh", self.mesh.is_some(), kind == 4),
            ("material", self.material.is_some(), kind == 4),
            ("at", self.at.is_some(), kind < 2),
            ("from", self.from.is_some(), kind < 2),
            ("to", self.to.is_some(), kind < 2),
        ];
        let kind_name = ["a `key`", "an `event`", "a `picture`", "`pictures`", "a `diff`"][kind];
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
            Some(who) if kind == 4 => seen(who, avatars)?,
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
            self.diff.take(),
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
            (None, None, Some(picture), ..) => {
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
            (.., Some(name)) => {
                if !diffs.contains(&name.as_str()) {
                    let there = if diffs.is_empty() {
                        "none".into()
                    } else {
                        diffs.join(", ")
                    };
                    return Err(format!("no difference is called `{name}`; there are: {there}"));
                }
                if !bounded {
                    return Err("a `diff` needs `least` or `most`".into());
                }
                What::Diff(diff::Test {
                    name,
                    who,
                    mesh: self.mesh.take(),
                    material: self.material.take(),
                    least: bounds.least,
                    most: bounds.most,
                })
            }
            (None, None, None, pictures, None) => {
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
