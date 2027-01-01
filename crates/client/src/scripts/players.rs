//! Who is in the world as its scripts see them: numbers, the master, names and places (ADR 0299).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use civbb_core::math::{Pose, mul};
use civbb_format::hierarchy::HumanBone;
use civbb_format::math::{Quat, Transform, Vec3};
use civbb_protocol::pose::Platform;
use civbb_protocol::{Identity, PlayerId};
use civbb_script_host::Player as Seen;

use super::mirrored;
use crate::extract::Camera;
use crate::frame::Shows;
use crate::island::Island;
use crate::net::names::Names;
use crate::net::shared::Answer;
use crate::net::{Network, Status};
use crate::player::Player;
use crate::vr::{HeadsetPoses, from_play_space};

/// How long a name is waited for before the scripts hear of its player without it.
const WAIT: Duration = Duration::from_secs(3);
/// How long the node's answer to the scripts' module is waited for before they run alone.
const PATIENCE: Duration = Duration::from_secs(5);
/// Half a turn about +Y: from -Z ahead, as cameras and hands have it, to +Z ahead.
const BACK: Quat = [0.0, 1.0, 0.0, 0.0];

/// Who the scripts have been told of, and who is still waited for.
#[derive(Default)]
pub(super) struct Roster {
    /// The local player's number, once it has joined and knows who is there.
    own: Option<u32>,
    /// Since when the node's answer is waited for.
    waited: Option<Instant>,
    /// Since when everybody who was there at the join is known.
    since: Option<Instant>,
    /// A first list has been given.
    told: bool,
    /// Per other player who it is and, while it is left out, since when.
    others: HashMap<PlayerId, (Identity, Option<Instant>)>,
}

/// One of the list, and whose island is theirs: `None` for the local player's.
pub(super) type Listed = (Option<PlayerId>, Seen);

fn number(player: PlayerId) -> u32 {
    u32::from(player.0) + 1
}

/// Who owns what nobody took, of everybody `there`: whom the node names, else the lowest number.
fn master(answer: Option<Answer>, there: impl Iterator<Item = u32> + Clone) -> u32 {
    let named = answer.filter(|a| a.shared).map(|a| number(a.master));
    let named = named.filter(|&n| there.clone().any(|t| t == n));
    named.or_else(|| there.min()).unwrap_or(0)
}

fn unnamed(number: u32) -> String {
    format!("Player {number}")
}

impl Roster {
    /// Who is there at `now`, without their places. `None` while that isn't known yet, so no frame is due: before the
    /// join is complete, and after it until every name is known or [`WAIT`] has passed. With `waits`, the first list
    /// also waits for the node's answer, and for [`PATIENCE`] at most for that and for the join itself.
    pub(super) fn list(
        &mut self,
        net: Option<&Network>,
        names: Option<&Names>,
        waits: bool,
        now: Instant,
    ) -> Option<Vec<Listed>> {
        let mut patience_over = || now.duration_since(*self.waited.get_or_insert(now)) >= PATIENCE;
        let own = match net.map(|net| (net, &net.status)) {
            None => 1,
            Some((net, &Status::Joined(you))) => {
                if !self.told && !net.complete() {
                    return None;
                }
                if !self.told && waits && net.shared.answer().is_none() && !patience_over() {
                    return None;
                }
                *self.own.insert(number(you))
            }
            // Over before it began: alone.
            Some((_, Status::Ended(_))) => self.own.unwrap_or(1),
            // Not reached yet: alone, after a while.
            Some(_) => match self.own {
                Some(own) => own,
                None if waits && patience_over() => *self.own.insert(1),
                None => return None,
            },
        };
        let others = || (net.iter().flat_map(|net| &net.players)).filter(|&(&p, _)| number(p) != own);
        let settled = |who| names.is_none_or(|n| n.settled(who));
        if !self.told && !others().all(|(_, r)| settled(r.who)) {
            let since = *self.since.get_or_insert(now);
            if now.duration_since(since) < WAIT {
                return None;
            }
        }
        let answer = net.and_then(|net| net.shared.answer());
        let master = master(answer, others().map(|(&p, _)| number(p)).chain([own]));
        let name = names.and_then(|n| n.me.clone()).unwrap_or_else(|| unnamed(own));
        let local = Seen {
            number: own,
            name,
            local: true,
            master: own == master,
            ..Seen::default()
        };
        let mut list = vec![(None, local)];
        self.others
            .retain(|p, _| net.is_some_and(|net| net.players.contains_key(p)));
        for (&player, remote) in others() {
            let entry = self.others.entry(player).or_insert((remote.who, Some(now)));
            if entry.0 != remote.who {
                *entry = (remote.who, Some(now));
            }
            let number = number(player);
            // The master is never the one left out.
            if let Some(since) = entry.1
                && self.told
                && number != master
                && !settled(remote.who)
                && now.duration_since(since) < WAIT
            {
                continue;
            }
            entry.1 = None;
            let name = names.and_then(|n| n.of(remote.who));
            let seen = Seen {
                number,
                name: name.map_or_else(|| unnamed(number), str::to_owned),
                master: number == master,
                vr: (remote.buffer.newest()).is_some_and(|p| p.platform.flags & Platform::VR != 0),
                ..Seen::default()
            };
            list.push((Some(player), seen));
        }
        self.told = true;
        Some(list)
    }
}

/// Unity's `HumanBodyBones` number of `bone`. Unity calls the thumb's three bones proximal, intermediate and distal.
fn unity(bone: HumanBone) -> u32 {
    use HumanBone::*;
    match bone {
        Hips => 0,
        LeftUpperLeg => 1,
        RightUpperLeg => 2,
        LeftLowerLeg => 3,
        RightLowerLeg => 4,
        LeftFoot => 5,
        RightFoot => 6,
        Spine => 7,
        Chest => 8,
        Neck => 9,
        Head => 10,
        LeftShoulder => 11,
        RightShoulder => 12,
        LeftUpperArm => 13,
        RightUpperArm => 14,
        LeftLowerArm => 15,
        RightLowerArm => 16,
        LeftHand => 17,
        RightHand => 18,
        LeftToes => 19,
        RightToes => 20,
        LeftEye => 21,
        RightEye => 22,
        Jaw => 23,
        LeftThumbMetacarpal => 24,
        LeftThumbProximal => 25,
        LeftThumbDistal => 26,
        LeftIndexProximal => 27,
        LeftIndexIntermediate => 28,
        LeftIndexDistal => 29,
        LeftMiddleProximal => 30,
        LeftMiddleIntermediate => 31,
        LeftMiddleDistal => 32,
        LeftRingProximal => 33,
        LeftRingIntermediate => 34,
        LeftRingDistal => 35,
        LeftLittleProximal => 36,
        LeftLittleIntermediate => 37,
        LeftLittleDistal => 38,
        RightThumbMetacarpal => 39,
        RightThumbProximal => 40,
        RightThumbDistal => 41,
        RightIndexProximal => 42,
        RightIndexIntermediate => 43,
        RightIndexDistal => 44,
        RightMiddleProximal => 45,
        RightMiddleIntermediate => 46,
        RightMiddleDistal => 47,
        RightRingProximal => 48,
        RightRingIntermediate => 49,
        RightRingDistal => 50,
        RightLittleProximal => 51,
        RightLittleIntermediate => 52,
        RightLittleDistal => 53,
        UpperChest => 54,
    }
}

/// The turn, +Z ahead and +Y up, of a view turned `yaw` about +Y and raised by `pitch`.
fn look(yaw: f32, pitch: f32) -> Quat {
    let (s, c) = (yaw / 2.0).sin_cos();
    let (ps, pc) = (-pitch / 2.0).sin_cos();
    mul([0.0, s, 0.0, c], [ps, 0.0, 0.0, pc])
}

/// Where a player's root and play space are and how the head is turned, in our axes, +Z ahead.
pub(super) struct Stance {
    root: (Vec3, Quat),
    head: Quat,
    play: (Vec3, Quat),
}

impl Stance {
    /// Another player's, as its island is posed.
    pub(super) fn of(island: &Island) -> Self {
        let root = (island.origin.pos, island.origin.rot);
        let head = island.part(civbb_protocol::thing::Part::Head).rot;
        Self { root, head, play: root }
    }

    /// The local player's: its head is the headset's in VR, else where it looks.
    pub(super) fn local(player: &Player, camera: Option<&Camera>, headset: Option<&HeadsetPoses>) -> Self {
        let root = (player.pos, player.rotation());
        let stage: Option<Pose> = player.vr.and(camera).and_then(|c| c.stage);
        let head = stage.zip(headset.and_then(|h| h.0.head));
        Self {
            root,
            head: head.map_or_else(
                || look(player.heading(), player.pitch),
                |(stage, head)| mul(from_play_space(&stage, &head).rot, BACK),
            ),
            play: stage.map_or(root, |s| (s.pos, mul(s.rot, BACK))),
        }
    }

    /// The places (ADR 0295's numbers) of the player whose `island` shows `shows`, in the scripts' axes; none before
    /// its first step.
    pub(super) fn places(&self, island: &Island, shows: &Shows) -> Vec<(u32, Vec3, Quat)> {
        if island.world.is_empty() {
            return Vec::new();
        }
        let avatar = shows.0.avatar.avatar();
        let eyes = island.eye_point().unwrap_or_else(|| {
            let viewpoint = avatar.map_or([0.0; 3], |a| a.viewpoint);
            island.origin.point(viewpoint)
        });
        let hands = [0, 1].map(|h| {
            let wrist = island.wrist(h);
            (2 + h as u32, wrist.pos, mul(wrist.rot, BACK))
        });
        let bones = avatar.and_then(|a| a.humanoid.as_ref());
        let bones = bones.iter().flat_map(|h| &h.bones).filter_map(|b| {
            let pose = island.world.get(b.node as usize)?;
            Some((16 + unity(b.bone), island.place(b.node, [0.0; 3]), pose.rot))
        });
        [
            (0, self.root.0, self.root.1),
            (1, eyes, self.head),
            (4, self.play.0, self.play.1),
        ]
        .into_iter()
        .chain(hands)
        .chain(bones)
        .filter(|(_, at, turn)| at.iter().chain(turn).all(|v| v.is_finite()))
        .map(|(number, translation, rotation)| {
            let t = mirrored(Transform {
                translation,
                rotation,
                scale: [1.0; 3],
            });
            (number, t.translation, t.rotation)
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use civbb_core::math::rotate;

    use super::*;

    #[test]
    fn the_master_is_whom_the_node_names_if_it_is_there() {
        let answer = |shared, id| {
            Some(Answer {
                shared,
                master: PlayerId(id),
            })
        };
        let there = || [3, 2, 5].into_iter();
        assert_eq!(master(answer(true, 4), there()), 5);
        assert_eq!(master(answer(true, u16::MAX), there()), 2);
        assert_eq!(master(answer(true, 8), there()), 2);
        assert_eq!(master(answer(false, 4), there()), 2);
        assert_eq!(master(None, there()), 2);
    }

    #[test]
    fn every_bone_has_a_number_of_its_own() {
        let mut numbers: Vec<_> = HumanBone::ALL.iter().map(|&b| unity(b)).collect();
        numbers.sort_unstable();
        assert_eq!(numbers, (0..55).collect::<Vec<_>>());
    }

    #[test]
    fn who_looks_aside_has_the_head_there_and_not_the_root() {
        let player = Player {
            yaw: 0.3,
            aside: 0.5,
            ..Player::default()
        };
        let stance = Stance::local(&player, None, None);
        let ahead = |turn| rotate(turn, [0.0, 0.0, 1.0]);
        let along = |yaw: f32| [yaw.sin(), 0.0, yaw.cos()];
        assert!(close(ahead(stance.head), along(0.8)), "{:?}", stance.head);
        assert!(close(ahead(stance.root.1), along(0.3)), "{:?}", stance.root);
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-5)
    }

    #[test]
    fn heads_and_hands_are_turned_with_z_ahead() {
        // Turned a quarter to the left, +Z goes to +X; looking up raises it.
        let quarter = std::f32::consts::FRAC_PI_2;
        let ahead = rotate(look(quarter, 0.0), [0.0, 0.0, 1.0]);
        assert!(close(ahead, [1.0, 0.0, 0.0]), "{ahead:?}");
        let up = rotate(look(0.0, quarter), [0.0, 0.0, 1.0]);
        assert!(close(up, [0.0, 1.0, 0.0]), "{up:?}");
        // What had -Z ahead has +Z there, and +Y where it was.
        assert!(close(rotate(BACK, [0.0, 0.0, 1.0]), [0.0, 0.0, -1.0]));
        assert!(close(rotate(BACK, [0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]));
    }
}
