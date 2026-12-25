# civbb-audio

Audio (design doc §13, ADRs 0158, 0161, 0165, 0169, 0172, 0176 and 0187). Engine crate; of `civbb-format` it needs only the visemes.

- `mixer`: `mixer()` gives a `Control`, which adds sources, and a `Mixer`, whose `render` the audio callback calls: up to
  64 mono or stereo sources with a gain each, summed at 48 kHz, turned down by `Control::set_volume`, limited. It never
  allocates, frees, locks or waits.
- `spatial`: `Source::place` says from which direction a `Spec::spatial` source is heard and how loud; each ear gets its own
  filter. `Falloff` is the gain by distance. `build.rs` makes the filters' table, with the delay formula of `ear`.
- `level`: loudness protection: a guard per voice against the blasts Opus makes of a whistle after a loss, a normaliser per
  voice, and the look-ahead limiter on the sum.
- `opus`: `Encoder` for one voice, 20 ms mono frames, nothing for silence; `Decoder` for a voice or a clip, any bytes decode to
  one frame.
- `playout`: the jitter buffer of one speaker: which packet to play when, what to conceal, how fast to play.
- `speaker`: one voice from its packets to its mixer source; `fill` is called every 5 ms, outside the callback.
- `lips`: `Lips::read` gives the viseme and loudness of 20 ms of a voice (`Speaker::mouth` for a voice heard).
- `clip`: `Clip` holds an avatar's sound as Opus packets; `Player` decodes one into its mixer source while it plays, at any
  speed, looping without a gap, never louder than a voice; `fill` is called every 10 ms, outside the callback.
- `capture`: cuts what the microphone gives into 20 ms mono frames for another thread; never allocates or waits.
- `process`: `Processor` takes echo and noise out of the microphone's frames and raises quiet voices, each part switched by
  `Parts`; it needs what `Control::played` gives, and runs on the voice thread.
- `resample`: any rate to 48 kHz, and the small speed changes `playout` asks for.
- `device`: `Output` keeps a stream open on the default device or the one chosen from `outputs()`, opens it again when
  that changes, and steps the mixer by the clock while there is none. `Microphone` does the same for inputs.

Tests step the mixer by hand. `cargo test -p civbb-audio --test all device:: -- --ignored --nocapture` plays a quiet tone and
checks what the device got (Windows), and opens the microphone for a moment, keeping nothing.
`cargo bench -p civbb-audio --bench callback` measures what the callback costs, `--bench clip` what decoding clips does,
`--bench process` what processing the microphone does. `cargo test --release -p civbb-audio --test all by_hand -- --ignored
--nocapture` records the microphone while a voice plays and writes it, before and after, to `scratch/`.

The ear responses are from the SADIE II Database, subject D1 (Neumann KU 100), The Audio Lab, University of York (Cal
Armstrong, Lewis Thresh, Gavin Kearney), Apache License 2.0, <https://doi.org/10.5281/zenodo.12092466>, reduced and resampled
in direction. Binaries that contain this crate must carry this notice.
