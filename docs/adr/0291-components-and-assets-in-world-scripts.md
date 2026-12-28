# 0291: Components and assets in world scripts: one table of properties, assets with numbers of their own

Status: accepted
Date: 2026-12-28

## Context

Scripts of real worlds (#340) switch renderers, colliders and materials, swap meshes, play sounds and write text. In ADR 0278 a
GameObject, its Transform and its scripts are one handle, and each thing a script does is an import. The ten projects use about 60
properties of 20 component types; an import with a getter and a setter for each would be the larger part of the interface.

## Decision

- **A component is a kind on an object**, one bit each: 0 `MeshRenderer`, 1 `SkinnedMeshRenderer`, 2 `MeshFilter`, 3 `BoxCollider`,
  4 `SphereCollider`, 5 `CapsuleCollider`, 6 `MeshCollider`, 7 `Rigidbody`, 8 `AudioSource`, 9 `ReflectionProbe`, 10 `Text`. Its handle
  stays the object's. `component(object, kinds)` gives the object if it has one of the kinds, else 0; `Renderer` and `Collider` are masks.
  Of several components of one kind on an object only the first exists.
- **Properties are numbers in one table** with the kinds that have them and the type of their value. Four pairs of imports read and
  write them all: `number` (f32; bool and enum too), `vector` (3 f32), `asset`, `text`. A new property is a line in the table and one
  in the compiler's library, not an import. The host has the same defaults as Unity where nobody has filled in a value.

  | number | property | type | kinds | default |
  | --- | --- | --- | --- | --- |
  | 0 | Renderer.enabled | number | 0, 1 | 1 |
  | 1 | Collider.enabled | number | 3 to 6 | 1 |
  | 2 | Collider.isTrigger | number | 3 to 6 | 0 |
  | 3 | Rigidbody.isKinematic | number | 7 | 0 |
  | 4 | AudioSource.volume | number | 8 | 1 |
  | 5 | AudioSource.pitch | number | 8 | 1 |
  | 6 | AudioSource.loop | number | 8 | 0 |
  | 7 | ReflectionProbe.mode | number | 9 | 0 |
  | 8 | ReflectionProbe.refreshMode | number | 9 | 0 |
  | 9 | ReflectionProbe.timeSlicingMode | number | 9 | 0 |
  | 10 | SphereCollider.radius | number | 4 | 0.5 |
  | 11 | Rigidbody.velocity | vector | 7 | 0 |
  | 12 | Rigidbody.angularVelocity | vector | 7 | 0 |
  | 13 | BoxCollider.center | vector | 3 | 0 |
  | 14 | BoxCollider.size | vector | 3 | 1 |
  | 15 | Renderer.sharedMaterial | asset: material | 0, 1 | none |
  | 16 | MeshFilter.sharedMesh | asset: mesh | 2 | none |
  | 17 | AudioSource.clip | asset: clip | 8 | none |
  | 18 | Text.text | text | 10 | empty |

- **Assets** (materials, meshes, textures, clips) are one list of the world, numbered from 1; their handle is that number with bit 30
  set, so no asset equals an object. `world.json` writes them `{"asset": n}`. The host knows each one's type and checks it.
- **Material values go by name**, as in Unity: `name_id` gives a name its number (`Shader.PropertyToID`), at most 4,096 of them; then
  `material_number`, `material_vector` (colours too), `material_asset` (textures) and `set_material_matrix` (a column at a time). What
  nobody has set reads as 0.
- **Deeds** (`play`, `stop`, `play_one_shot`, `play_at`, `render_probe`) are a list of the frame, at most 256, the rest is counted.
- **The host reports state, not calls**: which values the scripts changed since the last look, each once, with its last value. So a script
  that writes a thousand times a frame costs its own fuel only. Bounds: 65,536 material values, 1,024 blend shapes an object (past
  them a write is ignored), texts of 16,384 units (a longer one stops the module).
- **`wants(object)`**, one more export: a bit for each event (ADR 0290) that some script on the object has a method for, whether active or
  not. The client asks once, to know what can be pressed.

## Consequences

- What the client cannot show of these changes it has to say once (ADR 0155); it fills in no components yet, so there `GetComponent`
  gives null. The exporter has to write them into the world first.
- Not built: `material`/`mesh` (copies made while running), `sharedMaterials`, `MaterialPropertyBlock`, keywords, `GetComponents` and the
  `InChildren` forms, `GetComponent(typeof(T))`, UI other than `Text`, `Animator`, `isPlaying`. They stay errors with a place.
