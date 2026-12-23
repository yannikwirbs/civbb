# civbb-audio

Audio (design doc §13, ADR 0158). Engine crate; so far it needs neither `civbb-core` nor `civbb-format`.

- `mixer`: `mixer()` gives a `Control`, which adds sources, and a `Mixer`, whose `render` the audio callback calls: up to
  64 mono or stereo sources with a gain each, summed at 48 kHz, limited. It never allocates, frees, locks or waits.
- `level`: loudness protection: a normaliser per voice and the look-ahead limiter on the sum.
- `opus`: `Encoder` and `Decoder` for one voice: 20 ms mono frames, nothing for silence, any bytes decode to one frame.
- `device`: `Output` keeps a stream open on the default device, opens it again when that changes, and steps the mixer by
  the clock while there is none.

Tests step the mixer by hand. `cargo test -p civbb-audio --test device -- --ignored --nocapture` plays a quiet tone and
checks what the device got (Windows).
