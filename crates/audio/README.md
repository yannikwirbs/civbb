# civbb-audio

Audio (design doc §13, ADRs 0158 and 0161). Engine crate; so far it needs neither `civbb-core` nor `civbb-format`.

- `mixer`: `mixer()` gives a `Control`, which adds sources, and a `Mixer`, whose `render` the audio callback calls: up to
  64 mono or stereo sources with a gain each, summed at 48 kHz, limited. It never allocates, frees, locks or waits.
- `level`: loudness protection: a normaliser per voice and the look-ahead limiter on the sum.
- `opus`: `Encoder` and `Decoder` for one voice: 20 ms mono frames, nothing for silence, any bytes decode to one frame.
- `playout`: the jitter buffer of one speaker: which packet to play when, what to conceal, how fast to play.
- `speaker`: one voice from its packets to its mixer source; `fill` is called every 5 ms, outside the callback.
- `capture`: cuts what the microphone gives into 20 ms mono frames for another thread; never allocates or waits.
- `resample`: any rate to 48 kHz, and the small speed changes `playout` asks for.
- `device`: `Output` keeps a stream open on the default device, opens it again when that changes, and steps the mixer by
  the clock while there is none. `Microphone` does the same for the default input.

Tests step the mixer by hand. `cargo test -p civbb-audio --test device -- --ignored --nocapture` plays a quiet tone and
checks what the device got (Windows), and opens the microphone for a moment, keeping nothing.
