# 0176: After a loss a voice gets no louder than it was: a guard between decoder and normaliser

Status: accepted
Date: 2026-12-23

## Context

#231, a known weakness from ADR 0161: after a lost frame Opus can bring a pure gliding tone (whistling, singing) back many
times too loud. Measured with glides between 300 and 3,500 Hz at our settings:

- It is not one loud frame. The tone comes back too quiet, grows within some five frames and ends at full scale: +22 dB for a
  tone at -23 dBFS. After one lost frame it can go on for more than 5 s, or stop and break out again: the error in the
  codec's state lies hidden for up to 4.5 s, as a pure tone never flushes it.
- It needs no lost frame either: a decoder that joins a whistle midway does the same (who comes near or connects), and so does
  one after a pause, for whose first frames it made something up.
- After the normaliser that is up to 13 dB too loud for a moment, then too quiet for seconds, as its gain comes back slowly.
- Speech is mostly spared: with a frame lost every second, at most one in 500 is more than 3 dB louder than without the loss.

## Decision

1. **`level::Guard`, per voice, between the decoder and everything that reads the voice** (lips, resampler, normaliser). While
   the codec counts as unsettled, a frame whose loudest 5 ms have more than 3 dB over the loudest 5 ms the voice had lately
   is turned down to that. The gain moves over 5 ms; no frame of delay is added, nothing is allocated.
2. **Unsettled** is a codec for 5 s after a frame it made up or refused, after packets it never got (many lost at once, or
   skipped to catch up), at its beginning, and after each frame that was too loud. Settled, the guard changes no sample.
3. **A blast and a word that starts in the gap are told apart by what the voice was before,** not in the last frame but at its
   loudest: that is forgotten by only 0.5 dB a second, and not in pauses. A word is as loud as the words before it, so it
   passes; a blast is louder than anything the voice did.
4. **Who really gets louder** cannot be told from a blast. It is let through slowly, 3 dB for each second of being louder. That
   costs little, because the normaliser would turn the louder voice down to the same level anyway.
5. **Two bounds keep a wrong memory harmless.** A new voice is taken for a common one, with its loudest 5 ms at -17 dBFS. And the
   memory never falls below -32 dBFS, which the normaliser makes a common voice of, so that the first word after a long noisy
   quiet is not swallowed.
6. **In the speaker, not in `Decoder`,** so avatar sounds (ADR 0169), which use the same decoder, are not touched. They lose no
   packets, and each of their packets is held to a voice's loudness already.

Not done:

- **Telling the encoder to expect losses** makes it lean less on earlier frames. That spares singing (time too loud from 5.5 to
  0.4 %) for 1 to 4 % more bits, but not glides, and only helps with senders that do it.
- **A fresh decoder once it runs away** starts from an equally wrong state and mostly runs away again, even if one knew the right
  level.

## Consequences

- **Whistling:** after a loss at most 3.6 dB over the level before it (and the growth below), where it was up to 16; heard, after normaliser and
  limiter, at most 3 dB. A decoder that joins midway: 5 dB. A blast that goes on may grow by the 3 dB a second that a louder
  voice gets; the normaliser follows that. With 2 % lost for ten seconds, tones at -20 and -11 dBFS are heard at most 5.5 and
  4.4 dB over a common voice, without the guard 11.8 and 6.9.
- **Only the level is mended.** What the codec gives during a blast is distorted, and stays so.
- **A whistle much quieter than a common voice** may come back as loud as one: at -29 dBFS up to 8 dB over it, without the guard
  14.
- **Speech,** three Windows voices through Opus, with and without the guard, 2 % lost: quiet ones (-27 dBFS and less) are the same
  to the sample. At common loudness (-19 to -22 dBFS) 1 to 5 % of the frames are turned down, which is heard as at most 2.1 dB
  less, in 99 % of the frames 1.4 dB or less. Loud ones (-13 to -16 dBFS): 10 to 17 %, at most 3.5 dB less. Nearly the same
  holds without any loss, as it comes from the beginning and from pauses. Real people were not tried.
- **Lips** (ADR 0172) read the guarded voice, so a blast no longer opens the mouth wide at once. Speech's visemes
  differ in at most 1 % of the frames, for loud voices 2.4 %.
