//! What items do to the view of who holds or wears them (ADR 0255): which things count, how they add up, how gently the view
//! follows, and the ways out.

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use bevy_ecs::prelude::*;
use civbb_core::schedule::Dt;
use civbb_format::item;
use civbb_protocol::thing::{Spot, ThingId};
use civbb_render::Look;

use super::image::Fade;
use super::{Toys, table};
use crate::effects::Effects;
use crate::menu::Overlay;
use crate::net::Network;
use crate::vr::{HeadsetPoses, Vr};

// The most that items change the view: guesses at what is comfortable, to be tuned in a headset. Sizes are tangents.
const WOBBLE: f32 = 0.03;
const BLUR: f32 = 0.03;
const BLOCKS: f32 = 0.06;
const GREY: f32 = 1.0;
const EDGES: f32 = 0.9;
/// Turns.
const HUE: f32 = 1.0;
/// The fastest that the colours swing, per second.
const HUE_SPEED: f32 = 0.1;
/// The fastest that the waves move, in turns per second.
const WOBBLE_SPEED: f32 = 0.5;
/// The widest range of waves per unit of tangent that a package may ask for.
const WAVES: f32 = 10.0;
/// Seconds from none of anything to the most of it, the one guard against strobing: nothing that is shown changes faster.
pub(super) const EASE: f32 = 1.5;
/// The longest step in seconds that the view follows at once, so that a stall is no jump.
pub(super) const MAX_STEP: f32 = 0.1;
/// The strength of a player who never set one.
const STRENGTH: f32 = 0.5;

/// What is shown, which only moves gently towards what is asked for.
#[derive(Debug, Default)]
struct Ease {
    look: Look,
    hue_speed: f32,
    wobble_speed: f32,
    hue_phase: f32,
}

impl Ease {
    /// Moves on by `dt` seconds towards what `active` things do at the player's `strength`.
    fn step(&mut self, dt: f32, active: impl Iterator<Item = item::Effects>, strength: f32) -> Look {
        let dt = dt.clamp(0.0, MAX_STEP);
        let swing = 0.5 - 0.5 * (TAU * self.hue_phase).cos();
        let (mut hue, mut grey, mut wobble, mut blur, mut blocks, mut edges) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        // Speeds and waves are the means of those of what has them, weighted by how much.
        let (mut swinging, mut swings, mut waves, mut moves) = (0.0, 0.0, 0.0, 0.0);
        for e in active {
            hue += e.hue * if e.hue_speed > 0.0 { swing } else { 1.0 };
            (grey, wobble) = (grey + e.grey, wobble + e.wobble);
            (blur, blocks, edges) = (blur + e.blur, blocks + e.blocks, edges + e.edges);
            if e.hue_speed > 0.0 {
                (swinging, swings) = (swinging + e.hue, swings + e.hue * e.hue_speed);
            }
            (waves, moves) = (waves + e.wobble * e.waves, moves + e.wobble * e.wobble_speed);
        }
        let strength = strength.clamp(0.0, 1.0);
        let follow = |shown: &mut f32, to: f32, range: f32| {
            let most = range / EASE * dt;
            *shown += (to - *shown).clamp(-most, most);
        };
        let look = &mut self.look;
        // Without a wobble the waves are nowhere to be seen, so they may be set at once.
        if wobble > 0.0 {
            match look.wobble {
                0.0 => look.waves = waves / wobble,
                _ => follow(&mut look.waves, waves / wobble, WAVES),
            }
            follow(&mut self.wobble_speed, moves / wobble * WOBBLE_SPEED, WOBBLE_SPEED);
        }
        if swinging > 0.0 {
            follow(&mut self.hue_speed, swings / swinging * HUE_SPEED, HUE_SPEED);
        }
        for (shown, sum, cap) in [
            (&mut look.hue, hue, HUE),
            (&mut look.grey, grey, GREY),
            (&mut look.wobble, wobble, WOBBLE),
            (&mut look.blur, blur, BLUR),
            (&mut look.blocks, blocks, BLOCKS),
            (&mut look.edges, edges, EDGES),
        ] {
            follow(shown, f32::min(sum, 1.0) * cap * strength, cap);
        }
        self.hue_phase = (self.hue_phase + self.hue_speed * dt).rem_euclid(1.0);
        look.phase = (look.phase + self.wobble_speed * dt).rem_euclid(1.0);
        *look
    }
}

/// Whether a thing of this player's counts.
#[derive(Clone, Copy, Debug)]
struct Mine {
    /// Its effects are on.
    on: bool,
    /// It was on the body at the last frame.
    worn: bool,
}

/// What [`Toys`] keep of effects.
#[derive(Debug)]
pub(super) struct State {
    /// What this player holds or wears.
    mine: BTreeMap<ThingId, Mine>,
    strength: f32,
    ease: Ease,
    image: Fade,
}

impl Default for State {
    fn default() -> Self {
        State {
            mine: BTreeMap::new(),
            strength: STRENGTH,
            ease: Ease::default(),
            image: Fade::default(),
        }
    }
}

impl State {
    /// Takes in where a thing is for this player: `Some(true)` on its body, `Some(false)` in its hand, `None` neither.
    ///
    /// What the player takes into a hand is on. What it wears stays as it was in the hand; what it never held, because
    /// another put it on (ADR 0244) or it came back wearing it, is off until taken into the hand.
    fn see(&mut self, thing: ThingId, worn: Option<bool>) {
        let Some(worn) = worn else {
            self.mine.remove(&thing);
            return;
        };
        let new = Mine { on: !worn, worn };
        let mine = self.mine.entry(thing).or_insert(new);
        mine.on |= mine.worn && !worn;
        mine.worn = worn;
    }

    /// Ends every effect at once; each comes back when its thing is taken into the hand again.
    fn stop(&mut self) {
        self.mine.values_mut().for_each(|m| m.on = false);
        self.ease = Ease::default();
        self.image = Fade::default();
    }
}

impl Toys {
    /// Ends all effects of items at once. Each comes back only when its thing is let go of and taken again.
    pub fn stop_effects(&mut self) {
        self.effects.stop();
    }

    /// How strong items change the view, 0 (never) to 1.
    pub fn effect_strength(&self) -> f32 {
        self.effects.strength
    }

    /// Sets that; the view follows as gently as ever.
    pub fn set_effect_strength(&mut self, strength: f32) {
        self.effects.strength = strength.clamp(0.0, 1.0);
    }
}

/// [`Toys::stop_effects`], where there are toys: the desktop's key.
pub(crate) fn stop_effects(world: &mut World) {
    if let Some(mut toys) = world.get_resource_mut::<Toys>() {
        toys.stop_effects();
    }
}

/// The system of `Avatars` after the things': what this player holds and wears changes its view. In VR a click of the right
/// stick ends that, one-handed that hand's.
pub(crate) fn effects_system(
    dt: Res<Dt>,
    mut toys: ResMut<Toys>,
    net: Option<Res<Network>>,
    (headset, vr): (Option<Res<HeadsetPoses>>, Option<Res<Vr>>),
    (mut effects, overlay): (ResMut<Effects>, Option<ResMut<Overlay>>),
) {
    let Toys {
        alone,
        shown,
        effects: state,
        ..
    } = &mut *toys;
    let things = table(alone.as_ref(), net.as_deref());
    let me = things.and_then(|t| t.you);
    state
        .mine
        .retain(|id, _| things.is_some_and(|t| t.all.contains_key(id)));
    for (id, thing) in things.iter().flat_map(|t| &t.all) {
        let worn = match thing.spot {
            Spot::Held { by, .. } if Some(by) == me => Some(false),
            Spot::Worn { by, .. } if Some(by) == me => Some(true),
            _ => None,
        };
        state.see(*id, worn);
    }
    let hand = vr.and_then(|v| v.one_handed).unwrap_or(1);
    if headset.is_some_and(|h| h.0.clicks[hand]) {
        state.stop();
    }
    let on = state.mine.iter().filter(|(_, m)| m.on);
    let active = on.filter_map(|(id, _)| Some((*id, shown.get(id)?.island.as_ref()?.1)));
    let looks = active.clone().filter_map(|(_, shape)| shape.effects);
    effects.0 = state.ease.step(dt.0, looks, state.strength);
    let images = active.filter_map(|(id, shape)| Some((id, shape.effects?.image?, shape.level)));
    let island = |id| Some(shown.get(&id)?.island.as_ref()?.0.to_bits());
    let picture = state.image.step(dt.0, images, state.strength, island);
    if let Some(mut overlay) = overlay {
        overlay.image = picture;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 90.0;

    /// The most that a package may ask for, `speed` for both speeds and `waves` waves.
    fn most(hue_speed: f32, speed: f32, waves: f32) -> item::Effects {
        item::Effects {
            hue: 1.0,
            hue_speed,
            grey: 1.0,
            wobble: 1.0,
            blur: 1.0,
            blocks: 1.0,
            edges: 1.0,
            waves,
            wobble_speed: speed,
            image: None,
        }
    }

    fn fields(l: &Look) -> [f32; 7] {
        [l.hue, l.grey, l.wobble, l.blur, l.blocks, l.edges, l.waves]
    }

    const CAPS: [f32; 7] = [HUE, GREY, WOBBLE, BLUR, BLOCKS, EDGES, WAVES];

    #[test]
    fn eight_things_at_their_most_stay_in_the_caps() {
        let mut ease = Ease::default();
        for i in 0..900 {
            let things = (0..8).map(|k| most(if k % 2 == 0 { 0.0 } else { 1.0 }, 1.0, 10.0));
            let look = ease.step(DT, things, 1.0);
            for (v, cap) in fields(&look).into_iter().zip(CAPS) {
                assert!((0.0..=cap).contains(&v), "{i}: {look:?}");
            }
        }
        for (v, cap) in fields(&ease.look).into_iter().zip(CAPS) {
            assert!(v > 0.99 * cap, "{:?}", ease.look);
        }
    }

    #[test]
    fn nothing_that_things_or_hands_do_makes_it_strobe() {
        let mut ease = Ease::default();
        let mut last = Look::default();
        let mut phases = [0.0f32; 2];
        for i in 0..3000u32 {
            // Taken and let go at every frame for a while, then at odd moments; static and swinging, few and many waves.
            let on = |k: u32| {
                if i < 1000 {
                    (i + k).is_multiple_of(2)
                } else {
                    (i / (7 + k)).is_multiple_of(2)
                }
            };
            let things = [most(0.0, 0.0, 1.0), most(1.0, 1.0, 10.0), most(1.0, 0.0, 10.0)];
            let active = (0..3).zip(things).filter(|(k, _)| on(*k)).map(|(_, e)| e);
            let look = ease.step(DT, active, 1.0);
            for ((now, was), cap) in fields(&look).into_iter().zip(fields(&last)).zip(CAPS) {
                // The waves are set at once while there is no wobble to see them by.
                if cap == WAVES && last.wobble == 0.0 {
                    continue;
                }
                assert!((now - was).abs() <= cap / EASE * DT * 1.001, "{i}: {last:?} {look:?}");
            }
            let turned = |now: f32, was: f32| (now - was).rem_euclid(1.0);
            assert!(turned(look.phase, phases[0]) <= WOBBLE_SPEED * DT * 1.001, "{i}");
            assert!(turned(ease.hue_phase, phases[1]) <= HUE_SPEED * DT * 1.001, "{i}");
            (last, phases) = (look, [look.phase, ease.hue_phase]);
        }
    }

    #[test]
    fn a_stall_is_no_jump_and_stop_is_at_once() {
        let mut state = State::default();
        let look = state.ease.step(2.0, [most(0.0, 1.0, 4.0)].into_iter(), 1.0);
        for (v, cap) in fields(&look).into_iter().zip(CAPS).take(6) {
            assert!(v <= cap / EASE * MAX_STEP * 1.001, "{look:?}");
        }
        assert!(!look.is_none());
        state.stop();
        assert_eq!(state.ease.look, Look::default());
        assert!(state.ease.step(DT, [].into_iter(), 1.0).is_none());
    }

    #[test]
    fn it_ends_exactly_and_strength_0_is_none() {
        let mut ease = Ease::default();
        for _ in 0..300 {
            assert!(ease.step(DT, [most(1.0, 1.0, 4.0)].into_iter(), 0.0).is_none());
        }
        for _ in 0..300 {
            ease.step(DT, [most(1.0, 1.0, 4.0)].into_iter(), 0.7);
        }
        assert!(!ease.look.is_none());
        // Longer than the whole way takes.
        for _ in 0..200 {
            ease.step(DT, [].into_iter(), 0.7);
        }
        assert_eq!(fields(&ease.look)[..6], [0.0; 6]);
    }

    #[test]
    fn only_what_was_in_the_hand_counts() {
        let mut state = State::default();
        let on = |s: &State| s.mine.get(&ThingId(1)).is_some_and(|m| m.on);
        let mut see = |worn| {
            state.see(ThingId(1), worn);
            on(&state)
        };
        // Put on by another: nothing, until it is in the hand, and then also on the body.
        assert!(!see(Some(true)) && !see(Some(true)));
        assert!(see(Some(false)) && see(Some(true)) && see(Some(true)));
        assert!(!see(None));
        assert!(see(Some(false)));
        // Stopped, it stays so in the hand and on the body, and comes back from there into the hand.
        state.stop();
        for (worn, is) in [(false, false), (true, false), (true, false), (false, true)] {
            state.see(ThingId(1), Some(worn));
            assert_eq!(on(&state), is, "{worn}");
        }
    }
}
