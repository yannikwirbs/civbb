//! Plays the animator golden cases (`crates/anim/tests/golden/*.json`, #54) in Unity: builds each case's controller
//! with the AnimatorController API, steps it frame by frame as `golden.rs` does (parameters set, then one update of
//! `dt`) and records every expected value and current state, so the cases' expectations come from Unity. Material
//! keys (`<node>:<material>:<property>`) read what the material's shader receives, in curve units: the renderer's
//! property block (which the animator writes) when it has the property, else the material's own value. `@<parameter>` is
//! a parameter as a clip animates it, read from the controller of group 0 (`@<parameter>@<group>`: of another), and
//! `~<muscle>` a humanoid muscle of the test skeleton of `Muscles.cs`, `~RootT.x|y|z` and `~RootQ.x|y|z|w` the body pose. In a mask,
//! `~<part>` is a part of the human body; a mask that names none passes them all. `<node>.qx|qy|qz|qw` is a node's
//! rotation, `<node>.sx|sy|sz` its scale, `<node>.enabled` whether its renderer is on, and `groups` optionally lists each controller's
//! input of the layer mixer (`additive`, `weight`). `<node>.slot` is the material its renderer's first slot shows, counted in
//! the node's own list, and a clip's `reference` the time of its additive reference pose.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using UnityEditor;
using UnityEditor.Animations;
using UnityEngine;
using UnityEngine.Animations;
using UnityEngine.Playables;
using UnityEngine.Rendering;

public static class Goldens
{
    /// Entry point: `-executeMethod Goldens.Record -civbbCases <abs dir> -civbbOut <abs path>/goldens.json`.
    public static void Record()
    {
        try
        {
            var args = Environment.GetCommandLineArgs();
            string Arg(string n) => args[Array.IndexOf(args, n) + 1];
            var s = new StringBuilder("{\n  \"unity\": \"" + Application.unityVersion + "\",\n  \"cases\": {");
            bool first = true;
            foreach (var path in Directory.GetFiles(Arg("-civbbCases"), "*.json").OrderBy(p => p, StringComparer.Ordinal))
            {
                var c = (Dictionary<string, object>)Json.Parse(File.ReadAllText(path));
                s.Append(first ? "\n    " : ",\n    ").Append(Str(Path.GetFileNameWithoutExtension(path))).Append(": ").Append(Play(c));
                first = false;
            }
            File.WriteAllText(Arg("-civbbOut"), s.Append("\n  }\n}\n").ToString());
            Debug.Log("CIVBB goldens recorded");
        }
        catch (Exception e)
        {
            Debug.LogError($"CIVBB failed: {e}");
        }
        finally
        {
            EditorApplication.Exit(0);
        }
    }

    static List<object> L(object o) => o as List<object> ?? new List<object>();
    static Dictionary<string, object> D(object o) => o as Dictionary<string, object> ?? new Dictionary<string, object>();
    static float N(object o) => Convert.ToSingle(o, CultureInfo.InvariantCulture);
    static object Get(Dictionary<string, object> d, string k) => d.TryGetValue(k, out var v) ? v : null;

    /// The case's frames as Unity plays them: per frame, every expected key's value.
    static string Play(Dictionary<string, object> c)
    {
        var root = new GameObject("Root");
        var nodes = new Dictionary<string, GameObject>();
        var palettes = new Dictionary<string, Material[]>();
        foreach (Dictionary<string, object> n in L(c["nodes"]))
        {
            var go = new GameObject((string)n["name"]);
            go.transform.SetParent(root.transform, false);
            go.SetActive(!(Get(n, "active") is bool b) || b);
            var at = L(Get(n, "position")).Select(N).ToArray();
            if (at.Length == 3) go.transform.localPosition = new Vector3(at[0], at[1], at[2]);
            nodes[go.name] = go;
            var specs = L(Get(n, "materials"));
            if (specs.Count > 0)
            {
                // One small triangle per material.
                var mesh = new Mesh { vertices = new Vector3[3 * specs.Count], subMeshCount = specs.Count };
                for (int i = 0; i < specs.Count; i++)
                    mesh.SetTriangles(new[] { 3 * i, 3 * i + 1, 3 * i + 2 }, i);
                go.AddComponent<MeshFilter>().sharedMesh = mesh;
                go.AddComponent<MeshRenderer>().sharedMaterials = palettes[go.name] = specs.Select(o => MaterialOf(D(o))).ToArray();
            }
        }
        Avatar avatar = null;
        if (c["clips"] is Dictionary<string, object> all && all.Values.Any(k => L(D(k)["curves"]).Any(x => ((string)L(x)[0])[0] == '~')))
            avatar = Muscles.BuildAvatar(root, false, new[] { 0.5f, 0.5f, 0.5f, 0.5f }, out _, out _);
        // One controller per layer group, all with every parameter, stacked by a layer mixer as playable layers are.
        int groups = 1 + L(c["layers"]).Max(l => Get(D(l), "group") is object g ? (int)N(g) : 0);
        var ctrls = Enumerable.Range(0, groups).Select(_ => new AnimatorController()).ToArray();
        var kinds = new Dictionary<string, string>();
        foreach (Dictionary<string, object> p in L(c["params"]))
        {
            var name = (string)p["name"];
            var kind = (string)p["kind"];
            kinds[name] = kind;
            var type = kind == "bool" ? AnimatorControllerParameterType.Bool : kind == "int" ? AnimatorControllerParameterType.Int
                : kind == "trigger" ? AnimatorControllerParameterType.Trigger : AnimatorControllerParameterType.Float;
            float def = Get(p, "default") == null ? 0f : N(p["default"]);
            foreach (var ctrl in ctrls)
                ctrl.AddParameter(new AnimatorControllerParameter
                {
                    name = name, type = type, defaultBool = def != 0f, defaultFloat = def, defaultInt = (int)def,
                });
        }
        var clips = new Dictionary<string, AnimationClip>();
        foreach (var kv in D(c["clips"]))
        {
            var spec = D(kv.Value);
            var clip = new AnimationClip { name = kv.Key };
            float length = N(spec["length"]);
            foreach (List<object> curve in L(spec["curves"]))
            {
                var target = (string)curve[0];
                int colon = target.IndexOf(':');
                int dot = colon >= 0 ? colon : target.LastIndexOf('.');
                var (path, prop) = (target.Substring(0, Math.Max(dot, 0)), target.Substring(dot + 1));
                var keys = L(curve[1]).Select(k => (N(L(k)[0]), N(L(k)[1]))).ToList();
                // Linear tangents, as golden.rs builds them; a flat key at the clip's length gives Unity its length.
                if (keys[keys.Count - 1].Item1 < length)
                    keys.Add((length, keys[keys.Count - 1].Item2));
                var frames = new Keyframe[keys.Count];
                for (int i = 0; i < keys.Count; i++)
                {
                    float slope(int a, int b) => (keys[b].Item2 - keys[a].Item2) / (keys[b].Item1 - keys[a].Item1);
                    frames[i] = new Keyframe(keys[i].Item1, keys[i].Item2, i > 0 ? slope(i - 1, i) : 0f, i + 1 < keys.Count ? slope(i, i + 1) : 0f);
                }
                if (target[0] == '@' || target[0] == '~')
                    clip.SetCurve("", typeof(Animator), target.Substring(1), new AnimationCurve(frames));
                else if (colon >= 0)
                    clip.SetCurve(path, typeof(MeshRenderer), "material." + prop, new AnimationCurve(frames));
                else if (prop == "enabled")
                    clip.SetCurve(path, typeof(MeshRenderer), "m_Enabled", new AnimationCurve(frames));
                else if (prop == "slot")
                    AnimationUtility.SetObjectReferenceCurve(clip, EditorCurveBinding.PPtrCurve(path, typeof(MeshRenderer), "m_Materials.Array.data[0]"),
                        keys.Select(k => new ObjectReferenceKeyframe { time = k.Item1, value = palettes[path][(int)k.Item2] }).ToArray());
                else if (prop == "active")
                    clip.SetCurve(path, typeof(GameObject), "m_IsActive", new AnimationCurve(frames));
                else if (prop[0] == 'q')
                    clip.SetCurve(path, typeof(Transform), "m_LocalRotation." + prop[1], new AnimationCurve(frames));
                else if (prop[0] == 's')
                    clip.SetCurve(path, typeof(Transform), "m_LocalScale." + prop[1], new AnimationCurve(frames));
                else
                    clip.SetCurve(path, typeof(Transform), "m_LocalPosition." + prop, new AnimationCurve(frames));
            }
            var settings = AnimationUtility.GetAnimationClipSettings(clip);
            settings.loopTime = Get(spec, "looping") is bool loop && loop;
            // The body pose as keyed, not taken out as root motion.
            settings.loopBlendOrientation = settings.loopBlendPositionY = settings.loopBlendPositionXZ = true;
            settings.keepOriginalOrientation = settings.keepOriginalPositionY = settings.keepOriginalPositionXZ = true;
            settings.hasAdditiveReferencePose = Get(spec, "reference") != null;
            if (settings.hasAdditiveReferencePose) (settings.additiveReferencePoseClip, settings.additiveReferencePoseTime) = (clip, N(spec["reference"]));
            AnimationUtility.SetAnimationClipSettings(clip, settings);
            clips[kv.Key] = clip;
        }
        Motion MotionOf(object m)
        {
            var d = D(m);
            if (d.ContainsKey("clip"))
                return clips[(string)d["clip"]];
            var tree = new BlendTree { useAutomaticThresholds = false };
            if (d.ContainsKey("tree"))
            {
                // The general form: every child with its own fields, nested motions included.
                var spec = D(d["tree"]);
                var by = L(Get(spec, "params")).Cast<string>().ToList();
                tree.blendType = (BlendTreeType)Enum.Parse(typeof(BlendTreeType), (string)spec["kind"]);
                if (by.Count > 0) tree.blendParameter = by[0];
                if (by.Count > 1) tree.blendParameterY = by[1];
                tree.children = L(spec["children"]).Select(D).Select(ch => new ChildMotion
                {
                    motion = MotionOf(ch["motion"]),
                    threshold = Get(ch, "threshold") == null ? 0f : N(ch["threshold"]),
                    position = Get(ch, "position") == null ? Vector2.zero : new Vector2(N(L(ch["position"])[0]), N(L(ch["position"])[1])),
                    directBlendParameter = Get(ch, "param") as string ?? "",
                    timeScale = Get(ch, "time_scale") == null ? 1f : N(ch["time_scale"]),
                    cycleOffset = Get(ch, "cycle_offset") == null ? 0f : N(ch["cycle_offset"]),
                }).ToArray();
                return tree;
            }
            if (d.ContainsKey("simple1d"))
            {
                var spec = L(d["simple1d"]);
                tree.blendType = BlendTreeType.Simple1D;
                tree.blendParameter = (string)spec[0];
                tree.children = L(spec[1]).Select(ch => new ChildMotion { threshold = N(L(ch)[0]), motion = clips[(string)L(ch)[1]], timeScale = 1f }).ToArray();
            }
            else
            {
                tree.blendType = BlendTreeType.Direct;
                tree.children = L(d["direct"]).Select(ch => new ChildMotion { directBlendParameter = (string)L(ch)[0], motion = clips[(string)L(ch)[1]], timeScale = 1f }).ToArray();
            }
            return tree;
        }
        var layerNames = new List<string>();
        var layerAt = new List<(int, int)>();
        var stateNames = new List<List<string>>();
        foreach (Dictionary<string, object> l in L(c["layers"]))
        {
            var sm = new AnimatorStateMachine { name = (string)l["name"] };
            var states = new Dictionary<string, AnimatorState>();
            var names = new List<string>();
            foreach (Dictionary<string, object> st in L(l["states"]))
            {
                var state = sm.AddState((string)st["name"]);
                state.writeDefaultValues = (bool)st["wd"];
                state.motion = Get(st, "motion") == null ? null : MotionOf(st["motion"]);
                state.speed = Get(st, "speed") == null ? 1f : N(st["speed"]);
                state.cycleOffset = Get(st, "cycle_offset") == null ? 0f : N(st["cycle_offset"]);
                state.cycleOffsetParameterActive = Get(st, "cycle_offset_param") != null;
                if (state.cycleOffsetParameterActive) state.cycleOffsetParameter = (string)st["cycle_offset_param"];
                state.speedParameterActive = Get(st, "speed_param") != null;
                if (state.speedParameterActive) state.speedParameter = (string)st["speed_param"];
                state.timeParameterActive = Get(st, "time_param") != null;
                if (state.timeParameterActive) state.timeParameter = (string)st["time_param"];
                states[state.name] = state;
                names.Add(state.name);
            }
            if (names.Count > 0) sm.defaultState = states[names[0]];
            foreach (Dictionary<string, object> st in L(l["states"]))
            {
                foreach (Dictionary<string, object> t in L(Get(st, "transitions")))
                {
                    var tr = states[(string)st["name"]].AddTransition(states[(string)t["to"]]);
                    foreach (var p in L(Get(t, "if")))
                        tr.AddCondition(kinds[(string)p] == "float" ? AnimatorConditionMode.Greater : AnimatorConditionMode.If, 0f, (string)p);
                    foreach (var p in L(Get(t, "if_not")))
                        tr.AddCondition(kinds[(string)p] == "float" ? AnimatorConditionMode.Less : AnimatorConditionMode.IfNot, kinds[(string)p] == "float" ? 0.5f : 0f, (string)p);
                    tr.hasExitTime = Get(t, "exit_time") != null;
                    tr.exitTime = tr.hasExitTime ? N(t["exit_time"]) : 0f;
                    tr.hasFixedDuration = !(Get(t, "fixed") is bool fixedDuration) || fixedDuration;
                    tr.duration = Get(t, "duration") == null ? 0f : N(t["duration"]);
                    tr.offset = Get(t, "offset") == null ? 0f : N(t["offset"]);
                    tr.interruptionSource = Get(t, "interruption") == null ? TransitionInterruptionSource.None
                        : (TransitionInterruptionSource)Enum.Parse(typeof(TransitionInterruptionSource), ((string)t["interruption"]).Replace("_", ""), true);
                    tr.orderedInterruption = !(Get(t, "ordered") is bool o) || o;
                    tr.canTransitionToSelf = false;
                }
            }
            AvatarMask mask = null;
            if (Get(l, "mask") != null)
            {
                // Only the listed transform paths are written; nodes are the root's children, so a path is a name.
                var parts = L(l["mask"]).Cast<string>().Where(p => p[0] == '~').Select(p => p.Substring(1)).ToList();
                var paths = L(l["mask"]).Cast<string>().Where(p => p[0] != '~').ToList();
                mask = new AvatarMask { transformCount = paths.Count };
                for (int i = 0; i < paths.Count; i++)
                {
                    mask.SetTransformPath(i, paths[i]);
                    mask.SetTransformActive(i, true);
                }
                for (var part = AvatarMaskBodyPart.Root; parts.Count > 0 && part < AvatarMaskBodyPart.LastBodyPart; part++)
                    mask.SetHumanoidBodyPartActive(part, parts.Contains(part.ToString()));
            }
            int group = Get(l, "group") is object gi ? (int)N(gi) : 0;
            layerAt.Add((group, ctrls[group].layers.Length));
            ctrls[group].AddLayer(new AnimatorControllerLayer
            {
                avatarMask = mask,
                name = (string)l["name"],
                defaultWeight = Get(l, "weight") == null ? 1f : N(l["weight"]),
                blendingMode = Get(l, "additive") is bool add && add ? AnimatorLayerBlendingMode.Additive : AnimatorLayerBlendingMode.Override,
                stateMachine = sm,
            });
            layerNames.Add((string)l["name"]);
            stateNames.Add(names);
        }
        var animator = root.AddComponent<Animator>();
        animator.cullingMode = AnimatorCullingMode.AlwaysAnimate;
        animator.avatar = avatar;
        var graph = PlayableGraph.Create();
        var playables = ctrls.Select(ctrl => AnimatorControllerPlayable.Create(graph, ctrl)).ToArray();
        var output = AnimationPlayableOutput.Create(graph, "o", animator);
        var mixer = AnimationLayerMixerPlayable.Create(graph, groups);
        for (int i = 0; i < groups; i++)
        {
            var spec = i < L(Get(c, "groups")).Count ? D(L(c["groups"])[i]) : D(null);
            mixer.ConnectInput(i, playables[i], 0, Get(spec, "weight") == null ? 1f : N(spec["weight"]));
            mixer.SetLayerAdditive((uint)i, Get(spec, "additive") is bool a && a);
        }
        output.SetSourcePlayable(mixer);
        float dt = N(c["dt"]);
        var s = new StringBuilder("[");
        int f = 0;
        foreach (Dictionary<string, object> frame in L(c["frames"]))
        {
            foreach (var kv in D(Get(frame, "set")))
            {
                float v = N(kv.Value);
                foreach (var playable in playables) switch (kinds[kv.Key])
                {
                    case "bool": playable.SetBool(kv.Key, v != 0f); break;
                    case "int": playable.SetInteger(kv.Key, (int)v); break;
                    case "trigger": if (v != 0f) playable.SetTrigger(kv.Key); else playable.ResetTrigger(kv.Key); break;
                    default: playable.SetFloat(kv.Key, v); break;
                }
            }
            graph.Evaluate(dt);
            var parts = new List<string>();
            foreach (var key in D(frame["expect"]).Keys)
            {
                if (key[0] == '@')
                {
                    var at = key.Substring(1).Split('@');
                    var from = playables[at.Length > 1 ? int.Parse(at[1]) : 0];
                    parts.Add(Str(key) + ": " + from.GetFloat(at[0]).ToString("R", CultureInfo.InvariantCulture));
                    continue;
                }
                if (key[0] == '~')
                {
                    var pose = new HumanPose();
                    using (var handler = new HumanPoseHandler(avatar, root.transform))
                        handler.GetHumanPose(ref pose);
                    int muscle = Array.IndexOf(HumanTrait.MuscleName, key.Substring(1));
                    float read = muscle >= 0 ? pose.muscles[muscle] : key.StartsWith("~RootQ.") ? pose.bodyRotation["xyzw".IndexOf(key[key.Length - 1])]
                        : pose.bodyPosition["xyz".IndexOf(key[key.Length - 1])];
                    parts.Add(Str(key) + ": " + read.ToString("R", CultureInfo.InvariantCulture));
                    continue;
                }
                if (key.Contains(':'))
                {
                    var v = MaterialValue(nodes, key);
                    parts.Add(Str(key) + ": " + (v.HasValue ? v.Value.ToString("R", CultureInfo.InvariantCulture) : "null"));
                    continue;
                }
                int li = layerNames.IndexOf(key);
                if (li >= 0)
                {
                    int hash = playables[layerAt[li].Item1].GetCurrentAnimatorStateInfo(layerAt[li].Item2).shortNameHash;
                    parts.Add(Str(key) + ": " + Str(stateNames[li].FirstOrDefault(n => Animator.StringToHash(n) == hash) ?? "?"));
                    continue;
                }
                int dot = key.LastIndexOf('.');
                var go = nodes[key.Substring(0, dot)];
                var prop = key.Substring(dot + 1);
                float value = prop == "active" ? (go.activeSelf ? 1f : 0f)
                    : prop == "enabled" ? (go.GetComponent<MeshRenderer>().enabled ? 1f : 0f)
                    : prop == "slot" ? Array.IndexOf(palettes[go.name], go.GetComponent<MeshRenderer>().sharedMaterials[0])
                    : prop[0] == 'q' ? go.transform.localRotation["xyzw".IndexOf(prop[1])]
                    : prop[0] == 's' ? go.transform.localScale["xyz".IndexOf(prop[1])] : go.transform.localPosition["xyz".IndexOf(prop)];
                parts.Add(Str(key) + ": " + value.ToString("R", CultureInfo.InvariantCulture));
            }
            s.Append(f++ == 0 ? "\n      {" : ",\n      {").Append(string.Join(", ", parts)).Append('}');
        }
        graph.Destroy();
        UnityEngine.Object.DestroyImmediate(root);
        return s.Append("\n    ]").ToString();
    }

    /// A saved material: `_Color` alone is `Unlit/Color`; with `_Metallic`, `_Glossiness` or `_MainTex_ST` it is
    /// `Standard`. Colours are RGBA as saved (gamma), `_MainTex_ST` is scale xy and offset zw.
    static Material MaterialOf(Dictionary<string, object> spec)
    {
        var m = new Material(Shader.Find(spec.Keys.Any(k => k != "_Color") ? "Standard" : "Unlit/Color"));
        foreach (var kv in spec)
        {
            var v = L(kv.Value).Select(N).ToArray();
            switch (kv.Key)
            {
                case "_Color": m.SetColor(kv.Key, new Color(v[0], v[1], v[2], v[3])); break;
                case "_MainTex_ST":
                    m.SetTextureScale("_MainTex", new Vector2(v[0], v[1]));
                    m.SetTextureOffset("_MainTex", new Vector2(v[2], v[3]));
                    break;
                default: m.SetFloat(kv.Key, N(kv.Value)); break;
            }
        }
        return m;
    }

    /// `<node>:<material>:<property>[.component]` as the material's shader receives it, in curve units; null when
    /// the material lacks the property.
    static float? MaterialValue(Dictionary<string, GameObject> nodes, string key)
    {
        var parts = key.Split(':');
        var r = nodes[parts[0]].GetComponent<Renderer>();
        var mat = r.sharedMaterials[int.Parse(parts[1])];
        int dot = parts[2].LastIndexOf('.');
        var name = dot < 0 ? parts[2] : parts[2].Substring(0, dot);
        int c = dot < 0 ? 0 : "rgbaxyzw".IndexOf(parts[2][dot + 1]) % 4;
        bool st = name.EndsWith("_ST");
        if (!mat.HasProperty(st ? name.Substring(0, name.Length - 3) : name))
            return null;
        bool color = !st && mat.shader.GetPropertyType(mat.shader.FindPropertyIndex(name)) == ShaderPropertyType.Color;
        var block = new MaterialPropertyBlock();
        r.GetPropertyBlock(block, int.Parse(parts[1]));
        if (!block.HasProperty(name))
            r.GetPropertyBlock(block);
        if (block.HasProperty(name))
            return st ? block.GetVector(name)[c] : color ? block.GetColor(name)[c] : block.GetFloat(name);
        if (st)
        {
            var tex = name.Substring(0, name.Length - 3);
            var (scale, offset) = (mat.GetTextureScale(tex), mat.GetTextureOffset(tex));
            return new Vector4(scale.x, scale.y, offset.x, offset.y)[c];
        }
        return color ? mat.GetColor(name)[c] : mat.GetFloat(name);
    }

    static string Str(string s) => "\"" + s.Replace("\\", "\\\\").Replace("\"", "\\\"") + "\"";

    /// A minimal JSON reader: objects, arrays, strings, numbers, booleans and null.
    static class Json
    {
        public static object Parse(string text)
        {
            int i = 0;
            return Value(text, ref i);
        }

        static void Skip(string t, ref int i)
        {
            while (i < t.Length && char.IsWhiteSpace(t[i])) i++;
        }

        static object Value(string t, ref int i)
        {
            Skip(t, ref i);
            char ch = t[i];
            if (ch == '{')
            {
                var d = new Dictionary<string, object>();
                i++;
                Skip(t, ref i);
                if (t[i] == '}') { i++; return d; }
                while (true)
                {
                    var key = (string)Value(t, ref i);
                    Skip(t, ref i);
                    i++; // ':'
                    d[key] = Value(t, ref i);
                    Skip(t, ref i);
                    if (t[i++] == '}') return d;
                }
            }
            if (ch == '[')
            {
                var l = new List<object>();
                i++;
                Skip(t, ref i);
                if (t[i] == ']') { i++; return l; }
                while (true)
                {
                    l.Add(Value(t, ref i));
                    Skip(t, ref i);
                    if (t[i++] == ']') return l;
                }
            }
            if (ch == '"')
            {
                var sb = new StringBuilder();
                i++;
                while (t[i] != '"')
                {
                    if (t[i] == '\\') { i++; sb.Append(t[i] == 'n' ? '\n' : t[i]); }
                    else sb.Append(t[i]);
                    i++;
                }
                i++;
                return sb.ToString();
            }
            if (t.Substring(i).StartsWith("true")) { i += 4; return true; }
            if (t.Substring(i).StartsWith("false")) { i += 5; return false; }
            if (t.Substring(i).StartsWith("null")) { i += 4; return null; }
            int start = i;
            while (i < t.Length && "+-.0123456789eE".IndexOf(t[i]) >= 0) i++;
            return double.Parse(t.Substring(start, i - start), CultureInfo.InvariantCulture);
        }
    }
}
