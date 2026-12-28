# Lessons: avatar data

Read before working on Booth archives, Blender conversions, GLB files, meshes or goldens. Add a line whenever something costs more than one attempt.

- Booth archives: zip names are Shift-JIS without the UTF-8 flag (`corpus/extract_zip.py` decodes them), FBX textures point at the author's absolute paths (`corpus/fbx_to_glb.py` relinks by file name), and Blender images report `has_data = False` until loaded, so check file existence instead. Always run Blender with `--factory-startup --disable-autoexec` on third-party files.
- meshoptimizer (`meshopt` crate): `LockBorder` keeps open edges, and seams stay closed on manifold surfaces, but
  an edge three or more faces share can open (its faces go by collapsing their third vertex; locking the edge's
  vertices does not help). Check simplified meshes with vertices welded by position and edge use counts, not raw
  indices: wedges (split normals, UV seams) make every flat-shaded edge look open.
- Goldens pin counts, not encoded sizes: the signed lean package was 125,221 bytes on Windows and 125,199 on the
  Ubuntu runner with every count equal. `serde_json::Value` sorts keys (no `preserve_order`), so a golden written
  through it is alphabetical; compare by value.
- Blender's GLB morph targets are sparse accessors without a `bufferView`; scratch GLB readers must handle sparse.
  The Unity export shares one attribute set across a mesh's primitives, so count vertices per accessor, not per
  primitive. Install numpy with `python -m pip install --user numpy` for such scripts.
- Blender conversions can hold zero-area triangles (two corners at one position after welding). Mesh checks that
  count welded edges must skip them: their zero-length edge looks like an open border, and simplifiers drop them (#74).
- The glTF importer renames duplicate sibling names (`Body`, `Body (1)`), so imported Unity paths are unique: a test
  that adds a duplicate node to check "first node wins" sees the renamed one instead.
- UniVRM marks MToon 1.0 materials `KHR_materials_unlit` too, for viewers without MToon: read normal map and emission from the glTF
  material, not from the imported base (#251).
- MikkTSpace wants V up (`-v` for glTF); its sign is then glTF's `w` (#251).
- Exported node scales are full of 0.99999 (up to 1e-4 off): compare axes with a tolerance (#253).
- UniVRM's migration from 0.x to 1.0 is not what 0.x shows (the rim colour's space, the outline width's channel and colour space): check
  `MToon.shader` and `MToonCore.cginc` (#266).
- The Unity dialect fixture's UVs are all 0, so tangent tests on it need another UV accessor (#266).
- `unity_dialect::emission_file` keeps the fixture's first clip, which animates `_Color.r`: empty `X_animator.clips[0].curves` when testing colour curves (#321).
- `civbb_corpus::world()` has all its meshes on node 0, and `to_glb`/`to_source_glb` take one mesh per node: give each a child node first, appended last so that the numbers of the others hold (#343).
