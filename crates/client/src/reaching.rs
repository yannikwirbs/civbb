//! Hands on other avatars' bones: after the contact pass, each island's hands go to the chains of the others that let
//! them, for their next step (ADR 0256).

use std::borrow::{Borrow, BorrowMut};

use civbb_core::math::{add, length, scale, sub};
use civbb_dynamics::Reach;

use crate::island::Island;

/// Another avatar's hand is at most this thick (radius) and long, metres: bounds against a hostile one.
const THICKEST: f32 = 0.5;
const LONGEST: f32 = 1.0;
/// The nearest hands of others that visit one avatar.
const MOST: usize = 40;
/// How far from an avatar's chains a hand is already a visitor, metres, so that it sweeps in from where it was.
const AHEAD: f32 = 0.5;

/// Buffers kept from frame to frame (#139).
#[derive(Default)]
pub(crate) struct Reaching {
    /// Every island's hands: its place among the islands, its id, the hand's number.
    hands: Vec<(usize, u64, u32, Reach)>,
    /// Those near the avatar at hand, with their distance from its chains.
    near: Vec<(f32, u64, u32, Reach)>,
}

impl Reaching {
    /// `permits(receiver, sender)` as the contact pass has it: whom an owner lets touch their avatar.
    pub(crate) fn pass<I: BorrowMut<Island>>(&mut self, islands: &mut [I], permits: impl Fn(u64, u64) -> bool) {
        if !islands.iter().any(|i| Borrow::<Island>::borrow(i).takes_hands()) {
            return;
        }
        let Self { hands, near } = self;
        hands.clear();
        for (slot, island) in islands.iter().enumerate() {
            let island: &Island = island.borrow();
            island.hands(|k, hand| {
                if let Some(hand) = bounded(hand) {
                    hands.push((slot, island.id, k, hand));
                }
            });
        }
        for (slot, island) in islands.iter_mut().enumerate() {
            let island: &mut Island = island.borrow_mut();
            if !island.takes_hands() {
                continue;
            }
            near.clear();
            if let Some((lo, hi)) = island.extent() {
                for &(from, id, k, hand) in hands.iter() {
                    if from == slot {
                        continue;
                    }
                    let (min, max) = hand.bounds();
                    let gap = std::array::from_fn(|i| (lo[i] - max[i]).max(min[i] - hi[i]).max(0.0));
                    let far = length(gap);
                    if far <= AHEAD && permits(island.id, id) {
                        near.push((far, id, k, hand));
                    }
                }
            }
            // In an order of their own, so that the order the islands come in changes nothing (ADR 0104).
            near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
            island.visit(near.iter().take(MOST).map(|&(_, id, k, hand)| ((id, k), hand)));
        }
    }
}

/// Another avatar's `hand` within the bounds; `None` for one that is no number.
fn bounded(hand: Reach) -> Option<Reach> {
    if !hand.is_finite() {
        return None;
    }
    let along = sub(hand.b, hand.a);
    let long = length(along);
    let (a, b) = if long > LONGEST {
        let middle = add(hand.a, scale(along, 0.5));
        let half = scale(along, 0.5 * LONGEST / long);
        (sub(middle, half), add(middle, half))
    } else {
        (hand.a, hand.b)
    };
    let radius = hand.radius.min(THICKEST);
    Some(Reach { a, b, radius })
}
