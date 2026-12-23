//! Fuzzes what a listener does with a speaker's packets (ADR 0161): the jitter buffer and the Opus decoder, over many
//! packets of one voice. Each packet in the input: its length, how far its count and its time (in 5 ms) are off, its bytes.
#![no_main]

use civbb_audio::opus::{Decoder, FRAME};
use civbb_audio::playout::{FRAME_US, Playout, Step};
use libfuzzer_sys::fuzz_target;

/// As for a mixer that takes 10 ms at once.
const LEAD: i64 = 17_000;

fuzz_target!(|data: &[u8]| {
    let (mut playout, mut decoder) = (Playout::default(), Decoder::default());
    let (mut rest, mut now, mut seq) = (data, 10_000_000, 0u16);
    while let [length, count, time, packets @ ..] = rest {
        let (packet, after) = packets.split_at(packets.len().min(usize::from(*length)));
        rest = after;
        now += FRAME_US;
        seq = seq.wrapping_add(1).wrapping_add_signed((*count as i8).into());
        playout.push(seq, now + i64::from(*time as i8) * 5_000, now, packet.to_vec());
        let packet = match playout.next(now, LEAD) {
            Step::Wait => continue,
            Step::Conceal => None,
            Step::Play { data, .. } => Some(data),
        };
        let mut out = [f32::NAN; FRAME];
        decoder.decode(packet.as_deref(), &mut out);
        assert!(out.iter().all(|s| s.abs() <= 1.0));
    }
});
