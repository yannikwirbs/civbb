//! What the player wants to hear (design doc §13, ADR 0172): the volume of everything, each other player's volume and mute,
//! earmuffs, which leave only people close by, and the device it is played on.

use std::collections::HashMap;

use bevy_ecs::prelude::*;
use civbb_audio::device::{self, Device, Output};
use civbb_audio::mixer;
use civbb_audio::spatial::Falloff;
use civbb_core::math::{length, sub};
use civbb_format::math::Vec3;
use civbb_protocol::{Identity, PlayerId};

/// With earmuffs on, how far from the player's own head others are heard: full to a metre and a half, nothing past four.
pub const EARMUFFS: Falloff = Falloff { near: 1.5, far: 4.0 };
/// The highest volume of one player: 6 dB up.
pub const LOUDEST: f32 = 2.0;

/// How one other player is to be heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Other {
    /// Of the voice as it comes, 1, to [`LOUDEST`].
    pub volume: f32,
    /// Not at all, whatever the volume.
    pub muted: bool,
}

impl Default for Other {
    fn default() -> Self {
        Other {
            volume: 1.0,
            muted: false,
        }
    }
}

/// Whose settings: of a person, whatever number it has now, or of a number nobody was named for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Whose {
    Person(Identity),
    Number(PlayerId),
}

/// The player's settings for what is heard, for this session.
#[derive(Resource, Default)]
pub struct Hearing {
    /// Only people close by are heard ([`EARMUFFS`]), their avatars' sounds likewise.
    pub earmuffs: bool,
    /// Everyone whose settings were changed, also after they left.
    others: HashMap<Whose, Other>,
    /// Who has which number, also after they left. The node gives none twice until it starts anew.
    who: HashMap<PlayerId, Identity>,
    /// How often that happened ([`Hearing::renumber`]).
    numbering: u32,
    /// The mixer the volume goes to, and what it was set to if not 1.
    mixer: Option<mixer::Control>,
    volume: Option<f32>,
}

impl Hearing {
    /// Everything as it comes, from the mixer behind `control`.
    pub fn new(control: mixer::Control) -> Hearing {
        Hearing {
            mixer: Some(control),
            ..Hearing::default()
        }
    }

    /// The volume of everything, 0 to 1.
    pub fn volume(&self) -> f32 {
        self.volume.unwrap_or(1.0)
    }

    /// Sets the volume of everything.
    pub fn set_volume(&mut self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        self.volume = Some(volume);
        if let Some(mixer) = &self.mixer {
            mixer.set_volume(volume);
        }
    }

    fn whose(&self, player: PlayerId) -> Whose {
        (self.who.get(&player)).map_or(Whose::Number(player), |&who| Whose::Person(who))
    }

    /// The player with this number is `who`: what was set for them before, under whatever number, holds (ADR 0213).
    pub fn meet(&mut self, player: PlayerId, who: Identity) {
        self.who.insert(player, who);
    }

    /// How `player` is to be heard.
    pub fn other(&self, player: PlayerId) -> Other {
        self.others.get(&self.whose(player)).copied().unwrap_or_default()
    }

    /// The same, to change it.
    pub fn other_mut(&mut self, player: PlayerId) -> &mut Other {
        self.others.entry(self.whose(player)).or_default()
    }

    /// The players have new numbers: nobody inherits the settings of another who had the same.
    pub fn renumber(&mut self) {
        self.who.clear();
        self.others.retain(|whose, _| matches!(whose, Whose::Person(_)));
        self.numbering += 1;
    }

    /// Changes when the players have new numbers.
    pub fn numbering(&self) -> u32 {
        self.numbering
    }

    /// The gain of `player`'s voice, before distance.
    pub fn gain(&self, player: PlayerId) -> f32 {
        let other = self.other(player);
        if other.muted {
            0.0
        } else {
            other.volume.clamp(0.0, LOUDEST)
        }
    }

    /// What distance leaves of a sound at `from`: what the world says for the ear at `ear`, but with earmuffs no more than
    /// they let through to the player's own `head`, wherever the camera is.
    pub fn distance(&self, world: Falloff, from: Vec3, ear: Vec3, head: Option<Vec3>) -> f32 {
        let gain = world.gain(length(sub(from, ear)));
        if self.earmuffs {
            gain.min(EARMUFFS.gain(length(sub(from, head.unwrap_or(ear)))))
        } else {
            gain
        }
    }
}

/// Looks for the outputs and the inputs there are.
pub type List = fn() -> [Vec<Device>; 2];

/// The devices there are to choose from, and what plays the mixer.
#[derive(Resource)]
pub struct Devices {
    /// Plays until dropped; `None` without a sound thread.
    output: Option<Output>,
    chosen: Option<Device>,
    list: List,
}

impl Devices {
    /// This PC's, with `output` on the default one.
    pub fn new(output: Option<Output>) -> Devices {
        Devices::listed(output, || [device::outputs(), device::inputs()])
    }

    /// Those `list` finds.
    pub fn listed(output: Option<Output>, list: List) -> Devices {
        Devices {
            output,
            chosen: None,
            list,
        }
    }

    /// What finds the outputs and inputs; it takes longer than a frame has.
    pub fn list(&self) -> List {
        self.list
    }

    /// The output chosen; `None`: the default one.
    pub fn chosen(&self) -> Option<&Device> {
        self.chosen.as_ref()
    }

    /// Plays on `device`, or the default one, from now on.
    pub fn choose(&mut self, device: Option<Device>) {
        if let Some(output) = &self.output {
            output.choose(device.as_ref().map(|d| d.id.clone()));
        }
        self.chosen = device;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earmuffs_leave_who_is_close_to_the_player() {
        let world = Falloff::default();
        let mut hearing = Hearing::default();
        let head = Some([0.0, 1.5, 0.0]);
        // The camera stands three metres behind the player.
        let ear = [0.0, 1.5, -3.0];
        let mut at = |z: f32, earmuffs| {
            hearing.earmuffs = earmuffs;
            hearing.distance(world, [0.0, 1.5, z], ear, head)
        };
        assert_eq!(at(1.0, true), at(1.0, false));
        assert!(at(3.0, true) < at(3.0, false));
        assert_eq!(at(3.0, true), EARMUFFS.gain(3.0));
        assert_eq!(at(4.0, true), 0.0);
        // Nor does it make anything louder that is close to the player and far from the camera.
        assert!(at(0.0, true) < 1.0);
    }
}
