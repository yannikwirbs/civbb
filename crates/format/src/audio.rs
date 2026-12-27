//! Audio sources and their clips, the state action that drives them, and the blob an Opus clip is stored in (ADR
//! 0162).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::blob::BlobId;
use crate::hierarchy::NodeIndex;
use crate::state::EntryIndex;
use crate::validate::Caps;

/// Index into [`Audio::clips`].
pub type AudioClipIndex = u32;
/// Index into [`Audio::sources`].
pub type AudioSourceIndex = u32;

/// Everything a document can sound.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Audio {
    /// Clips; their bytes live in blobs.
    pub clips: Vec<AudioClip>,
    /// Sources.
    pub sources: Vec<AudioSource>,
}

/// One sound.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioClip {
    /// Name.
    pub name: String,
    /// What the blob holds.
    pub format: ClipFormat,
    /// The bytes.
    pub blob: BlobId,
}

/// Encodings of a clip's blob. The compiler turns every clip into Opus; only packages built without its stages hold
/// WAV files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipFormat {
    /// A WAV file, as imported.
    Wav,
    /// An [`OpusClip`].
    Opus,
}

/// A point that plays one clip at a time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AudioSource {
    /// The node it sits on; it sounds only while that node is active.
    pub node: NodeIndex,
    /// Sounds only while on; becoming on counts as its node becoming active.
    #[serde(default = "on")]
    pub enabled: bool,
    /// The clip it starts with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<AudioClipIndex>,
    /// Starts its clip from the beginning whenever its node becomes active.
    pub play_on_active: bool,
    /// Starts over at the clip's end.
    pub looping: bool,
    /// Gain, 0 to 1.
    pub volume: f32,
    /// Playback speed, -3 to 3; negative plays backwards.
    pub pitch: f32,
    /// 0 plays the same everywhere, 1 is placed at the node.
    pub spatial_blend: f32,
    /// How the gain falls with distance, as far as the source is spatial.
    pub rolloff: Rolloff,
    /// Metres up to which the gain stays full.
    pub min_distance: f32,
    /// Metres at which the gain stops falling.
    pub max_distance: f32,
    /// Doppler strength, 0 (none) to 5.
    pub doppler: f32,
}

fn on() -> bool {
    true
}

/// Gain over the distance `d` from the listener.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Rolloff {
    /// `min_distance / d`.
    Logarithmic,
    /// Straight from 1 at `min_distance` to 0 at `max_distance`.
    Linear,
    /// Straight lines between points.
    Curve {
        /// `[d / max_distance, gain]`, both 0 to 1, in ascending distance.
        points: Vec<[f32; 2]>,
    },
}

/// Changes a source when its state is entered, and starts or stops it on entry and exit. Order on entry: stop, the
/// settings, play.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AudioAction {
    /// The source.
    pub source: AudioSourceIndex,
    /// Picks the source's clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<ClipChoice>,
    /// Sets its volume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<RandomRange>,
    /// Sets its pitch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<RandomRange>,
    /// Sets whether it loops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looping: Option<LoopSetting>,
    /// Stops it on entry.
    pub stop_on_enter: bool,
    /// Plays it on entry, after `delay`.
    pub play_on_enter: bool,
    /// Seconds from entry to play, 0 to 60.
    pub delay: f32,
    /// Stops it on exit.
    pub stop_on_exit: bool,
    /// Plays it on exit.
    pub play_on_exit: bool,
}

/// Which clip an [`AudioAction`] picks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipChoice {
    /// The clips to pick from.
    pub clips: Vec<AudioClipIndex>,
    /// How.
    pub order: ClipOrder,
    /// Leaves a source that is playing as it is.
    pub if_stopped: bool,
}

/// The order an [`AudioAction`] goes through its clips in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClipOrder {
    /// Any clip.
    Random,
    /// Any clip but the last one picked.
    RandomNoRepeat,
    /// One after the other, then from the first again.
    Cycle,
    /// The clip a state entry's value names, counted from 0; other values play nothing.
    Entry {
        /// The entry.
        entry: EntryIndex,
    },
}

/// A value drawn uniformly from `min` to `max`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RandomRange {
    /// Lowest value.
    pub min: f32,
    /// Highest value.
    pub max: f32,
    /// Leaves a source that is playing as it is.
    pub if_stopped: bool,
}

/// Whether a source loops from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoopSetting {
    /// The new setting.
    pub looping: bool,
    /// Leaves a source that is playing as it is.
    pub if_stopped: bool,
}

/// Samples per second of every compiled clip.
pub const SAMPLE_RATE: u32 = 48_000;
/// Samples per channel in each packet: 20 ms.
pub const PACKET_SAMPLES: u32 = SAMPLE_RATE / 50;

const MAGIC: &[u8; 8] = b"CIVBOPUS";
/// Magic, channels, pre-skip, samples.
const HEADER: usize = 8 + 1 + 2 + 4;
/// Largest Opus packet of one frame: its first byte and 1,275 bytes of frame (RFC 6716).
pub const MAX_PACKET: usize = 1276;

/// A clip's Opus packets, checked (ADR 0162). All integers little-endian:
///
/// ```text
/// "CIVBOPUS" | channels u8 (1 or 2) | pre-skip u16 | samples u32 | per packet: length u16, bytes
/// ```
///
/// Each packet is one 20 ms frame, so `n` packets always decode to `n * 960` samples per channel; the first
/// `pre_skip` of those are the encoder's delay, the next `samples` the clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpusClip<'a> {
    /// 1 or 2.
    pub channels: u8,
    /// Decoded samples per channel to drop at the start.
    pub pre_skip: u16,
    /// Samples per channel of the clip.
    pub samples: u32,
    packets: &'a [u8],
}

/// Why a blob is not an [`OpusClip`].
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OpusClipError {
    #[error("not an Opus clip")]
    BadMagic,
    #[error("truncated")]
    Truncated,
    #[error("{0} channels")]
    Channels(u8),
    #[error("a packet of {0} bytes")]
    PacketSize(usize),
    #[error("a packet that is not one 20 ms frame")]
    PacketLength,
    #[error("the packets hold more or less than the samples stated")]
    Samples,
}

impl<'a> OpusClip<'a> {
    /// Checks an untrusted blob. What it does not check is the packets' content, which only a decoder can.
    pub fn parse(blob: &'a [u8]) -> Result<Self, OpusClipError> {
        use OpusClipError as E;
        let (head, packets) = blob.split_at_checked(HEADER).ok_or(E::Truncated)?;
        if &head[..8] != MAGIC {
            return Err(E::BadMagic);
        }
        let clip = Self {
            channels: head[8],
            pre_skip: u16::from_le_bytes([head[9], head[10]]),
            samples: u32::from_le_bytes([head[11], head[12], head[13], head[14]]),
            packets,
        };
        if !(1..=2).contains(&clip.channels) {
            return Err(E::Channels(clip.channels));
        }
        let mut rest = packets;
        let mut count = 0u64;
        while !rest.is_empty() {
            let (len, after) = rest.split_at_checked(2).ok_or(E::Truncated)?;
            let len = usize::from(u16::from_le_bytes([len[0], len[1]]));
            if !(1..=MAX_PACKET).contains(&len) {
                return Err(E::PacketSize(len));
            }
            let (packet, after) = after.split_at_checked(len).ok_or(E::Truncated)?;
            if !is_one_20_ms_frame(packet[0]) {
                return Err(E::PacketLength);
            }
            count += 1;
            rest = after;
        }
        if count != Self::packets_for(clip.pre_skip, clip.samples) {
            return Err(E::Samples);
        }
        Ok(clip)
    }

    /// The packets a clip of `samples` with `pre_skip` takes.
    pub fn packets_for(pre_skip: u16, samples: u32) -> u64 {
        (u64::from(pre_skip) + u64::from(samples)).div_ceil(u64::from(PACKET_SAMPLES))
    }

    /// The packets, in order.
    pub fn packets(&self) -> impl Iterator<Item = &'a [u8]> + use<'a> {
        let mut rest = self.packets;
        std::iter::from_fn(move || {
            let (len, after) = rest.split_at_checked(2)?;
            let (packet, after) = after.split_at_checked(usize::from(u16::from_le_bytes([len[0], len[1]])))?;
            rest = after;
            Some(packet)
        })
    }

    /// The clip's length.
    pub fn seconds(&self) -> f64 {
        f64::from(self.samples) / f64::from(SAMPLE_RATE)
    }

    /// Writes a blob; an encoder whose packets do not make a valid clip gets the reader's error.
    pub fn write(channels: u8, pre_skip: u16, samples: u32, packets: &[Vec<u8>]) -> Result<Vec<u8>, OpusClipError> {
        let mut out = MAGIC.to_vec();
        out.push(channels);
        out.extend(pre_skip.to_le_bytes());
        out.extend(samples.to_le_bytes());
        for p in packets {
            let len = u16::try_from(p.len()).map_err(|_| OpusClipError::PacketSize(p.len()))?;
            out.extend(len.to_le_bytes());
            out.extend(p);
        }
        OpusClip::parse(&out)?;
        Ok(out)
    }
}

/// Whether a packet with this first byte holds exactly one frame of 20 ms (RFC 6716, section 3.1).
fn is_one_20_ms_frame(toc: u8) -> bool {
    let twenty = match toc >> 3 {
        silk @ 0..=11 => silk % 4 == 1,
        hybrid @ 12..=15 => hybrid % 2 == 1,
        celt => celt % 4 == 3,
    };
    twenty && toc & 3 == 0
}

/// Checks the bytes of every clip, which [`crate::validate`] does not see: each an [`OpusClip`], and all of them
/// within the caps on length and size.
pub fn check_clips<'a>(audio: &Audio, caps: &Caps, blob: impl Fn(BlobId) -> Option<&'a [u8]>) -> Result<(), String> {
    let (mut seconds, mut bytes) = (0.0, 0);
    for (i, c) in audio.clips.iter().enumerate() {
        let fail = |e: &str| format!("audio.clips[{i}]: {e}");
        if c.format != ClipFormat::Opus {
            return Err(fail("not Opus"));
        }
        let b = blob(c.blob).ok_or_else(|| fail("blob missing"))?;
        seconds += OpusClip::parse(b).map_err(|e| fail(&e.to_string()))?.seconds();
        bytes += b.len();
        if seconds > f64::from(caps.audio_seconds) {
            return Err(fail(&format!(
                "clips longer than {} seconds together",
                caps.audio_seconds
            )));
        }
        if bytes > caps.audio_bytes {
            return Err(fail(&format!("clips larger than {} bytes together", caps.audio_bytes)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// First byte of a stereo CELT packet with one 20 ms frame.
    const TOC: u8 = 0xfc;

    fn packets(n: usize) -> Vec<Vec<u8>> {
        (0..n).map(|i| vec![TOC, i as u8, 7]).collect()
    }

    #[test]
    fn a_clip_reads_back() {
        // 312 + 2000 samples need three packets.
        let blob = OpusClip::write(2, 312, 2000, &packets(3)).unwrap();
        let c = OpusClip::parse(&blob).unwrap();
        assert_eq!((c.channels, c.pre_skip, c.samples), (2, 312, 2000));
        assert_eq!(c.packets().map(<[u8]>::to_vec).collect::<Vec<_>>(), packets(3));
        assert_eq!(c.seconds(), 2000.0 / 48_000.0);
        // A clip may be empty: silence that ends at once.
        let blob = OpusClip::write(1, 0, 0, &[]).unwrap();
        assert_eq!(OpusClip::parse(&blob).unwrap().packets().count(), 0);
    }

    #[test]
    fn broken_clips_are_refused() {
        use OpusClipError as E;
        let good = OpusClip::write(1, 0, 960, &packets(1)).unwrap();
        let edited = |at: usize, v: u8| {
            let mut b = good.clone();
            b[at] = v;
            b
        };
        let cases = [
            (good[..14].to_vec(), E::Truncated),
            (good[..16].to_vec(), E::Truncated),
            (good[..good.len() - 1].to_vec(), E::Truncated),
            (edited(0, b'X'), E::BadMagic),
            (edited(8, 0), E::Channels(0)),
            (edited(8, 3), E::Channels(3)),
            ([&good[..11], &[0; 4], &good[15..]].concat(), E::Samples),
            (edited(15, 0), E::PacketSize(0)),
            (edited(16, 5), E::PacketSize(5 * 256 + 3)),
            // Two frames of 20 ms; one frame of 10 ms.
            (edited(17, TOC | 1), E::PacketLength),
            (edited(17, TOC - 8), E::PacketLength),
            // More samples than one packet holds, and a packet too many.
            (edited(12, 4), E::Samples),
            ([&good[..], &good[15..]].concat(), E::Samples),
        ];
        for (blob, expected) in cases {
            assert_eq!(OpusClip::parse(&blob), Err(expected), "{blob:?}");
        }
    }

    #[test]
    fn exactly_the_20_ms_configurations_pass() {
        // RFC 6716, table 2: configurations with a 20 ms frame.
        let twenty = [1, 5, 9, 13, 15, 19, 23, 27, 31];
        for config in 0..32u8 {
            assert_eq!(is_one_20_ms_frame(config << 3), twenty.contains(&config), "{config}");
        }
    }

    #[test]
    fn clips_are_capped_in_length_and_size() {
        let blob = OpusClip::write(1, 0, 48_000, &packets(50)).unwrap();
        let clip = |format| AudioClip {
            name: String::new(),
            format,
            blob: BlobId::of(&blob),
        };
        let mut audio = Audio {
            clips: vec![clip(ClipFormat::Opus); 2],
            sources: Vec::new(),
        };
        let check = |a: &Audio, audio_seconds, audio_bytes| {
            let caps = Caps {
                audio_seconds,
                audio_bytes,
                ..Caps::default()
            };
            check_clips(a, &caps, |_| Some(&blob))
        };
        let size = blob.len() * 2;
        assert_eq!(check(&audio, 2, size), Ok(()));
        assert!(check(&audio, 1, size).unwrap_err().contains("longer than 1 seconds"));
        assert!(check(&audio, 2, size - 1).unwrap_err().contains("larger than"));
        assert!(check_clips(&audio, &Caps::default(), |_| None).is_err());
        audio.clips[1] = clip(ClipFormat::Wav);
        assert_eq!(check(&audio, 2, size), Err("audio.clips[1]: not Opus".into()));
    }
}
