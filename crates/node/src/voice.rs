//! Who hears whom (design doc §13, ADR 0159): each listener gets the frames of the nearest players talking, up to a
//! cap. The node forwards Opus frames as they arrive and never decodes them.

use std::time::Duration;

use civbb_protocol::PlayerId;

use crate::interest::HYSTERESIS;

/// Speakers one listener hears at once.
pub const SPEAKERS: usize = 12;
/// Metres past which nobody is heard: a legacy world's default voice distance.
pub const RANGE: f32 = 25.0;
/// A player counts as talking for this long after a frame, so that a breath does not cost it its place.
pub const TALKING: Duration = Duration::from_millis(300);
/// How often listeners' speakers are chosen again while someone talks; also whenever someone starts to.
pub const CHOOSE: Duration = Duration::from_millis(100);
/// Bytes of a connection's datagram queue that poses leave free: a receiver too slow for everything loses poses, and
/// voice waits behind at most the rest of the queue.
pub const ROOM: usize = 16 * 1024;

/// Updates `heard`, a listener's speakers, from everyone talking and their distances in metres. A speaker heard already
/// counts as nearer by [`HYSTERESIS`], so two at the edge do not take turns.
pub fn choose(heard: &mut Vec<PlayerId>, talking: impl Iterator<Item = (PlayerId, f32)>) {
    let mut near: Vec<(f32, PlayerId)> = talking
        .map(|(id, distance)| (distance / if heard.contains(&id) { HYSTERESIS } else { 1.0 }, id))
        .filter(|&(distance, _)| distance <= RANGE)
        .collect();
    near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    heard.clear();
    heard.extend(near.iter().take(SPEAKERS).map(|&(_, id)| id));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(before: &[u16], talking: &[(u16, f32)]) -> Vec<u16> {
        let mut heard = before.iter().map(|&i| PlayerId(i)).collect();
        choose(&mut heard, talking.iter().map(|&(i, d)| (PlayerId(i), d)));
        heard.iter().map(|p| p.0).collect()
    }

    #[test]
    fn the_nearest_are_heard_up_to_the_cap() {
        let far_to_near: Vec<_> = (0..20).map(|i| (i, 20.0 - f32::from(i))).collect();
        assert_eq!(heard(&[], &far_to_near), (8..20).rev().collect::<Vec<_>>());
        assert_eq!(heard(&[], &[(1, 24.9), (2, 25.1), (3, f32::NAN)]), [1]);
        assert_eq!(heard(&[1, 2], &[]), [0u16; 0], "who stops loses the place");
    }

    #[test]
    fn who_is_heard_keeps_the_place_within_the_hysteresis() {
        assert_eq!(heard(&[2], &[(2, 28.0)]), [2]);
        assert_eq!(heard(&[2], &[(2, 29.0)]), [0u16; 0]);
        let mut talking: Vec<_> = (0..12).map(|i| (i, 10.0)).collect();
        let before: Vec<_> = (0..12).collect();
        talking.push((99, 9.0));
        assert!(
            !heard(&before, &talking).contains(&99),
            "not near enough to replace one"
        );
        talking[12].1 = 8.0;
        assert!(heard(&before, &talking).contains(&99));
    }
}
