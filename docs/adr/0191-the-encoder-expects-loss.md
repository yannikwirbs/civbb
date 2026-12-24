# 0191: The voice encoder always expects 5 % of its packets to be lost

Status: accepted
Date: 2026-12-24

Adds to ADR 0161 (the encoder's settings).

## Context

Opus frames lean on the frames before them, so a lost packet spoils several more. Told to expect losses, the encoder leans less on
them, for more bits (#243; ADR 0176 left it open). Is there one good value, or should it follow the loss the client sees?

## Decision

`packet_loss_perc` is 5, always. Measured with six generated voices (`crates/audio/tests/made`), 40 s each, with really lost packets:

| Told | Bits per second | Distance to the original, no loss | Voice over error in the 8 frames after a loss, 1 / 2 / 5 % lost |
| --- | --- | --- | --- |
| 0 % | 23,430 | 2.15 dB | 7.7 / 6.7 / 6.7 dB |
| 1 % | 23,930 | 2.16 dB | 9.4 / 8.3 / 8.3 dB |
| 2 % | 24,010 | 2.17 dB | 9.7 / 8.7 / 8.6 dB |
| 5 % | 24,070 | 2.19 dB | 9.9 / 8.6 / 8.6 dB |
| 20 % | 24,080 | 2.18 dB | 9.9 / 8.7 / 8.7 dB |

- **Following the real loss** would gain nothing: from 2 % on all values do the same, and on a line without loss the setting costs
  only the bits. A sender also does not know what its listeners lose.
- **Frames more than 3 dB too quiet** fall from 6.0 to 4.9 % when 2 % are lost; those too loud were rare already.
- In-band error correction stays off, as in ADR 0161.

## Consequences

- 2.7 % more voice traffic: about 640 bit/s per voice heard.
- It does not help whistling; the guard of ADR 0176 stays.
- Generated voices, not people.
- `crates/audio/tests/opus.rs` pins the bitrate and how fast a voice recovers.
