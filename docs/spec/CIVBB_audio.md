# `CIVBB_audio`

Root-level. Audio sources and the clips they play (ADR 0162). A source plays its clip when its node becomes active, or
when an `audio` action of `CIVBB_behaviour` says so. Schema:
[`schema/CIVBB_audio.schema.json`](schema/CIVBB_audio.schema.json).

## Fields

- `clips`: each a `name`, the glTF `buffer_view` holding the file and its `mime_type`, `audio/wav`: integer (8 to 32
  bits) or 32-bit float samples, one or two channels, 8,000 to 192,000 samples per second. The compiler resamples to
  48 kHz and encodes them as Opus.
- `sources`:
  - `node` it sits on. A source sounds only while that node and its ancestors are active and it is enabled.
  - optional `enabled`, default true; becoming true counts as the node becoming active.
  - optional `clip` it starts with; `play_on_active`: start it from the beginning whenever the node becomes active;
    `looping`.
  - `volume`, 0 to 1; `pitch`, the playback speed, -3 to 3, negative backwards.
  - `spatial_blend`: 0 plays the same everywhere, 1 is placed at the node.
  - `rolloff`, the gain over the distance `d` in metres, with full gain up to `min_distance`: `logarithmic`
    (`min_distance / d`, no lower than at `max_distance`), `linear` (from 1 at `min_distance` to 0 at `max_distance`)
    or `curve` (`points` of `[d / max_distance, gain]` joined by straight lines).
  - `doppler`: strength of the Doppler effect, 0 to 5, times `spatial_blend`: 1 shifts the pitch as in air (343 m/s).

A platform may play less than a file asks for: avatars are capped in volume, distance and sounding sources, and users
can switch their sounds off.

## Rules

Nodes, clips and buffer views exist. Numbers lie in the ranges above; distances are finite, 0 or more and
`max_distance` at least `min_distance`. A curve has 1 to 64 points, both numbers 0 to 1, in strictly ascending distance.

At most 256 clips and 256 sources. All clips together last at most 600 seconds and take at most 16 MiB encoded; a clip
that passes the length cap or cannot be read is compiled as silence, with a warning.
