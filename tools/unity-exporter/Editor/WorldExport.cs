// A scene as a world (ADR 0288): the GLB of its objects, written from the scene itself, and the settings file beside it
// that `civbb build --world` reads. Nothing in the scene is changed.
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using UnityEditor;
using UnityEngine;
using UnityEngine.SceneManagement;
using static Civbb.Exporter.Json;

namespace Civbb.Exporter
{
    public static class WorldExport
    {
        const string Station = "VRC.SDK3.Components.VRCStation", Descriptor = "VRC.SDK3.Components.VRCSceneDescriptor";

        /// Component types that are not counted as left out. Colliders are counted by what they do instead.
        static readonly HashSet<string> Known = new HashSet<string> { "Transform", "MeshFilter", "MeshRenderer",
            "SkinnedMeshRenderer", "LODGroup", "AudioSource", "VRCStation", "VRCSceneDescriptor", "PipelineManager", nameof(WorldRules) };

        /// The name under which the settings file expects the module of the scripts.
        public const string ModuleFile = "scripts.wasm";

        /// The GLB and the settings of the scene, which is the active one, the module of its scripts (null if there is
        /// none), a one-line summary of what went in and what was left out, by kind. `compiler` is `script-compiler.dll`,
        /// without which scripts are left out (ADR 0292).
        public static (byte[] glb, string toml, byte[] module, string report, List<(string what, int count)> dropped) Write(
            Scene scene, string compiler = null) => Write(scene, compiler, "script (no compiler beside the civbb program)");

        /// As above; `unscripted` is what the scripts are counted as without a compiler.
        static (byte[] glb, string toml, byte[] module, string report, List<(string what, int count)> dropped) Write(
            Scene scene, string compiler, string unscripted)
        {
            var name = string.IsNullOrEmpty(scene.path) ? "World" : scene.name;
            var roots = scene.GetRootGameObjects().Select(o => o.transform).ToList();
            var dropped = new Dictionary<string, int>();
            void Skip(string what, int count = 1)
            {
                if (count > 0)
                {
                    dropped[what] = dropped.TryGetValue(what, out int n) ? n + count : count;
                }
            }

            var lower = LowerLods(roots);
            var w = new Glb.Writer();
            w.RunWorld(name, roots, r => !lower.Contains(r));
            var audio = new AudioExport(roots, w.NodeIndex, bytes => w.View(bytes, null), what => Skip(what));
            var exported = roots.SelectMany(r => r.GetComponentsInChildren<Transform>(true)).Where(t => w.NodeIndex(t) >= 0);
            var stations = new List<(int seat, int exit, bool seated)>();
            WorldRules rules = null;
            int? spawn = null;
            int pickups = 0;
            foreach (var t in exported)
            {
                // UdonSharp has beside each script an `UdonBehaviour` that only runs it
                int runners = t.GetComponents<Component>().Count(ScriptExport.IsScript);
                foreach (var c in t.GetComponents<Component>())
                {
                    if (c == null)
                    {
                        Skip("missing script");
                        continue;
                    }
                    var type = c.GetType();
                    var full = VrcExport.TypeName(type);
                    if (full == Station)
                    {
                        if (((Behaviour)c).isActiveAndEnabled)
                        {
                            stations.Add(Seat(c, w.NodeIndex));
                        }
                        else
                        {
                            Skip("VRCStation (off or inactive)");
                        }
                    }
                    else if (c is WorldRules r)
                    {
                        rules = rules != null ? rules : r;
                    }
                    else if (full == Descriptor)
                    {
                        var spawns = Spawns(c, w.NodeIndex);
                        Skip("further spawn point", spawns.Count - (spawn == null ? 1 : 0));
                        spawn = spawn ?? spawns[0];
                    }
                    else if (ScriptExport.IsScript(c) || type.Name == "UdonBehaviour" && runners-- > 0)
                    {
                    }
                    else if (ScriptScene.IsPickup(type))
                    {
                        pickups++;
                    }
                    else if (!(c is Collider) && !Known.Contains(type.Name))
                    {
                        Skip(type.Name);
                    }
                }
                Collision(t, lower, Skip);
                var renderer = t.GetComponent<Renderer>();
                if (renderer != null && lower.Contains(renderer))
                {
                    Skip("mesh of a lower LOD level");
                }
            }
            var named = new ScriptScene(w, audio, Skip);
            var scripts = ScriptExport.Collect(exported, w.NodeIndex, Skip, named.Asset);
            byte[] module = null;
            if (scripts.Count > 0)
            {
                var why = unscripted;
                if (compiler != null)
                {
                    module = scripts.Compile(compiler, out why);
                    // what only the scripts name is in the GLB by now: write it again without them
                    if (module == null && named.Count > 0)
                    {
                        return Write(scene, null, why);
                    }
                }
                if (module != null)
                {
                    w.extensions["X_scripts"] = named.Extension(exported, lower);
                }
                else
                {
                    Skip(why, scripts.Count);
                }
            }
            // without scripts nothing can be held
            if (module == null)
            {
                Skip("VRCPickup", pickups);
            }
            // scripts can name clips that no source plays
            var sounds = audio.Extension();
            if (sounds != null)
            {
                w.extensions["X_audio"] = sounds;
            }
            Skip("lightmap", LightmapSettings.lightmaps.Length);
            Skip("skybox", RenderSettings.skybox != null ? 1 : 0);
            w.Lost(Skip);
            if (dropped.Count > 0)
            {
                w.Dropped = $"{{{string.Join(",", dropped.Select(d => $"{Str(d.Key)}:{d.Value}"))}}}";
            }
            var report = $"{w.Report()}; {audio.Report()}; {stations.Count} stations" +
                (module != null ? $"; {scripts.Count} scripts, {named.Count} assets for scripts" : "") +
                (dropped.Count > 0 ? $"; skipped {string.Join(", ", dropped.Select(d => $"{d.Key} {d.Value}"))}" : "");
            return (w.Finish(), Settings(name, spawn, rules, stations, module != null), module, report, dropped.Select(d => (d.Key, d.Value)).ToList());
        }

        /// The renderers that show only farther away: of each `LODGroup` those of a later level that level 0 lacks.
        static HashSet<Renderer> LowerLods(List<Transform> roots)
        {
            var later = new HashSet<Renderer>();
            var first = new HashSet<Renderer>();
            foreach (var group in roots.SelectMany(r => r.GetComponentsInChildren<LODGroup>(true)).Where(g => g.enabled))
            {
                var lods = group.GetLODs();
                for (int i = 0; i < lods.Length; i++)
                {
                    (i == 0 ? first : later).UnionWith(lods[i].renderers.Where(r => r != null));
                }
            }
            later.ExceptWith(first);
            return later;
        }

        /// Our collision is what is drawn: counts where that differs from the scene's colliders. Skinned meshes don't block.
        static void Collision(Transform t, HashSet<Renderer> lower, Action<string, int> skip)
        {
            var filter = t.GetComponent<MeshFilter>();
            var renderer = t.GetComponent<MeshRenderer>();
            var skinned = t.GetComponent<SkinnedMeshRenderer>();
            bool blocks = filter != null && filter.sharedMesh != null && renderer != null && !lower.Contains(renderer)
                || skinned != null && skinned.sharedMesh != null && !lower.Contains(skinned)
                && (skinned.sharedMesh.bindposes.Length == 0 || skinned.bones.Length == 0);
            bool collides = t.GetComponents<Collider>().Any(c => c.enabled && !c.isTrigger);
            if (collides && !blocks)
            {
                skip("collider without a mesh (does not block)", 1);
            }
            else if (blocks && !collides)
            {
                skip("mesh without a collider (blocks all the same)", 1);
            }
        }

        /// A station's seat and exit: the objects it names, else its own.
        static (int seat, int exit, bool seated) Seat(Component station, Func<Transform, int> node)
        {
            var so = new SerializedObject(station);
            int At(string field)
            {
                int i = node(P(so, field).objectReferenceValue as Transform);
                return i >= 0 ? i : node(station.transform);
            }
            return (At("stationEnterPlayerLocation"), At("stationExitPlayerLocation"), P(so, "seated").boolValue);
        }

        /// The nodes of the spawn points that are exported, else the descriptor's own.
        static List<int> Spawns(Component descriptor, Func<Transform, int> node)
        {
            var spawns = P(new SerializedObject(descriptor), "spawns");
            var nodes = Enumerable.Range(0, spawns.arraySize)
                .Select(i => node(spawns.GetArrayElementAtIndex(i).objectReferenceValue as Transform)).Where(i => i >= 0).ToList();
            return nodes.Count > 0 ? nodes : new List<int> { node(descriptor.transform) };
        }

        /// A serialized property that must exist; a missing one means an SDK version this exporter does not know.
        static SerializedProperty P(SerializedObject so, string path) =>
            so.FindProperty(path) ?? throw new MissingFieldException(so.targetObject.GetType().Name, path);

        /// The settings file the compiler reads (`crates/pipeline/src/world.rs`).
        static string Settings(string name, int? spawn, WorldRules rules, List<(int seat, int exit, bool seated)> stations,
            bool scripted)
        {
            // A JSON string is a TOML string but for U+007F.
            var toml = new StringBuilder($"name = {Str(name).Replace("\u007f", "\\u007f")}\n");
            if (spawn != null)
            {
                toml.Append($"spawn = {spawn}\n");
            }
            // keys of the top level come before the first table
            if (scripted)
            {
                toml.Append($"scripts = \"{ModuleFile}\"\n");
            }
            if (rules != null && (rules.flight || rules.limitEyeHeight))
            {
                toml.Append($"\n[rules]\nflight = {Bool(rules.flight)}\n");
                if (rules.limitEyeHeight)
                {
                    toml.Append($"eye_height = {Nums(rules.minEyeHeight, rules.maxEyeHeight)}\n");
                }
            }
            foreach (var (seat, exit, seated) in stations)
            {
                toml.Append($"\n[[stations]]\nseat = {seat}\nexit = {exit}\nseated = {Bool(seated)}\n");
            }
            return toml.ToString();
        }
    }
}
