//! Plays a recorded desk session again (ADR 0322): gives each frame its length and what was done before it, and says how far
//! the player is from where the recording has it.

use std::f32::consts::{PI, TAU};
use std::io::Write;
use std::sync::Arc;

use civbb_core::math::{length, sub};
use serde_json::Value;

use super::log::Log;
use crate::player::Player;
use crate::recording::desk::{MARK, Place, Recording, mark};
use crate::view::{Happened, Stage};

/// From this many metres on the replay shows something else than the session.
const STRAYED: f32 = 0.1;

/// A recording being played.
pub(super) struct Desk {
    recording: Arc<Recording>,
    marks: usize,
    /// When the player was first [`STRAYED`] away.
    strayed: Option<f64>,
}

impl Desk {
    pub fn new(recording: Arc<Recording>) -> Self {
        Self {
            recording,
            marks: 0,
            strayed: None,
        }
    }

    /// Does what was done before the next frame; false after the last.
    pub fn next<W: Write>(&mut self, stage: &mut Stage, log: &mut Log<W>) -> bool {
        let n = stage.frame() as usize;
        let Some(frame) = self.recording.frames.get(n) else {
            return false;
        };
        if let Some(place) = &frame.place {
            let (away, turned) = apart(place, stage.runtime().world.resource::<Player>());
            log.value("replay", "drift", away, 0.001);
            log.value("replay", "turned", turned.to_degrees(), 0.1);
            if away > STRAYED {
                self.strayed.get_or_insert(self.recording.times[n]);
            }
        }
        for happened in &frame.did {
            // Where the mouse goes would be most of the log; a button says where it was.
            if let Some((event, fields)) = told(happened) {
                log.event("input", event, &fields);
            }
            if *happened == Happened::Key(MARK, true) {
                self.marks += 1;
                log.event("client", "mark", &[("name", mark(self.marks).into())]);
            }
            stage.happens(*happened);
        }
        stage.lasts(frame.dt);
        true
    }

    /// When the replay left the recording's way, if it did.
    pub fn strayed(&self) -> Option<String> {
        let t = self.strayed?;
        Some(format!(
            "from {t:.1} s on the player is more than {STRAYED} m from where it was recorded"
        ))
    }
}

/// Metres and radians between the recorded and the played player.
fn apart(place: &Place, player: &Player) -> (f32, f32) {
    let yaw = (player.heading() - place.yaw + PI).rem_euclid(TAU) - PI;
    let turned = yaw.abs().max((player.pitch - place.pitch).abs());
    (length(sub(player.pos, place.at)), turned)
}

/// The event of the log for `happened`, as the steps write it.
pub(super) fn told(happened: &Happened) -> Option<(&'static str, Vec<(&'static str, Value)>)> {
    Some(match *happened {
        Happened::Key(code, down) => ("key", vec![("key", format!("{code:?}").into()), ("down", down.into())]),
        Happened::Button(button, down) => {
            let name = format!("{button:?}").to_lowercase();
            ("button", vec![("button", name.into()), ("down", down.into())])
        }
        Happened::Wheel(notches) => ("wheel", vec![("notches", notches.into())]),
        Happened::Focused(on) => ("focus", vec![("on", on.into())]),
        Happened::Resized(size) => ("size", vec![("to", size.to_vec().into())]),
        Happened::Cursor(_) | Happened::Motion(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_turned_aside_is_apart() {
        let mut player = Player {
            yaw: 3.0,
            aside: 0.5,
            ..Player::default()
        };
        let place = Place::from(&player);
        assert!(apart(&place, &player).1 < 1e-5);
        player.aside = 0.2;
        assert!((apart(&place, &player).1 - 0.3).abs() < 1e-5);
        // Where one looks, whichever way the body has it.
        (player.yaw, player.aside) = (3.5, 0.0);
        assert!(apart(&place, &player).1 < 1e-5);
    }
}
