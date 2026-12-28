# 0284: Worlds from plain models

Status: accepted
Date: 2026-12-28

## Context

The format carries a world (ADRs 0270, 0271, 0281) and the client runs its scripts, but nothing made a world package.

## Decision

- **As items** (ADR 0217): a plain model and a settings file, `civbb build <model> --world <settings.toml>`: name, rules,
  stations (nodes by name or number) and the compiled Wasm module, a file beside it.
- **Nodes keep their numbers.** The module names them (handle = index + 1) and may move or hide any, so a world's nodes are
  not pruned. A model whose nodes the import has to reorder (child before parent, several roots) is refused when the settings
  name a module or a node by number.
- **No merging.** Merged meshes could not be moved, and what is skinned is not walked on. The other stages are unchanged.
- **The module is not loaded at build time**, only its magic number checked: the client says what is wrong with it, and
  `wasmtime` stays out of the creator's tool.
- The client shows a file with `view --world-file`, signed by a trusted key.

## Consequences

A world draws as many meshes as its model has. The Unity exporter for scenes and compiling its scripts come later (#343).
