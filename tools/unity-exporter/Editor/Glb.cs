// Writes a prefab's hierarchy as GLB (ADR 0038): nodes, one mesh per renderer with a primitive per submesh, skins,
// morph targets, materials with their main texture, the humanoid map as X_avatar, and with ADR 0041 the animator
// (X_animator), Unity constraints (X_constraints) and audio sources (X_audio).
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using UnityEditor;
using UnityEngine;
using static Civbb.Exporter.Json;

namespace Civbb.Exporter
{
    public static class Glb
    {
        /// The GLB bytes and a one-line summary of what went in. `layers` names the controllers that fill the
        /// animator's layer groups, in order (`Base=<asset path>`); empty writes no animator.
        public static (byte[] glb, string report) Write(GameObject root, IList<(string group, string path)> layers) =>
            WriteListed(root, layers, new List<(string what, int count)>());

        /// As `Write`, and adds to `dropped` what was left out, by kind.
        public static (byte[] glb, string report) WriteListed(GameObject root, IList<(string group, string path)> layers,
            List<(string what, int count)> dropped)
        {
            var w = new Writer();
            w.Run(root.transform);
            // VRChat components (ADR 0042); `layers` from the command line overrides the descriptor's.
            var vrc = new VrcExport(root.transform, w.NodeIndex);
            if (layers.Count == 0)
            {
                layers = vrc.Layers();
            }
            w.Viewpoint = vrc.Viewpoint();
            w.Face = vrc.Face();
            w.Humanoid(root.transform);
            var audio = new AudioExport(new[] { root.transform }, w.NodeIndex, bytes => w.View(bytes, null), vrc.Skip);
            var animator = AnimatorExport.Write(root.transform, layers, vrc.Skip, vrc.Masks, w.MaterialFor, w.Submesh, audio);
            // What works in Unity from the start: components that are off, and that no clip switches on, do nothing there.
            vrc.SwitchedOn = animator.switchedOn;
            void Put(string name, string json)
            {
                if (json != null)
                {
                    w.extensions[name] = json;
                }
            }
            Put("X_animator", animator.json);
            var constraints = ConstraintExport.Write(root.transform, w.NodeIndex, vrc.Works, vrc.Skip, vrc.Constraints());
            Put("X_constraints", constraints.json);
            Put("X_dynamics", vrc.Dynamics());
            Put("X_contacts", vrc.Contacts());
            Put("X_expressions", vrc.Expressions());
            Put("X_audio", audio.Extension());
            vrc.CountOthers();
            w.Lost(vrc.Skip);
            w.Dropped = vrc.Dropped();
            dropped.AddRange(vrc.Skipped());
            return (w.Finish(), $"{w.Report()}; {animator.report}; {constraints.report}; {audio.Report()}; {vrc.Report()}");
        }

        internal sealed class Writer
        {
            const int Float = 5126, UnsignedShort = 5123, UnsignedInt = 5125;
            const int ArrayBuffer = 34962, ElementArrayBuffer = 34963;

            readonly MemoryStream bin = new MemoryStream();
            readonly List<string> views = new List<string>(), accessors = new List<string>(), meshes = new List<string>(),
                skins = new List<string>(), materials = new List<string>(), textures = new List<string>(),
                images = new List<string>(), nodes = new List<string>();
            readonly Dictionary<Transform, int> nodeIndex = new Dictionary<Transform, int>();
            readonly Dictionary<Material, int> materialIndex = new Dictionary<Material, int>();
            readonly Dictionary<string, int> textureIndex = new Dictionary<string, int>();
            /// Per renderer, the glTF primitive of each submesh, -1 for one left out.
            readonly Dictionary<Transform, int[]> submeshes = new Dictionary<Transform, int[]>();
            /// The node that first had each mesh, for scripts that name it.
            readonly Dictionary<Mesh, int> meshNode = new Dictionary<Mesh, int>();
            /// A world's node 0: its name and its children.
            string sceneName;
            readonly List<int> tops = new List<int>();
            /// The material of the meshes that are only there for scripts, -1 until there is one.
            int plain = -1;
            /// `asset.extras.civbb_dropped`: what was left out, by kind.
            public string Dropped;
            public readonly SortedDictionary<string, string> extensions = new SortedDictionary<string, string>();
            int editorOnly, primitives, vertices, triangles, shapes, multiFrameShapes, skippedTextures, skippedSubmeshes,
                extraMaterials, missingBones, humanBones, emptyMeshes;

            public void Run(Transform root)
            {
                var order = new List<Transform>();
                Collect(root, order);
                Put(order, root, _ => true);
            }

            /// A world: a node 0 named `name` above the roots, then every object at its place; only the renderers `drawn`
            /// names give their node a mesh.
            public void RunWorld(string name, IEnumerable<Transform> roots, Func<Renderer, bool> drawn)
            {
                var order = new List<Transform>();
                sceneName = name;
                foreach (var r in roots)
                {
                    if (r.CompareTag("EditorOnly"))
                    {
                        editorOnly++;
                        continue;
                    }
                    tops.Add(order.Count + 1);
                    Collect(r, order);
                }
                nodes.Add(SceneNode());
                Put(order, null, drawn);
            }

            string SceneNode()
            {
                var children = tops.Count > 0 ? $",\"children\":[{string.Join(",", tops)}]" : "";
                return $"{{\"name\":{Str(sceneName)}{children}}}";
            }

            /// The node whose mesh is `mesh` in a world: the first whose renderer was written with it, else a new one after
            /// all others, switched off and hidden. -1 for a mesh without triangles, which is counted.
            public int MeshNode(Mesh mesh)
            {
                if (meshNode.TryGetValue(mesh, out int found))
                {
                    return found;
                }
                if (mesh.vertexCount == 0 || Enumerable.Range(0, mesh.subMeshCount).All(s => mesh.GetTopology(s) != MeshTopology.Triangles))
                {
                    emptyMeshes++;
                    return -1;
                }
                int written = Mesh(null, mesh, new Material[mesh.subMeshCount], null);
                nodes.Add($"{{\"name\":{Str(mesh.name)},\"mesh\":{written},\"extras\":{{\"active\":false,\"hidden\":true}}}}");
                tops.Add(nodes.Count - 1);
                nodes[0] = SceneNode();
                return meshNode[mesh] = nodes.Count - 1;
            }

            int Plain()
            {
                if (plain < 0)
                {
                    plain = materials.Count;
                    materials.Add("{\"name\":\"(none)\"}");
                }
                return plain;
            }

            /// The nodes of `order`, after those already there. `root` is the avatar's, null for a world.
            void Put(List<Transform> order, Transform root, Func<Renderer, bool> drawn)
            {
                int first = nodes.Count;
                for (int i = 0; i < order.Count; i++)
                {
                    nodeIndex[order[i]] = first + i;
                }
                foreach (var t in order)
                {
                    int mesh = -1, skin = -1;
                    bool hidden = false;
                    Mesh shown = null;
                    var smr = t.GetComponent<SkinnedMeshRenderer>();
                    var filter = t.GetComponent<MeshFilter>();
                    var renderer = t.GetComponent<MeshRenderer>();
                    if (smr != null && smr.sharedMesh != null && drawn(smr))
                    {
                        shown = smr.sharedMesh;
                        mesh = Mesh(t, shown, smr.sharedMaterials, smr);
                        hidden = !smr.enabled;
                        if (smr.sharedMesh.bindposes.Length > 0 && smr.bones.Length > 0)
                        {
                            skin = Skin(smr, root == null ? 0 : nodeIndex[root]);
                        }
                    }
                    else if (filter != null && renderer != null && filter.sharedMesh != null && drawn(renderer))
                    {
                        shown = filter.sharedMesh;
                        mesh = Mesh(t, shown, renderer.sharedMaterials, null);
                        hidden = !renderer.enabled;
                    }
                    if (shown != null && !meshNode.ContainsKey(shown))
                    {
                        meshNode[shown] = nodes.Count;
                    }
                    nodes.Add(Node(t, t == root, mesh, skin, hidden));
                }
            }

            /// `t` and what is below it, without objects tagged `EditorOnly`: VRChat's build leaves those out.
            void Collect(Transform t, List<Transform> order)
            {
                order.Add(t);
                foreach (Transform c in t)
                {
                    if (c.CompareTag("EditorOnly"))
                    {
                        editorOnly++;
                        continue;
                    }
                    Collect(c, order);
                }
            }

            string Node(Transform t, bool root, int mesh, int skin, bool hidden)
            {
                var sb = new StringBuilder("{\"name\":").Append(Str(t.name));
                // The root's position and rotation are where the prefab stands in its scene; its scale is the avatar's size
                // (ADR 0198).
                if (!root)
                {
                    var p = t.localPosition;
                    var q = t.localRotation.normalized;
                    sb.Append(",\"translation\":").Append(Nums(-p.x, p.y, p.z));
                    sb.Append(",\"rotation\":").Append(Nums(q.x, -q.y, -q.z, q.w));
                }
                var s = t.localScale;
                sb.Append(",\"scale\":").Append(Nums(s.x, s.y, s.z));
                var children = new List<int>();
                foreach (Transform c in t)
                {
                    if (nodeIndex.TryGetValue(c, out int i))
                    {
                        children.Add(i);
                    }
                }
                if (children.Count > 0)
                {
                    sb.Append(",\"children\":[").Append(string.Join(",", children)).Append(']');
                }
                if (mesh >= 0)
                {
                    sb.Append(",\"mesh\":").Append(mesh);
                }
                if (skin >= 0)
                {
                    sb.Append(",\"skin\":").Append(skin);
                }
                var extras = new List<string>();
                if (!t.gameObject.activeSelf)
                {
                    extras.Add("\"active\":false");
                }
                if (hidden)
                {
                    extras.Add("\"hidden\":true");
                }
                if (extras.Count > 0)
                {
                    sb.Append(",\"extras\":{").Append(string.Join(",", extras)).Append('}');
                }
                return sb.Append('}').ToString();
            }

            /// `at` is the renderer's object, null for a mesh that only scripts name: it gets the plain material.
            int Mesh(Transform at, Mesh mesh, Material[] mats, SkinnedMeshRenderer smr)
            {
                int n = mesh.vertexCount;
                vertices += n;
                var attrs = new StringBuilder();
                attrs.Append("\"POSITION\":").Append(Vec3(mesh.vertices, true));
                var normals = mesh.normals;
                if (normals.Length == n)
                {
                    attrs.Append(",\"NORMAL\":").Append(Vec3(normals, false));
                }
                var tangents = mesh.tangents;
                if (tangents.Length == n)
                {
                    var f = new float[n * 4];
                    for (int i = 0; i < n; i++)
                    {
                        var v = tangents[i];
                        f[i * 4] = -v.x;
                        f[i * 4 + 1] = v.y;
                        f[i * 4 + 2] = v.z;
                        f[i * 4 + 3] = v.w < 0 ? 1 : -1;
                    }
                    attrs.Append(",\"TANGENT\":").Append(Accessor(View(Bytes(f), ArrayBuffer), Float, n, "VEC4"));
                }
                var uvs = new[] { mesh.uv, mesh.uv2 };
                for (int set = 0; set < uvs.Length; set++)
                {
                    if (uvs[set].Length != n)
                    {
                        continue;
                    }
                    var f = new float[n * 2];
                    for (int i = 0; i < n; i++)
                    {
                        f[i * 2] = uvs[set][i].x;
                        f[i * 2 + 1] = 1 - uvs[set][i].y;
                    }
                    attrs.Append($",\"TEXCOORD_{set}\":").Append(Accessor(View(Bytes(f), ArrayBuffer), Float, n, "VEC2"));
                }
                var colors = mesh.colors;
                if (colors.Length == n)
                {
                    var f = new float[n * 4];
                    for (int i = 0; i < n; i++)
                    {
                        var c = colors[i].linear;
                        f[i * 4] = c.r;
                        f[i * 4 + 1] = c.g;
                        f[i * 4 + 2] = c.b;
                        f[i * 4 + 3] = colors[i].a;
                    }
                    attrs.Append(",\"COLOR_0\":").Append(Accessor(View(Bytes(f), ArrayBuffer), Float, n, "VEC4"));
                }
                var weights = mesh.boneWeights;
                if (smr != null && weights.Length == n && smr.bones.Length > 0)
                {
                    var j = new ushort[n * 4];
                    var w = new float[n * 4];
                    for (int i = 0; i < n; i++)
                    {
                        var b = weights[i];
                        j[i * 4] = (ushort)b.boneIndex0;
                        j[i * 4 + 1] = (ushort)b.boneIndex1;
                        j[i * 4 + 2] = (ushort)b.boneIndex2;
                        j[i * 4 + 3] = (ushort)b.boneIndex3;
                        w[i * 4] = b.weight0;
                        w[i * 4 + 1] = b.weight1;
                        w[i * 4 + 2] = b.weight2;
                        w[i * 4 + 3] = b.weight3;
                    }
                    var jb = new byte[j.Length * 2];
                    Buffer.BlockCopy(j, 0, jb, 0, jb.Length);
                    attrs.Append(",\"JOINTS_0\":").Append(Accessor(View(jb, ArrayBuffer), UnsignedShort, n, "VEC4"));
                    attrs.Append(",\"WEIGHTS_0\":").Append(Accessor(View(Bytes(w), ArrayBuffer), Float, n, "VEC4"));
                }

                var targets = new List<string>();
                var names = new List<string>();
                var defaults = new List<float>();
                var dv = new Vector3[n];
                var dn = new Vector3[n];
                var dt = new Vector3[n];
                for (int s = 0; s < mesh.blendShapeCount; s++)
                {
                    int frames = mesh.GetBlendShapeFrameCount(s);
                    if (frames > 1)
                    {
                        multiFrameShapes++;
                    }
                    int last = frames - 1;
                    mesh.GetBlendShapeFrameVertices(s, last, dv, dn, dt);
                    targets.Add($"{{\"POSITION\":{Vec3(dv, true)},\"NORMAL\":{Vec3(dn, false)}}}");
                    names.Add(Str(mesh.GetBlendShapeName(s)));
                    float frameWeight = mesh.GetBlendShapeFrameWeight(s, last);
                    defaults.Add(smr != null && frameWeight != 0 ? smr.GetBlendShapeWeight(s) / frameWeight : 0);
                    shapes++;
                }

                var prims = new List<string>();
                extraMaterials += Math.Max(0, mats.Length - mesh.subMeshCount);
                var kept = Enumerable.Repeat(-1, mesh.subMeshCount).ToArray();
                if (at != null)
                {
                    submeshes[at] = kept;
                }
                for (int sub = 0; sub < mesh.subMeshCount; sub++)
                {
                    if (mesh.GetTopology(sub) != MeshTopology.Triangles || sub >= mats.Length)
                    {
                        skippedSubmeshes++;
                        continue;
                    }
                    var idx = mesh.GetIndices(sub);
                    var flipped = new uint[idx.Length];
                    for (int i = 0; i + 2 < idx.Length; i += 3)
                    {
                        flipped[i] = (uint)idx[i];
                        flipped[i + 1] = (uint)idx[i + 2];
                        flipped[i + 2] = (uint)idx[i + 1];
                    }
                    triangles += idx.Length / 3;
                    var ib = new byte[flipped.Length * 4];
                    Buffer.BlockCopy(flipped, 0, ib, 0, ib.Length);
                    int indices = Accessor(View(ib, ElementArrayBuffer), UnsignedInt, flipped.Length, "SCALAR");
                    var p = new StringBuilder($"{{\"attributes\":{{{attrs}}},\"indices\":{indices}");
                    int material = at == null ? Plain() : MaterialFor(mats[sub]);
                    if (material >= 0)
                    {
                        p.Append(",\"material\":").Append(material);
                    }
                    if (targets.Count > 0)
                    {
                        p.Append(",\"targets\":[").Append(string.Join(",", targets)).Append(']');
                    }
                    kept[sub] = prims.Count;
                    prims.Add(p.Append('}').ToString());
                    primitives++;
                }
                var m = new StringBuilder($"{{\"name\":{Str(mesh.name)},\"primitives\":[{string.Join(",", prims)}]");
                if (targets.Count > 0)
                {
                    m.Append(",\"weights\":[").Append(string.Join(",", defaults.Select(Num))).Append(']');
                    m.Append(",\"extras\":{\"targetNames\":[").Append(string.Join(",", names)).Append("]}");
                }
                meshes.Add(m.Append('}').ToString());
                return meshes.Count - 1;
            }

            /// Bones outside what is exported are taken by node `fallback`.
            int Skin(SkinnedMeshRenderer smr, int fallback)
            {
                var bones = smr.bones;
                var binds = smr.sharedMesh.bindposes;
                if (bones.Length != binds.Length)
                {
                    throw new InvalidDataException($"{smr.name}: {bones.Length} bones but {binds.Length} bind poses");
                }
                var joints = new List<int>();
                foreach (var b in bones)
                {
                    if (b != null && nodeIndex.TryGetValue(b, out int i))
                    {
                        joints.Add(i);
                    }
                    else
                    {
                        missingBones++;
                        joints.Add(fallback);
                    }
                }
                var sign = new[] { -1f, 1f, 1f, 1f };
                var f = new float[binds.Length * 16];
                for (int k = 0; k < binds.Length; k++)
                {
                    for (int c = 0; c < 4; c++)
                    {
                        for (int r = 0; r < 4; r++)
                        {
                            f[k * 16 + c * 4 + r] = sign[r] * sign[c] * binds[k][r, c];
                        }
                    }
                }
                int ibm = Accessor(View(Bytes(f), null), Float, binds.Length, "MAT4");
                // The importer winds the triangles by the root bone, as Unity does (ADR 0189).
                var skeleton = smr.rootBone != null && nodeIndex.TryGetValue(smr.rootBone, out int top) ? $",\"skeleton\":{top}" : "";
                skins.Add($"{{\"inverseBindMatrices\":{ibm},\"joints\":[{string.Join(",", joints)}]{skeleton}}}");
                return skins.Count - 1;
            }

            public int MaterialFor(Material mat)
            {
                if (mat == null)
                {
                    return -1;
                }
                if (materialIndex.TryGetValue(mat, out int found))
                {
                    return found;
                }
                var so = new SerializedObject(mat);
                Texture main = null;
                var color = Color.white;
                var envs = so.FindProperty("m_SavedProperties.m_TexEnvs");
                for (int i = 0; envs != null && i < envs.arraySize; i++)
                {
                    var e = envs.GetArrayElementAtIndex(i);
                    if (e.FindPropertyRelative("first").stringValue == "_MainTex")
                    {
                        main = e.FindPropertyRelative("second.m_Texture").objectReferenceValue as Texture;
                    }
                }
                var cols = so.FindProperty("m_SavedProperties.m_Colors");
                for (int i = 0; cols != null && i < cols.arraySize; i++)
                {
                    var e = cols.GetArrayElementAtIndex(i);
                    if (e.FindPropertyRelative("first").stringValue == "_Color")
                    {
                        color = e.FindPropertyRelative("second").colorValue;
                    }
                }
                var lin = color.linear;
                var pbr = new StringBuilder("{\"baseColorFactor\":").Append(Nums(lin.r, lin.g, lin.b, color.a));
                pbr.Append(",\"metallicFactor\":0,\"roughnessFactor\":1");
                int tex = TextureFor(main);
                if (tex >= 0)
                {
                    pbr.Append(",\"baseColorTexture\":{\"index\":").Append(tex).Append('}');
                }
                pbr.Append('}');
                var shader = mat.shader != null ? mat.shader.name : "";
                materials.Add($"{{\"name\":{Str(mat.name)},\"pbrMetallicRoughness\":{pbr},\"extras\":{{\"unityShader\":{Str(shader)}}}," +
                    $"\"extensions\":{{\"X_toon_material\":{SavedProperties(so, shader)}}}}}");
                materialIndex[mat] = materials.Count - 1;
                return materials.Count - 1;
            }

            /// The shader asset's GUID, also for shaders missing from the project (Unity then shows its error shader,
            /// so the GUID comes from the material file's `m_Shader` reference); empty for built-in shaders and
            /// materials inside model files.
            static string ShaderGuid(Material mat)
            {
                if (mat.shader != null && mat.shader.name != "Hidden/InternalErrorShader" &&
                    AssetDatabase.TryGetGUIDAndLocalFileIdentifier(mat.shader, out string guid, out long _) &&
                    guid != "0000000000000000f000000000000000")
                {
                    return guid;
                }
                var path = AssetDatabase.GetAssetPath(mat);
                if (!path.EndsWith(".mat", StringComparison.OrdinalIgnoreCase) || !File.Exists(path))
                {
                    return "";
                }
                var m = System.Text.RegularExpressions.Regex.Match(File.ReadAllText(path),
                    @"m_Shader: \{fileID: -?\d+, guid: ([0-9a-f]{32})");
                return m.Success ? m.Groups[1].Value : "";
            }

            /// `X_toon_material` (ADR 0043): the material as Unity saved it, for the importer's shader family
            /// tables. Shaders missing from the project (most avatar shaders) keep their saved properties.
            /// Colours as stored (sRGB-encoded), tiling as Unity's `[scale x, scale y, offset x, offset y]` with V up,
            /// every referenced PNG or JPEG texture embedded.
            string SavedProperties(SerializedObject so, string shader)
            {
                string Pairs(string array, Func<SerializedProperty, string> value)
                {
                    var p = so.FindProperty("m_SavedProperties." + array);
                    var list = new List<string>();
                    for (int i = 0; p != null && i < p.arraySize; i++)
                    {
                        var e = p.GetArrayElementAtIndex(i);
                        list.Add($"{Str(e.FindPropertyRelative("first").stringValue)}:{value(e.FindPropertyRelative("second"))}");
                    }
                    return "{" + string.Join(",", list) + "}";
                }
                var floats = Pairs("m_Floats", v => Num(v.floatValue));
                var ints = Pairs("m_Ints", v => v.intValue.ToString());
                var colors = Pairs("m_Colors", v => Nums(v.colorValue.r, v.colorValue.g, v.colorValue.b, v.colorValue.a));
                var textures = Pairs("m_TexEnvs", v =>
                {
                    int t = TextureFor(v.FindPropertyRelative("m_Texture").objectReferenceValue as Texture);
                    var s = v.FindPropertyRelative("m_Scale").vector2Value;
                    var o = v.FindPropertyRelative("m_Offset").vector2Value;
                    return $"{{\"index\":{(t >= 0 ? t.ToString() : "null")},\"scale_offset\":{Nums(s.x, s.y, o.x, o.y)}}}";
                });
                // Keywords: Unity 2022+ splits valid and invalid ones; older versions keep one string.
                var keywords = new List<string>();
                foreach (var name in new[] { "m_ValidKeywords", "m_InvalidKeywords" })
                {
                    var p = so.FindProperty(name);
                    for (int i = 0; p != null && i < p.arraySize; i++)
                    {
                        keywords.Add(p.GetArrayElementAtIndex(i).stringValue);
                    }
                }
                var legacy = so.FindProperty("m_ShaderKeywords");
                if (legacy != null && legacy.propertyType == SerializedPropertyType.String)
                {
                    keywords.AddRange(legacy.stringValue.Split(new[] { ' ' }, StringSplitOptions.RemoveEmptyEntries));
                }
                int queue = so.FindProperty("m_CustomRenderQueue")?.intValue ?? -1;
                return $"{{\"shader\":{Str(shader)},\"shader_guid\":{Str(ShaderGuid((Material)so.targetObject))}," +
                    $"\"render_queue\":{queue},\"keywords\":[{string.Join(",", keywords.Distinct().Select(Str))}]," +
                    $"\"floats\":{floats},\"ints\":{ints},\"colors\":{colors},\"textures\":{textures}}}";
            }

            public int TextureFor(Texture tex)
            {
                if (tex == null)
                {
                    return -1;
                }
                var path = AssetDatabase.GetAssetPath(tex);
                if (textureIndex.TryGetValue(path, out int found))
                {
                    return found;
                }
                var ext = Path.GetExtension(path).ToLowerInvariant();
                string mime = ext == ".png" ? "image/png" : ext == ".jpg" || ext == ".jpeg" ? "image/jpeg" : null;
                byte[] bytes = mime != null && File.Exists(path) ? File.ReadAllBytes(path) : null;
                if (bytes == null && tex is Texture2D)
                {
                    // Other formats (PSD, TGA, ...) as Unity imports them, re-encoded as PNG.
                    bytes = AsPng(path);
                    mime = "image/png";
                }
                if (bytes == null)
                {
                    skippedTextures++;
                    textureIndex[path] = -1;
                    return -1;
                }
                int view = View(bytes, null);
                images.Add($"{{\"name\":{Str(Path.GetFileNameWithoutExtension(path))},\"bufferView\":{view},\"mimeType\":\"{mime}\"}}");
                textures.Add($"{{\"source\":{images.Count - 1}}}");
                textureIndex[path] = textures.Count - 1;
                return textures.Count - 1;
            }

            /// A colour texture's imported pixels as PNG: reimported readable and uncompressed, read, then its import
            /// settings restored. Normal maps (Unity may swizzle them) and non-texture importers give null.
            static byte[] AsPng(string path)
            {
                var importer = AssetImporter.GetAtPath(path) as TextureImporter;
                if (importer == null || importer.textureType == TextureImporterType.NormalMap)
                {
                    return null;
                }
                bool readable = importer.isReadable;
                var compression = importer.textureCompression;
                importer.isReadable = true;
                importer.textureCompression = TextureImporterCompression.Uncompressed;
                importer.SaveAndReimport();
                try
                {
                    var src = AssetDatabase.LoadAssetAtPath<Texture2D>(path);
                    var copy = new Texture2D(src.width, src.height, TextureFormat.RGBA32, false, !importer.sRGBTexture);
                    copy.SetPixels32(src.GetPixels32(0));
                    var png = copy.EncodeToPNG();
                    UnityEngine.Object.DestroyImmediate(copy);
                    return png;
                }
                finally
                {
                    importer.isReadable = readable;
                    importer.textureCompression = compression;
                    importer.SaveAndReimport();
                }
            }

            /// Writes `X_avatar`: humanoid map, muscle frames, human scale (ADR 0063), and the descriptor's viewpoint and
            /// face if set.
            public void Humanoid(Transform root)
            {
                var animator = root.GetComponent<Animator>();
                var entries = new List<string>();
                var frames = new List<string>();
                var scale = "";
                if (animator != null && animator.avatar != null && animator.avatar.isHuman)
                {
                    HumanBones(animator.avatar, entries, frames);
                    // Unity's rest centre of mass in avatar space, mirrored (ADR 0063). `GetHumanPose` measures in world
                    // space, so the root goes to the origin meanwhile (prefab roots sit anywhere in their scenes).
                    var pose = new HumanPose();
                    var (at, turn) = (root.position, root.rotation);
                    root.SetPositionAndRotation(Vector3.zero, Quaternion.identity);
                    using (var handler = new HumanPoseHandler(animator.avatar, root))
                    {
                        handler.GetHumanPose(ref pose);
                    }
                    root.SetPositionAndRotation(at, turn);
                    var com = pose.bodyPosition * animator.humanScale;
                    scale = $",\"human_scale\":{Num(animator.humanScale)},\"center_of_mass\":{Nums(-com.x, com.y, com.z)}";
                }
                humanBones = entries.Count;
                if (entries.Count == 0 && Viewpoint == null && Face == null)
                {
                    return;
                }
                var viewpoint = Viewpoint != null ? $",\"viewpoint\":{Vec(Viewpoint.Value)}" : "";
                var face = Face != null ? $",\"face\":{Face}" : "";
                extensions["X_avatar"] = $"{{\"humanoid\":{{{string.Join(",", entries)}}}," +
                    $"\"muscle_frames\":[{string.Join(",", frames)}]{scale}{viewpoint}{face}}}";
            }

            void HumanBones(Avatar avatar, List<string> entries, List<string> frames)
            {
                var names = new Dictionary<string, string>();
                for (int i = 0; i < HumanTrait.BoneName.Length; i++)
                {
                    var bone = ((HumanBodyBones)i).ToString();
                    if (HumanTrait.BoneName[i].Replace(" ", "") != bone)
                    {
                        throw new InvalidOperationException($"HumanTrait {HumanTrait.BoneName[i]} is not {bone}");
                    }
                    names[HumanTrait.BoneName[i]] = bone;
                }
                var byName = new Dictionary<string, Transform>();
                foreach (var t in nodeIndex.Keys)
                {
                    if (!byName.ContainsKey(t.name))
                    {
                        byName[t.name] = t;
                    }
                }
                var desc = avatar.humanDescription;
                foreach (var h in desc.human)
                {
                    if (names.TryGetValue(h.humanName, out var bone) && byName.TryGetValue(h.boneName, out var t))
                    {
                        entries.Add($"{Str(bone)}:{nodeIndex[t]}");
                        frames.Add(MuscleFrame(avatar, desc, (HumanBodyBones)Enum.Parse(typeof(HumanBodyBones), bone), h.limit));
                    }
                }
            }

            const System.Reflection.BindingFlags Internal =
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic;

            /// A bone's muscle frame (ADR 0014) from the Avatar's internal accessors, as unity-truth records them,
            /// in glTF space: rotations mirrored, Y and Z limit signs negated (ADR 0042).
            static string MuscleFrame(Avatar avatar, HumanDescription desc, HumanBodyBones bone, HumanLimit limit)
            {
                var args = new object[] { (int)bone };
                var pre = (Quaternion)typeof(Avatar).GetMethod("GetPreRotation", Internal).Invoke(avatar, args);
                var post = (Quaternion)typeof(Avatar).GetMethod("GetPostRotation", Internal).Invoke(avatar, args);
                var sign = (Vector3)typeof(Avatar).GetMethod("GetLimitSign", Internal).Invoke(avatar, args);
                var min = new float[3];
                var max = new float[3];
                for (int d = 0; d < 3; d++)
                {
                    int muscle = HumanTrait.MuscleFromBone((int)bone, d);
                    if (muscle < 0)
                    {
                        continue;
                    }
                    min[d] = limit.useDefaultValues ? HumanTrait.GetMuscleDefaultMin(muscle) : limit.min[d];
                    max[d] = limit.useDefaultValues ? HumanTrait.GetMuscleDefaultMax(muscle) : limit.max[d];
                }
                float twist = bone switch
                {
                    HumanBodyBones.LeftUpperArm or HumanBodyBones.RightUpperArm => desc.upperArmTwist,
                    HumanBodyBones.LeftLowerArm or HumanBodyBones.RightLowerArm => desc.lowerArmTwist,
                    HumanBodyBones.LeftUpperLeg or HumanBodyBones.RightUpperLeg => desc.upperLegTwist,
                    HumanBodyBones.LeftLowerLeg or HumanBodyBones.RightLowerLeg => desc.lowerLegTwist,
                    _ => 1,
                };
                return $"{{\"bone\":{Str(bone.ToString())},\"pre\":{Quat(pre)},\"post\":{Quat(post)}," +
                    $"\"sign\":{Nums(sign.x, -sign.y, -sign.z)},\"min\":{Nums(min)},\"max\":{Nums(max)},\"twist\":{Num(twist)}}}";
            }

            /// Avatar-space eye position from the VRChat descriptor, or null for the importer's default.
            public Vector3? Viewpoint;

            /// `X_avatar.face` JSON from the VRChat descriptor, or null.
            public string Face;

            /// The glTF node of a transform in the prefab, or -1.
            public int NodeIndex(Transform t) => t != null && nodeIndex.TryGetValue(t, out int i) ? i : -1;

            /// The glTF primitive of a renderer's submesh, -1 for one left out.
            public int Submesh(Transform t, int sub) =>
                t != null && submeshes.TryGetValue(t, out var kept) && sub < kept.Length ? kept[sub] : sub;

            /// Counts what of meshes and materials did not go in.
            public void Lost(Action<string, int> skip)
            {
                skip("blendshape frames before the last", multiFrameShapes);
                skip("submesh without triangles or a material", skippedSubmeshes);
                skip("material beyond the mesh's submeshes", extraMaterials);
                skip("texture", skippedTextures);
                skip("mesh without triangles that a script names", emptyMeshes);
            }

            string Vec3(Vector3[] a, bool bounds)
            {
                var f = new float[a.Length * 3];
                var min = new[] { float.MaxValue, float.MaxValue, float.MaxValue };
                var max = new[] { float.MinValue, float.MinValue, float.MinValue };
                for (int i = 0; i < a.Length; i++)
                {
                    f[i * 3] = -a[i].x;
                    f[i * 3 + 1] = a[i].y;
                    f[i * 3 + 2] = a[i].z;
                    for (int k = 0; k < 3; k++)
                    {
                        min[k] = Math.Min(min[k], f[i * 3 + k]);
                        max[k] = Math.Max(max[k], f[i * 3 + k]);
                    }
                }
                var extra = bounds && a.Length > 0 ? $",\"min\":{Nums(min)},\"max\":{Nums(max)}" : "";
                return Accessor(View(Bytes(f), ArrayBuffer), Float, a.Length, "VEC3", extra).ToString();
            }

            public int View(byte[] data, int? target)
            {
                while (bin.Length % 4 != 0)
                {
                    bin.WriteByte(0);
                }
                long offset = bin.Length;
                bin.Write(data, 0, data.Length);
                var t = target.HasValue ? $",\"target\":{target.Value}" : "";
                views.Add($"{{\"buffer\":0,\"byteOffset\":{offset},\"byteLength\":{data.Length}{t}}}");
                return views.Count - 1;
            }

            int Accessor(int view, int componentType, int count, string type, string extra = "")
            {
                accessors.Add($"{{\"bufferView\":{view},\"componentType\":{componentType},\"count\":{count},\"type\":\"{type}\"{extra}}}");
                return accessors.Count - 1;
            }

            public byte[] Finish()
            {
                while (bin.Length % 4 != 0)
                {
                    bin.WriteByte(0);
                }
                var json = new StringBuilder("{\"asset\":{\"version\":\"2.0\",\"generator\":\"civbb-unity-exporter\"" +
                    (Dropped == null ? "" : $",\"extras\":{{\"civbb_dropped\":{Dropped}}}") + "}");
                var used = extensions.Keys.Concat(materials.Count > (plain < 0 ? 0 : 1) ? new[] { "X_toon_material" } : new string[0]).ToList();
                if (used.Count > 0)
                {
                    json.Append(",\"extensionsUsed\":[").Append(string.Join(",", used.Select(Str))).Append(']');
                }
                json.Append(",\"scene\":0,\"scenes\":[{\"nodes\":[0]}]");
                Array(json, "nodes", nodes);
                Array(json, "meshes", meshes);
                Array(json, "skins", skins);
                Array(json, "materials", materials);
                Array(json, "textures", textures);
                Array(json, "images", images);
                Array(json, "accessors", accessors);
                Array(json, "bufferViews", views);
                if (bin.Length > 0)
                {
                    json.Append(",\"buffers\":[{\"byteLength\":").Append(bin.Length).Append("}]");
                }
                if (extensions.Count > 0)
                {
                    json.Append(",\"extensions\":{")
                        .Append(string.Join(",", extensions.Select(e => $"{Str(e.Key)}:{e.Value}"))).Append('}');
                }
                json.Append('}');
                var jsonBytes = Encoding.UTF8.GetBytes(json.ToString());
                int jsonLen = (jsonBytes.Length + 3) / 4 * 4;
                int binLen = (int)bin.Length;
                using var outStream = new MemoryStream();
                using var w = new BinaryWriter(outStream);
                w.Write(0x46546C67u);
                w.Write(2u);
                w.Write((uint)(12 + 8 + jsonLen + (binLen > 0 ? 8 + binLen : 0)));
                w.Write((uint)jsonLen);
                w.Write(0x4E4F534Au);
                w.Write(jsonBytes);
                for (int i = jsonBytes.Length; i < jsonLen; i++)
                {
                    w.Write((byte)' ');
                }
                if (binLen > 0)
                {
                    w.Write((uint)binLen);
                    w.Write(0x004E4942u);
                    w.Write(bin.GetBuffer(), 0, binLen);
                }
                w.Flush();
                return outStream.ToArray();
            }

            public string Report()
            {
                return $"{nodes.Count} nodes ({editorOnly} EditorOnly left out), {meshes.Count} meshes, {primitives} primitives, {vertices} vertices, " +
                    $"{triangles} triangles, {shapes} shapes ({multiFrameShapes} multi-frame), {skins.Count} skins " +
                    $"({missingBones} missing bones), {materials.Count} materials ({extraMaterials} extra), " +
                    $"{images.Count} images ({skippedTextures} textures skipped), {skippedSubmeshes} submeshes skipped, " +
                    $"humanoid {humanBones} bones";
            }

            static void Array(StringBuilder json, string key, List<string> items)
            {
                if (items.Count > 0)
                {
                    json.Append(",\"").Append(key).Append("\":[").Append(string.Join(",", items)).Append(']');
                }
            }

            static byte[] Bytes(float[] f)
            {
                var b = new byte[f.Length * 4];
                Buffer.BlockCopy(f, 0, b, 0, b.Length);
                return b;
            }
        }
    }
}
