// VRChat state behaviours as format `Behaviour` JSON (ADR 0042), read by type name and serialized field names: parameter
// drivers, tracking control, layer and playable layer control, locomotion control, play audio (ADR 0162). Others are
// counted and left out.
using System;
using System.Collections.Generic;
using System.Linq;
using UnityEditor;
using UnityEngine;
using static Civbb.Exporter.Json;

namespace Civbb.Exporter
{
    sealed class BehaviourExport
    {
        const string Ns = "VRC.SDK3.Avatars.Components.";

        static readonly (string field, string part)[] Tracking =
        {
            ("trackingHead", "Head"), ("trackingLeftHand", "LeftHand"), ("trackingRightHand", "RightHand"),
            ("trackingHip", "Hip"), ("trackingLeftFoot", "LeftFoot"), ("trackingRightFoot", "RightFoot"),
            ("trackingLeftFingers", "LeftFingers"), ("trackingRightFingers", "RightFingers"),
            ("trackingEyes", "Eyes"), ("trackingMouth", "Mouth"),
        };

        readonly AudioExport audio;
        readonly Dictionary<string, int> skipped = new Dictionary<string, int>();

        public BehaviourExport(AudioExport audio) => this.audio = audio;

        void Skip(string what) => skipped[what] = skipped.TryGetValue(what, out int n) ? n + 1 : 1;

        /// What was left out, by kind.
        public IReadOnlyDictionary<string, int> Skipped => skipped;

        public string Report() => skipped.Count == 0 ? "none skipped"
            : "skipped " + string.Join(", ", skipped.Select(s => $"{s.Key} {s.Value}"));

        static string EnumName(SerializedProperty p) =>
            p.enumValueIndex >= 0 && p.enumValueIndex < p.enumNames.Length ? p.enumNames[p.enumValueIndex] : "";

        static SerializedProperty P(SerializedObject so, string path) =>
            so.FindProperty(path) ?? throw new MissingFieldException(so.targetObject.GetType().Name, path);

        static SerializedProperty P(SerializedProperty p, string path) =>
            p.FindPropertyRelative(path) ?? throw new MissingFieldException(p.propertyPath, path);

        /// One behaviour's JSON, or null when it has no format counterpart. `param` gives a parameter's index (-1
        /// unknown), `group` a playable layer's group index, `layer` a group's layer as a flattened layer index.
        public string Write(StateMachineBehaviour b, Func<string, int> param, Func<string, int> group,
            Func<string, int, int> layer)
        {
            if (b == null)
            {
                Skip("missing script");
                return null;
            }
            var type = VrcExport.TypeName(b.GetType());
            try
            {
                var so = new SerializedObject(b);
                switch (type)
                {
                    case Ns + "VRCAvatarParameterDriver": return Driver(so, param);
                    case Ns + "VRCAnimatorTrackingControl":
                        var parts = Tracking.Select(t => (t.part, mode: EnumName(P(so, t.field))))
                            .Where(t => t.mode != "NoChange").Select(t => $"[\"{t.part}\",\"{t.mode}\"]");
                        return $"{{\"TrackingControl\":[{string.Join(",", parts)}]}}";
                    case Ns + "VRCAnimatorLayerControl":
                        int l = layer(EnumName(P(so, "playable")), P(so, "layer").intValue);
                        if (l < 0)
                        {
                            Skip("layer control of a missing layer");
                            return null;
                        }
                        return $"{{\"LayerWeight\":{{\"layer\":{l},\"goal\":{Num(P(so, "goalWeight").floatValue)}," +
                            $"\"duration\":{Num(P(so, "blendDuration").floatValue)}}}}}";
                    case Ns + "VRCPlayableLayerControl":
                        int g = group(EnumName(P(so, "layer")));
                        if (g < 0)
                        {
                            Skip("playable layer control of a missing group");
                            return null;
                        }
                        return $"{{\"GroupWeight\":{{\"group\":{g},\"goal\":{Num(P(so, "goalWeight").floatValue)}," +
                            $"\"duration\":{Num(P(so, "blendDuration").floatValue)}}}}}";
                    case Ns + "VRCAnimatorLocomotionControl":
                        return $"{{\"Locomotion\":{{\"disabled\":{Bool(P(so, "disableLocomotion").boolValue)}}}}}";
                    case Ns + "VRCAnimatorPlayAudio" when audio != null: return PlayAudio(so, param);
                    default:
                        Skip(b.GetType().Name);
                        return null;
                }
            }
            catch (MissingFieldException)
            {
                Skip($"{b.GetType().Name} (unknown fields)");
                return null;
            }
        }

        /// Play audio as the format's audio action. Property names from public MIT-licensed tools, meanings from
        /// VRChat's public documentation (ADR 0162).
        string PlayAudio(SerializedObject so, Func<string, int> param)
        {
            int source = audio.SourceAt(P(so, "SourcePath").stringValue);
            if (source < 0)
            {
                Skip("play audio on a missing source");
                return null;
            }
            // A setting applies always (0), only to a source that is not playing (1), or never (2).
            void Setting(List<string> to, string name, string field, Func<string> value)
            {
                int when = P(so, field + "ApplySettings").enumValueIndex;
                if (when == 0 || when == 1)
                {
                    to.Add($"\"{name}\":{{{value()},\"if_stopped\":{Bool(when == 1)}}}");
                }
            }
            string Range(string field, float lowest, float highest)
            {
                var r = P(so, field).vector2Value;
                float a = Mathf.Clamp(r.x, lowest, highest), b = Mathf.Clamp(r.y, lowest, highest);
                return $"\"min\":{Num(Mathf.Min(a, b))},\"max\":{Num(Mathf.Max(a, b))}";
            }
            var parts = new List<string> { $"\"source\":{source}" };
            var list = P(so, "Clips");
            if (list.arraySize > 0)
            {
                Setting(parts, "clip", "Clips", () => ClipChoice(so, list, param));
            }
            Setting(parts, "volume", "Volume", () => Range("Volume", 0, 1));
            Setting(parts, "pitch", "Pitch", () => Range("Pitch", -3, 3));
            Setting(parts, "looping", "Loop", () => $"\"looping\":{Bool(P(so, "Loop").boolValue)}");
            foreach (var (name, field) in new[] { ("stop_on_enter", "StopOnEnter"), ("play_on_enter", "PlayOnEnter"),
                ("stop_on_exit", "StopOnExit"), ("play_on_exit", "PlayOnExit") })
            {
                parts.Add($"\"{name}\":{Bool(P(so, field).boolValue)}");
            }
            parts.Add($"\"delay\":{Num(Mathf.Clamp(P(so, "DelayInSeconds").floatValue, 0, 60))}");
            return $"{{\"Audio\":{{{string.Join(",", parts)}}}}}";
        }

        string ClipChoice(SerializedObject so, SerializedProperty list, Func<string, int> param)
        {
            int count = list.arraySize;
            string order;
            switch (P(so, "PlaybackOrder").enumValueIndex)
            {
                case 0: order = "{\"type\":\"random\"}"; break;
                case 1: order = "{\"type\":\"random_no_repeat\"}"; break;
                case 2: order = "{\"type\":\"cycle\"}"; break;
                case 3:
                    int entry = param(P(so, "ParameterName").stringValue);
                    order = entry >= 0 ? $"{{\"type\":\"entry\",\"entry\":{entry}}}" : "{\"type\":\"cycle\"}";
                    if (entry < 0)
                    {
                        // Documented: without the parameter the first clip plays.
                        Skip("play audio order by a missing parameter");
                        count = 1;
                    }
                    break;
                default: throw new MissingFieldException(so.targetObject.GetType().Name, "PlaybackOrder");
            }
            var clips = Enumerable.Range(0, count)
                .Select(i => audio.Clip(list.GetArrayElementAtIndex(i).objectReferenceValue as AudioClip));
            return $"\"clips\":[{string.Join(",", clips)}],\"order\":{order}";
        }

        string Driver(SerializedObject so, Func<string, int> param)
        {
            var list = P(so, "parameters");
            var ops = new List<string>();
            for (int i = 0; i < list.arraySize; i++)
            {
                var p = list.GetArrayElementAtIndex(i);
                int dst = param(P(p, "name").stringValue);
                if (dst < 0)
                {
                    Skip("driver operation on a missing parameter");
                    continue;
                }
                float value = P(p, "value").floatValue;
                switch (EnumName(P(p, "type")))
                {
                    case "Set": ops.Add($"{{\"Set\":{{\"param\":{dst},\"value\":{Num(value)}}}}}"); break;
                    case "Add": ops.Add($"{{\"Add\":{{\"param\":{dst},\"value\":{Num(value)}}}}}"); break;
                    case "Random":
                        ops.Add($"{{\"Random\":{{\"param\":{dst},\"min\":{Num(P(p, "valueMin").floatValue)}," +
                            $"\"max\":{Num(P(p, "valueMax").floatValue)},\"chance\":{Num(P(p, "chance").floatValue)}}}}}");
                        if (P(p, "preventRepeats").boolValue)
                        {
                            Skip("random prevent repeats");
                        }
                        break;
                    case "Copy":
                        int src = param(P(p, "source").stringValue);
                        if (src < 0)
                        {
                            Skip("driver copy from a missing parameter");
                            continue;
                        }
                        var remap = P(p, "convertRange").boolValue
                            ? $"[{Nums(P(p, "sourceMin").floatValue, P(p, "sourceMax").floatValue)}," +
                              $"{Nums(P(p, "destMin").floatValue, P(p, "destMax").floatValue)}]"
                            : "null";
                        ops.Add($"{{\"Copy\":{{\"src\":{src},\"dst\":{dst},\"remap\":{remap}}}}}");
                        break;
                    default:
                        Skip("driver operation type");
                        break;
                }
            }
            return $"{{\"ParameterDriver\":{{\"local_only\":{Bool(P(so, "localOnly").boolValue)},\"ops\":[{string.Join(",", ops)}]}}}}";
        }
    }
}
