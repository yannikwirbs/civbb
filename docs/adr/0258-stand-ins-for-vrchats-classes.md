# 0258: Stand-ins for VRChat's classes

Status: accepted
Date: 2026-12-27

## Context

The exporter read VRChat components only in a project with the VRChat SDK (ADR 0042); without it they are missing scripts,
whose data Unity does not show. A creator then needs VRChat's SDK to bring an avatar here. Our code may not contain or read
the SDK (ADR 0155).

## Decision

- The exporter's package has its own classes with VRChat's simple class names and serialized field names (`Runtime/`, assembly
  `Civbb.Exporter.StandIns`). `[StandsFor]` names the class each one stands for, and the exporter goes by that name, so
  nothing else in it asks whether the SDK is there. They hold data and do nothing.
- Names and values come from avatar files, our own exports and VRChat's public documentation, never from the SDK's files.
- `Batch.Import` in a project without the SDK imports a rewritten copy of the `.unitypackage`: references to VRChat's classes
  name our class files. The package and the project's files stay as they are, and with the SDK nothing changes.
- A reference is recognised by its fileID alone. For a class in a DLL that is the start of the MD4 of its namespace and name,
  Unity's public rule, so there is no table of guids to keep, and any SDK version's DLL matches. References of `type: 2`
  (assets) and to the DLLs' base classes stay.
- Only text assets are rewritten, up to 512 MB each; everything else in the package is copied byte for byte.

## Not confirmed by a file

No avatar file at hand has these values, whose meaning is from the documentation or our own exports: `lipSync` 1 and 4;
`eyelidType` 1; playable layer type 1; menu controls 201 and 202; PhysBone `multiChildType` 1 and 2 and `allow*` 2; collider shape
0; every contact shape and receiver type; layer control's playable 0, 2 and 3; playable layer control's 1 to 3; driver types 1 to 3;
collider states 1 and 2; every play audio setting. `standin.glb` is made with some of them, which shows that we read them as we
mean them, not that VRChat does.

## Consequences

- An avatar's components export without VRChat's SDK. `StandInCase` in `tools/unity-truth` makes a package in code and
  `crates/pipeline/tests/standin.rs` checks each part of its export; it runs after changes to the stand-ins or the exporter.
- A field that VRChat adds or renames is missing here until a stand-in has it; a field a file lacks has our default.
- Assets already in a project, imported without the rewriting, keep their missing scripts: import the package again.
- Assets in binary form are not rewritten.

### SDK clips

An avatar's references to the SDK's own clips (`proxy_*`) and blend trees are empty without it.

### SDK masks

So are references to the SDK's avatar masks.

### Standard colliders

The SDK sizes automatic ones; a stand-in descriptor has none, which the export counts as left out.
