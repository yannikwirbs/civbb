# 0336: GPU and ffmpeg tests take turns

Status: accepted
Date: 2027-01-01

## Context

Tests fail while the PC is busy and turn gates red that have nothing to do with them.

- Tests that make and destroy Vulkan devices die now and then with `0xc0000005` (#385): about 1 in 110 runs with 14 to 16 at once, in a thread of the NVIDIA
  driver. No misuse on our side was found.
- Tests with ffmpeg ran into their 180 s.

## Decision

nextest runs at most 4 GPU tests and 2 ffmpeg tests at once, in every profile (`.config/nextest.toml`, test groups). nextest counts `threads-required`
against a group's `max-threads` too (with 4 and profile `pc`'s 3, one test ran at a time), so the groups' tests require 3 threads in every profile and
the groups have 12 and 6.

Not chosen: retries, which would hide real crashes; higher limits, which make a hang take longer; one device for all tests, as nextest runs each in its own process.

## Consequences

- Crashes in the driver should get rarer. Not shown: 0 of 664 runs crashed with 16 at once and 0 of 153 with 4; at 1 in 110 the first has a chance of 0.2 %,
  so the stress run doesn't bring the old crash back and can't judge the groups.
- The gate may take longer (#280): the 148 tests of the GPU filter took 21 s alone before and 26 s with the groups (one run each, other work on the PC; before `drive`, `desk`, `recording`, `shots`, `scenario_steps` and part of `start` were added).
- A new test file that makes a device has to be added to the group's filter.
- In profile `default` (GitHub), these tests now take 3 of the CPU's threads each.
