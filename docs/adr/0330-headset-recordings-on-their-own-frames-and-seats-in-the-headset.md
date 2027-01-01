# 0330: Headset recordings play on their own frames, and a seat brings the headset down to it

Status: accepted
Date: 2027-01-01

## Context

The owner's second recorded headset session (#174) was played again as ADR 0319 has it, on a fixed clock: it opened other menu pages than the owner had, never flew and never sat down. Walking with
uneven frames ends elsewhere, as ADR 0322 measured at the desk, and a driven run's menu lacked the Voice page a window has.

On the bench the avatar stood through the seat (#399): the owner stood in the room, and nothing lowered the play space, so the head pulled the body up out of the sit pose.

## Decision

1. A scenario's `headset = "<file>"` plays the recording frame by frame, with its times as the clock and the menu of a window with sounds. The recording says what `rate`, `view` and `steps`
   would, so these are errors beside it; it ends with the recording or at `limit`. The log has each quest ticked off as the event `quest`. Supersedes "on the scenario's clock" in 0319 point 2.
2. The log says for each hand what its trigger would press, what it would take, what it holds, and whether it is closed or pulls.
3. On a seat where the avatar sits, the play space goes where the headset has the head's bone as the built-in sit pose has it, looking ahead. Getting up gives the height back. The
   user's height, and so `Upright` and the posture, count as if they stood in the room. Seated mode or My height changed on the seat fits it again.

## Consequences

- The recorded session sits down in the same frame as the owner did, and flies and lands as they did. A change to walking, seats or turning makes a recording go elsewhere after that point:
  to judge what comes later, play it with the change switched off.
- Who sits down in the room only after taking the seat sinks into it by that much; taking the seat again fits it.
- Floor poses in a headset have the same fault and are not changed.
