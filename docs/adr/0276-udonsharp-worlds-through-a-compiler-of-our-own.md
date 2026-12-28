# 0276: UdonSharp worlds are a goal of Phase 2, from C# source, through a small compiler of our own

Status: accepted
Date: 2026-12-28

## Context

ADR 0153 asked for a spike before Phase 2 is split (#213): do the scripts of a real UdonSharp world run as Wasm, and how much of Unity's and
the platform's API do such worlds use? ADR 0004's gate is that 70 % of a world corpus runs unchanged.

**What scripts use** (ten open-source projects, 215 scripts, 46,752 lines; places in the code, not calls at run time): 9,300 uses of 796 members from outside
("externs"). 97 externs cover 70 % of the uses, but a project runs only when it has all of its own: 1 project with 62 externs, 3 with 178, 5
with 324, 7 with 449. Missing systems by projects that use them: UI canvases 9, moving players and voice settings 6, video players 4, data containers
and JSON 2, persistence 2.

**One world run** (a billiards table: 9 scripts, 5,742 lines, 152 externs), unchanged, over a small stand-in for Unity, through one break shot
of 830 frames:

| | .NET itself | our emitter | NativeAOT-LLVM |
| --- | --- | --- | --- |
| Ball positions | reference | every bit equal | one of 830 frames differs, in the last bit |
| Module | | 60 kB | 2.26 MB |
| Compile, load precompiled | | 12 ms, 0.5 ms | about 300 ms, 1.7 ms |
| Instantiate to the end of `Start`, warm | | 0.3 ms | 11 ms |
| Memory | | 5 kB a game, nothing freed | 51 MiB |
| Moving frame, mean / p99 | 0.0009 / 0.0015 ms | 0.0047 / 0.0077 ms | 0.0016 / 0.0025 ms |
| Host calls in a moving frame | | 89 | none: the stand-in is inside the module |

With fuel counted a frame of ours takes 0.0057 ms, with epochs 0.0054 ms. The times of the two modules cannot be compared directly: ours crosses into a host
written in .NET for every transform (17 ns for an empty call). How much of its frame the scripts themselves take was not measured. Either way a frame
costs about a two-thousandth of the 11 ms a headset has.

The emitter has 1,414 lines and covers what this world uses: no `foreach`, `switch`, properties, interpolation, inheritance or freeing of memory.
The ten projects use these too.

## Decision

1. **UdonSharp worlds stay a goal of Phase 2, from C# source.** Udon graphs and programs without source (design doc §10, "Assembly second") are left out
   until somebody has a world that needs them.
2. **A compiler of our own:** Roslyn reads and checks the C#, its `IOperation` tree is written straight to Wasm. Roslyn does the hard part, so what is left
   is small, and the result keeps to the 16 MB an actor may have (design doc §11). NativeAOT-LLVM does not: 51 MiB and a garbage collector per instance, and a prerelease
   compiler from an experimental feed.
3. **The shape that worked is kept:** structs flattened to values, scripts and arrays in linear memory, engine objects and strings as handles of the host,
   bounds and null checks that trap, floats computed as .NET does. Anything not supported is an error with file and line.
4. **All scripts of a migrated world are one actor,** one module with one memory, run in order; what they write they read back at once. Design doc §11 makes each script
   instance an actor that reads a snapshot and sends messages. UdonSharp scripts call each other directly, set each other's fields and read
   back transforms they have just set. Native worlds keep the design doc's model.
5. **Externs are added project by project,** in the order that completes projects soonest, not by how often they are used.
6. **Phase 2's gate** becomes: the scripts of five of these ten projects compile unchanged and their worlds can be played; for the others the list of what is missing is
   known. 70 % would need 449 externs with UI, video and data containers, more than a phase should promise from one world run so far.

## Consequences

- Supersedes the gate of Phase 2 in ADR 0004, and changes design doc §10 (Udon worlds) and §11 (actors) as points 1, 4 and 5 say.
- Phase 2 can be split. First the script host with limits, and the compiler beside it, on this world as the first test.
- Open, each for the issue that meets it: how memory and handles are freed; whether the compiler's modules speak WIT or a flat list of imports; where the compiler runs
  (a .NET program of its own, or inside Unity, which brings Roslyn along).
- Not tested: networking between two players, UI, real physics, and a world with many script instances. Host calls are the cost to watch: 34 of the 89 only fetch
  an object's transform.
- The spike's code is throwaway and not in the repository, and neither are the projects' sources.
