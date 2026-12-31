//! Things to do in the headset, on a board beside the player (ADR 0319): each is ticked off by doing it, by its time running
//! out, or by a click of the right stick, which ticks off any.

use bevy_ecs::prelude::*;
use civbb_core::math::{add, cross, normalize, scale, sub};
use civbb_core::schedule::Dt;
use civbb_ui::draw::{DrawList, Texture};
use civbb_ui::text::Text;
use civbb_xr::Pulse;
use serde::Deserialize;

use crate::extract::Camera;
use crate::menu::{ExpressionMenu, Overlay};
use crate::mirror::Mirror;
use crate::nameplates::Plate;
use crate::player::{Player, Posture};
use crate::scripts::Scripts;
use crate::voice;
use crate::vr::{Haptics, HeadsetPoses};

/// The board's width, its margin, and its letters' heights, in the atlas's pixels in which it is laid out.
const WIDTH: f32 = 960.0;
const MARGIN: f32 = 30.0;
const TITLE: f32 = 44.0;
const BODY: f32 = 36.0;
/// Metres to a pixel.
const PIXEL: f32 = 0.0008;
/// Metres from the eyes to the board's middle: ahead, to the left and down.
const PLACE: [f32; 3] = [1.2, 0.8, 0.1];
/// How many quests are shown before and after the one to do.
const AROUND: [usize; 2] = [2, 3];
/// What a hand feels when one is ticked off.
const TICKED: Pulse = Pulse {
    seconds: 0.1,
    frequency: 0.0,
    amplitude: 0.7,
};

const WHITE: [f32; 4] = [1.0; 4];
const GREY: [f32; 4] = [0.6, 0.6, 0.6, 1.0];
const GREEN: [f32; 4] = [0.3, 0.9, 0.4, 1.0];

/// What ticks a quest off by itself, once it begins while the quest is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Done {
    Crouch,
    Fly,
    /// A hand takes something of the world's.
    Hold,
    Jump,
    Menu,
    Mirror,
    Sit,
}

/// One thing to do.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Quest {
    name: String,
    /// More about it, shown while it is on.
    how: String,
    done: Option<Done>,
    /// Ticked off after so long.
    seconds: Option<f32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    quest: Vec<Quest>,
}

/// The quests and how far the player is.
#[derive(Resource, Clone, Debug)]
pub struct Quests {
    all: Vec<Quest>,
    /// The one to do.
    on: usize,
    /// For how long it has been.
    passed: f32,
    /// What ticks it off was seen not to be so: what held before does not count.
    armed: bool,
    /// Ticked off since [`Quests::news`] was asked.
    news: Vec<String>,
    /// The board, and what it was laid out for: the quest, its seconds left and the [`Text::generation`].
    board: Option<((usize, u32, u64), Plate)>,
}

impl Quests {
    /// The quests in `text`, TOML with a `[[quest]]` for each.
    pub fn read(text: &str) -> Result<Self, String> {
        let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
        Ok(Self {
            all: file.quest,
            on: 0,
            passed: 0.0,
            armed: false,
            news: Vec::new(),
            board: None,
        })
    }

    /// The name of the one to do; `None` when all are done.
    pub fn current(&self) -> Option<&str> {
        self.all.get(self.on).map(|q| q.name.as_str())
    }

    /// Those ticked off since the last call.
    pub(crate) fn news(&mut self) -> Vec<String> {
        std::mem::take(&mut self.news)
    }

    /// `dt` seconds pass, the stick is `clicked` or not and `is` says what the player does: whether one is ticked off.
    fn step(&mut self, dt: f32, clicked: bool, is: impl Fn(Done) -> bool) -> bool {
        let Some(quest) = self.all.get(self.on) else {
            return false;
        };
        self.passed += dt;
        let does = quest.done.is_some_and(is);
        let did = does && self.armed;
        self.armed |= !does;
        let done = clicked || did || quest.seconds.is_some_and(|s| self.passed >= s);
        if done {
            self.news.push(quest.name.clone());
            (self.on, self.passed, self.armed) = (self.on + 1, 0.0, false);
        }
        done
    }

    /// The seconds the one to do still takes, whole; 0 for one without a time.
    fn left(&self) -> u32 {
        let seconds = self.all.get(self.on).and_then(|q| q.seconds);
        seconds.map_or(0, |s| (s - self.passed).max(0.0).ceil() as u32)
    }

    /// The board around the origin, y down.
    fn draw(&self, text: &mut Text) -> DrawList {
        let mut list = DrawList::default();
        let inner = WIDTH - 2.0 * MARGIN;
        let current = self.all.get(self.on);
        let how = current.map_or("Take the headset off and tell the session.".into(), |q| {
            let left = self.left();
            match (q.seconds, q.done) {
                (Some(_), _) => format!("{} ({left} s)", q.how),
                (None, Some(_)) => q.how.clone(),
                (None, None) => format!("{} Then click the right stick.", q.how),
            }
        });
        let how_height = text.height(&how, inner, BODY);
        let shown = self.on.saturating_sub(AROUND[0])..(self.on + AROUND[1] + 1).min(self.all.len());
        let row = TITLE * 1.4;
        let height = 2.0 * MARGIN + row * (shown.len() + 1) as f32 + how_height + BODY;
        let mut y = -height / 2.0;
        let min = [-WIDTH / 2.0, y];
        list.rect(
            min,
            [WIDTH / 2.0, -y],
            [0.0; 2],
            [0.0; 2],
            [0.0, 0.0, 0.0, 0.7],
            Texture::None,
        );
        y += MARGIN + row / 2.0;
        let left = MARGIN - WIDTH / 2.0;
        let head = match current {
            Some(_) => format!("Quests: {} of {} done", self.on, self.all.len()),
            None => "All quests done!".into(),
        };
        text.line(&mut list, &head, 0, [left, y], inner, TITLE, GREEN);
        y += row;
        for k in shown {
            let color = match k.cmp(&self.on) {
                std::cmp::Ordering::Less => GREEN,
                std::cmp::Ordering::Equal => WHITE,
                std::cmp::Ordering::Greater => GREY,
            };
            // The box, and its tick.
            let [a, b, c, d] =
                [[0.0, -14.0], [28.0, -14.0], [28.0, 14.0], [0.0, 14.0]].map(|[x, dy]| [left + x, y + dy]);
            for (from, to) in [(a, b), (b, c), (c, d), (d, a)] {
                list.line(from, to, 3.0, color);
            }
            if k < self.on {
                list.line([left + 5.0, y], [left + 12.0, y + 8.0], 5.0, color);
                list.line([left + 12.0, y + 8.0], [left + 25.0, y - 9.0], 5.0, color);
            }
            text.line(
                &mut list,
                &self.all[k].name,
                0,
                [left + 48.0, y],
                inner - 48.0,
                TITLE,
                color,
            );
            y += row;
            if k == self.on {
                let middle = y - row / 2.0 + (how_height + BODY / 2.0) / 2.0;
                text.label(&mut list, &how, [0.0, middle], inner, BODY, WHITE);
                y += how_height + BODY;
            }
        }
        if current.is_none() {
            text.label(
                &mut list,
                &how,
                [0.0, y - row / 2.0 + how_height / 2.0],
                inner,
                BODY,
                WHITE,
            );
        }
        list
    }
}

/// The system of `Extract` that ticks off what is done and hangs the board to the left of where the body faces.
pub(crate) fn quests_system(
    (mut quests, dt): (ResMut<Quests>, Res<Dt>),
    (player, scripts, mirror): (Res<Player>, Option<Res<Scripts>>, Option<Res<Mirror>>),
    (menu, overlay): (Option<ResMut<ExpressionMenu>>, Option<ResMut<Overlay>>),
    (camera, headset, haptics): (Res<Camera>, Res<HeadsetPoses>, Option<ResMut<Haptics>>),
) {
    let (Some(mut menu), Some(mut overlay)) = (menu, overlay) else {
        return;
    };
    overlay.quests = None;
    // The avatar is not there yet, or its letters are not.
    if player.island.is_none() || menu.glyphs().is_none() {
        return;
    }
    let ticked = quests.step(dt.0, headset.0.clicks[1], |done| match done {
        Done::Crouch => player.posture != Posture::Standing,
        Done::Fly => player.flying,
        Done::Hold => (scripts.as_ref()).is_some_and(|s| (0..2).any(|h| s.holds(h).is_some())),
        Done::Jump => headset.0.jump,
        Done::Menu => menu.radial.is_open(),
        Done::Mirror => mirror.as_ref().is_some_and(|m| m.on),
        Done::Sit => player.station.is_some(),
    });
    if let (true, Some(mut haptics)) = (ticked, haptics) {
        (0..2).for_each(|hand| haptics.pulse(hand, TICKED));
    }
    let Some(text) = menu.glyphs() else { return };
    let laid = (quests.on, quests.left(), text.generation());
    if quests.board.as_ref().is_none_or(|(of, _)| *of != laid) {
        let list = quests.draw(text);
        quests.board = Some((laid, Plate::board("quests", list)));
    }
    let size = camera.stage.map_or(1.0, |s| s.scale);
    let (eyes, _) = voice::head(&camera, Some(&headset));
    let ahead = player.forward();
    let up = [0.0, 1.0, 0.0];
    let away = add(scale(ahead, PLACE[0]), scale(cross(up, ahead), PLACE[1]));
    let right = normalize(cross(away, up));
    let at = add(eyes, scale(sub(away, scale(up, PLACE[2])), size));
    if let Some((_, plate)) = &mut quests.board {
        plate.put(at, [scale(right, PIXEL * size), scale(up, PIXEL * size)]);
        overlay.quests = Some(plate.clone());
        overlay.atlas = Some(std::sync::Arc::clone(text.atlas()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quests_are_ticked_off_by_doing_by_time_and_by_the_stick() {
        let mut q = Quests::read(
            r#"
            [[quest]]
            name = "sit"
            how = "On the bench."
            done = "sit"
            [[quest]]
            name = "wait"
            how = "Stand."
            seconds = 1
            [[quest]]
            name = "look"
            how = "Around."
            "#,
        )
        .expect("quests");
        let sits = |yes: bool| move |done| yes && done == Done::Sit;
        assert!(!q.step(0.5, false, sits(true)), "sat before it was asked");
        assert!(!q.step(0.5, false, sits(false)));
        assert!(q.step(0.5, false, sits(true)));
        assert_eq!((q.current(), q.left()), (Some("wait"), 1));
        assert!(!q.step(0.5, false, sits(true)));
        assert!(q.step(0.5, false, sits(true)));
        assert!(!q.step(9.0, false, sits(true)));
        assert!(q.step(0.1, true, sits(false)));
        assert_eq!(q.current(), None);
        assert_eq!([q.news().len(), q.news().len()], [3, 0]);
        assert!(!q.step(0.1, true, sits(false)));
        assert!(Quests::read("[[quest]]\nname = \"a\"\nhow = \"\"\ndone = \"win\"").is_err());
    }
}
