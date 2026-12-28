# 0292: The world export takes the scene's UdonSharp scripts along

Status: accepted
Date: 2026-12-28

## Context

The Unity exporter writes a scene as a world (ADR 0288) without its scripts. `tools/script-compiler` (ADR 0279) needs the
sources and a `world.json` of the script instances with their inspector values. A project's code is mostly not for Udon.

## Decision

- **A script** is every component of an exported object whose class derives from `UdonSharp.UdonSharpBehaviour`, by name:
  UdonSharp 1.x keeps the C# component with the inspector's values beside the `UdonBehaviour` that runs it, so the exporter
  reads the values by reflection and links no SDK code (ADR 0042). Order: hierarchy, then components.
- **References** are scripts and exported objects. Assets and objects that are not exported are null and counted; field
  types our compiler has no use for are left out and counted.
- **Sources** are those of the assemblies the scripts are in and of those these reference, without Unity's, the SDK's and
  our packages.
- **`script-compiler --reach`** compiles of them only what the classes of `world.json` reach, by name and without binding:
  a file too many is an error in unused code at worst, a file too few would be an error that is none. Binding first would
  need every file to compile. Types the library declares are not followed.
- **The compiler** is a .NET program beside `civbb` (`script-compiler/script-compiler.dll`), run with the .NET that
  Unity brings; nothing for the creator to install.
- **A script that does not compile does not stop the export**: the world goes out without any script, each error is in the
  console with its place, and the window says so (ADR 0155). A creator sees the world stand before its scripts work.

## Consequences

Assets referred to by scripts wait for numbers in the world (ADR 0291). Scripts in precompiled DLLs have no source and
are an error. Graphs (`UdonBehaviour` without a C# script) are left out and counted.
