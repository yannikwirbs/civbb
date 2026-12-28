# 0311: What a world's scripts set on a material by Unity's property names

Status: accepted
Date: 2026-12-29

## Context

Scripts set material values by the property names of Unity's shaders (ADR 0291). After the import a material is one of our models and
the names are gone (ADR 0090). Counted in the scripts of the ten projects (ADR 0279), without editor code, comments and animators:

| project | calls | names | written through |
| --- | --- | --- | --- |
| VR-Stage-Lighting | 277 | about 60, all of its own shaders | property blocks (62), `material` |
| VRCBilliards | 34 | `_MainTex` 6, `_Color` 4, else of its own shaders | `sharedMaterial`, material fields |
| VVMW | 13 | from the inspector | property blocks, `material`, `sharedMaterial` |
| USharpVideo | 10 | from the inspector, `_MainTex`, `_IsAVPro` | `material`, property blocks |
| VRC-Ender-3 | 7 | `_Color` 1, else of its own shader | `sharedMaterial` |

UdonVoiceUtils has one example (`_Color`, property block), the others nothing. So of what we could show, scripts use the main colour and the main
texture; most other names belong to shaders made for that one project.

## Decision

- **The world's document carries the names**: `Scripts::names` lists, for a material asset, a name, what it means for our material
  and its value at the start. The pipeline writes it, since it alone knows the shader family; the client knows no shader. Empty lists are
  left out, so older worlds keep their bytes and `FORMAT_VERSION` stays, as with ADR 0294's lists.
- **Known names**, each only where the material's family reads it (ADR 0099's families) and our material has the place for it: `_Color`
  (`_BaseColor` of UTS2), `_MainTex`, `_EmissionColor` (`_Emissive_Color` of UTS2), `_EmissionMap`, `_Metallic`, `_Glossiness`, `_Cutoff`.
  A shader we don't know has `_Color`, `_MainTex` and `_Cutoff`. No guessing from similar names (`_Colour`, `_ClothColour`).
- **A name's meaning is data**: colour (field, whether it is sRGB-encoded, factors that the import multiplies in, whether alpha is one of them,
  the shade that follows it), number, or texture. `[HDR]` colours are taken as given, others decoded, as the saved ones are (ADR 0062). One function,
  in `civbb-anim`, applies it. The start value applied to the imported material changes nothing; a name for which that fails is not listed.
- **Values are kept, shown or not**: a script reads back what it set, under every name. A name the material does not list is said once by
  name (ADR 0155). A listed name reads its start value; one that is not listed reads 0 until it is set.
- **`sharedMaterial` is the asset**: a value set on it shows on every renderer that has the material, as in Unity.
- **`Renderer.material` and `MaterialPropertyBlock` stay compile errors with a place.** Taking them for `sharedMaterial` would colour other
  objects too. When they are built: `material` is a copy that belongs to the renderer, made at the first read, with an asset number
  the host gives; a block is values over a renderer's materials that change neither. The projects that use them set them on
  video screens and on shaders of their own, neither of which we show yet.
- The exporter writes nothing new: `X_toon_material` (ADR 0043) has the saved properties.

## Consequences

- Billiards changes its balls' texture and the markers' colour; its cloth, cues and score card keep their first colours until custom shaders are
  translated (design doc §10).
- `SetVector` on a known colour is taken as `SetColor`: the host does not tell them apart.
- A renderer whose material values an animator moves keeps its own copy and does not follow the script.
- Not built: tiling (`_MainTex_ST`, `SetTextureOffset`), keywords, `HasProperty`, `renderQueue`, shade, rim, outline and matcap names.
- Not measured in Unity: `SetColor` on an `[HDR]` property while running; taken to be as for saved values.
