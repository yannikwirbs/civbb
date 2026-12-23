//! Audio sources and clips of a source document: `CIVBB_audio` and Unity dialect 1's `X_audio`, which share one shape
//! (ADR 0162). Clips are WAV files in buffer views.

use civbb_format::BlobId;
use civbb_format::audio::{Audio, AudioClip, AudioSource, ClipFormat};
use schemars::JsonSchema;
use serde::Deserialize;

use super::Importer;

/// `CIVBB_audio`: audio sources and the clips they play.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AudioExtension {
    /// Clips, indexed by sources and by the state machine's audio actions.
    #[serde(default)]
    clips: Vec<Clip>,
    /// Sources, indexed by the state machine's audio actions.
    #[serde(default)]
    sources: Vec<AudioSource>,
}

/// One clip: a file embedded in the document.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Clip {
    /// Name.
    name: String,
    /// The glTF buffer view holding the file.
    buffer_view: u32,
    /// What the file is.
    mime_type: MimeType,
}

/// Clip file types.
#[derive(Deserialize, JsonSchema)]
enum MimeType {
    /// WAV with integer or float samples, one or two channels.
    #[serde(rename = "audio/wav")]
    Wav,
}

impl Importer<'_> {
    /// Reads the clips' files into blobs and maps the sources' nodes. `ext` names the extension in errors.
    pub(super) fn audio(&mut self, ext: &str, x: AudioExtension) -> Result<Audio, String> {
        let cap = self.caps.audio_clips;
        if x.clips.len() > cap {
            return Err(format!("{ext}: {} clips exceeds cap {cap}", x.clips.len()));
        }
        let doc = self.doc;
        let mut audio = Audio::default();
        for c in x.clips {
            let fail = |e: &str| format!("{ext}: clip {:?}: {e}", c.name);
            let view = (doc.views().nth(c.buffer_view as usize)).ok_or_else(|| fail("buffer view does not exist"))?;
            let end = view.offset().checked_add(view.length());
            let bytes = end
                .and_then(|end| self.buffers[view.buffer().index()].get(view.offset()..end))
                .ok_or_else(|| fail("buffer view out of bounds"))?;
            let MimeType::Wav = c.mime_type;
            if !bytes.starts_with(b"RIFF") {
                return Err(fail("not a WAV file"));
            }
            let blob = BlobId::of(bytes);
            self.blobs.entry(blob).or_insert_with(|| bytes.to_vec());
            audio.clips.push(AudioClip {
                name: c.name,
                format: ClipFormat::Wav,
                blob,
            });
        }
        audio.sources = x.sources;
        for s in &mut audio.sources {
            s.node = self.x_node(ext, s.node)?;
        }
        Ok(audio)
    }
}
