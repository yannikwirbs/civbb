// What `X_scripts` carries (ADR 0294): the assets scripts can name, and of every object the components of ADR 0291's kinds
// with their start values. No SDK reference.
using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using UnityEngine;
using static Civbb.Exporter.Json;
using Object = UnityEngine.Object;

namespace Civbb.Exporter
{
    sealed class ScriptScene
    {
        /// What `Asset` gives for what has no number: there is no kind for it, or it cannot be written and is counted.
        const int NoKind = -1, Unwritable = -2;

        const int LongestText = 16384;

        /// The component types by their bit (ADR 0291). After them come `Text` and the pickup, both looked for by name, as
        /// neither the UI package nor the SDK need be there.
        static readonly Type[] Kinds = { typeof(MeshRenderer), typeof(SkinnedMeshRenderer), typeof(MeshFilter), typeof(BoxCollider),
            typeof(SphereCollider), typeof(CapsuleCollider), typeof(MeshCollider), typeof(Rigidbody), typeof(AudioSource),
            typeof(ReflectionProbe) };

        const int TextKind = 10, PickupKind = 11;

        const string TextType = "UnityEngine.UI.Text", PickupType = "VRC.SDKBase.VRC_Pickup";

        const int Renderers = 1 << 0 | 1 << 1, Filter = 1 << 2, Box = 1 << 3, Sphere = 1 << 4, Colliders = 0b1111 << 3,
            Body = 1 << 7, Source = 1 << 8, Probe = 1 << 9, Text = 1 << TextKind, Pickup = 1 << PickupKind;

        /// ADR 0291's properties by number, without those that are zero at the start whatever the scene says: the kinds
        /// that have each, its value and its default.
        static readonly (int number, int kinds, Func<Component, object> value, object normal)[] Properties =
        {
            (0, Renderers, c => ((Renderer)c).enabled, true),
            (1, Colliders, c => ((Collider)c).enabled, true),
            (2, Colliders, c => ((Collider)c).isTrigger, false),
            (3, Body, c => ((Rigidbody)c).isKinematic, false),
            (4, Source, c => ((AudioSource)c).volume, 1f),
            (5, Source, c => ((AudioSource)c).pitch, 1f),
            (6, Source, c => ((AudioSource)c).loop, false),
            (7, Probe, c => (int)((ReflectionProbe)c).mode, 0),
            (8, Probe, c => (int)((ReflectionProbe)c).refreshMode, 0),
            (9, Probe, c => (int)((ReflectionProbe)c).timeSlicingMode, 0),
            (10, Sphere, c => ((SphereCollider)c).radius, 0.5f),
            (13, Box, c => ((BoxCollider)c).center, Vector3.zero),
            (14, Box, c => ((BoxCollider)c).size, Vector3.one),
            (15, Renderers, c => ((Renderer)c).sharedMaterial, null),
            (16, Filter, c => ((MeshFilter)c).sharedMesh, null),
            (17, Source, c => ((AudioSource)c).clip, null),
            (18, Text, c => (string)c.GetType().GetProperty("text").GetValue(c), ""),
            (19, Pickup, c => Member(c, "pickupable", true), true),
            (20, Pickup, c => Member(c, "DisallowTheft", false), false),
            (21, Pickup, c => Member(c, "InteractionText", ""), ""),
            (22, Pickup, c => Member(c, "UseText", ""), ""),
        };

        /// Whether a type is a pickup or derives from one, known by its name.
        internal static bool IsPickup(Type type)
        {
            for (; type != null; type = type.BaseType)
            {
                if (VrcExport.TypeName(type) == PickupType)
                {
                    return true;
                }
            }
            return false;
        }

        /// A public field or property of that name, or `normal` where there is none or it is null or of another type.
        static object Member(Component c, string name, object normal)
        {
            const BindingFlags Public = BindingFlags.Instance | BindingFlags.Public;
            var type = c.GetType();
            var value = type.GetField(name, Public)?.GetValue(c) ?? type.GetProperty(name, Public)?.GetValue(c);
            return value?.GetType() == normal.GetType() ? value : normal;
        }

        readonly Glb.Writer writer;
        readonly AudioExport audio;
        readonly Action<string, int> skip;
        readonly List<string> assets = new List<string>();
        readonly Dictionary<Object, int> index = new Dictionary<Object, int>();

        public ScriptScene(Glb.Writer writer, AudioExport audio, Action<string, int> skip)
        {
            (this.writer, this.audio, this.skip) = (writer, audio, skip);
        }

        /// How many assets have a number.
        public int Count => assets.Count;

        /// The place of an asset in the list, given now if new and written into the GLB if nothing else did; negative
        /// for what gets none.
        public int Asset(Object to)
        {
            if (index.TryGetValue(to, out int found))
            {
                return found;
            }
            string json;
            switch (to)
            {
                case Material material:
                    json = $"{{\"material\":{writer.MaterialFor(material)}}}";
                    break;
                case Texture2D texture:
                    int at = writer.TextureFor(texture);
                    // of the data, whatever the project's colour space is
                    json = at < 0 ? null : $"{{\"texture\":{at},\"srgb\":{Bool(texture.isDataSRGB)}}}";
                    break;
                case AudioClip clip:
                    json = $"{{\"clip\":{audio.Clip(clip)}}}";
                    break;
                case Mesh mesh:
                    int node = writer.MeshNode(mesh);
                    json = node < 0 ? null : $"{{\"mesh\":{node}}}";
                    break;
                default:
                    return NoKind;
            }
            if (json == null)
            {
                return index[to] = Unwritable;
            }
            assets.Add(json);
            return index[to] = assets.Count - 1;
        }

        /// `X_scripts`: the objects in the order of their nodes, and the assets named so far or by them. `lower` are the
        /// renderers of later LOD levels, whose meshes are not written for their filters.
        public string Extension(IEnumerable<Transform> exported, HashSet<Renderer> lower)
        {
            var objects = exported.OrderBy(writer.NodeIndex).Select(t => Entry(t, lower)).Where(o => o != null).ToList();
            return $"{{\"assets\":[{string.Join(",", assets)}],\"objects\":[{string.Join(",", objects)}]}}";
        }

        /// An object's entry, or null if it has no component of any kind.
        string Entry(Transform t, HashSet<Renderer> lower)
        {
            // the first component of each kind, in the object's order
            var found = new List<(int bit, Component component)>();
            int kinds = 0;
            foreach (var c in t.GetComponents<Component>())
            {
                if (c == null)
                {
                    continue;
                }
                var type = c.GetType();
                int kind = type.FullName == TextType ? TextKind : IsPickup(type) ? PickupKind : Array.IndexOf(Kinds, type);
                if (kind >= 0 && (kinds & 1 << kind) == 0)
                {
                    kinds |= 1 << kind;
                    found.Add((1 << kind, c));
                }
            }
            if (kinds == 0)
            {
                return null;
            }
            var renderer = t.GetComponent<Renderer>();
            bool far = renderer != null && lower.Contains(renderer);
            var values = new List<string>();
            foreach (var (number, has, get, normal) in Properties)
            {
                var component = found.FirstOrDefault(f => (f.bit & has) != 0).component;
                if (component == null || far && component is MeshFilter)
                {
                    continue;
                }
                var value = get(component);
                // Unity's missing references equal null only as Unity's objects
                if (value is Object o && o == null || Equals(value, normal))
                {
                    continue;
                }
                var json = Value(value);
                if (json != null)
                {
                    values.Add($"[{number},{json}]");
                }
            }
            var with = values.Count > 0 ? $",\"values\":[{string.Join(",", values)}]" : "";
            return $"{{\"node\":{writer.NodeIndex(t)},\"kinds\":{kinds}{with}}}";
        }

        /// A value as the extension writes it, or null for none.
        string Value(object value)
        {
            switch (value)
            {
                case null: return null;
                case bool b: return $"{{\"number\":{(b ? 1 : 0)}}}";
                case int i: return $"{{\"number\":{Num(i)}}}";
                case float f: return $"{{\"number\":{Num(f)}}}";
                case Vector3 v: return $"{{\"vector\":{Nums(v.x, v.y, v.z)}}}";
                case string s:
                    if (s.Length > LongestText)
                    {
                        // not through the middle of a character
                        s = s.Substring(0, LongestText - (char.IsHighSurrogate(s[LongestText - 1]) ? 1 : 0));
                        skip("long text (cut)", 1);
                    }
                    return $"{{\"text\":{Str(s)}}}";
                default:
                    int asset = Asset((Object)value);
                    return asset < 0 ? null : $"{{\"asset\":{asset}}}";
            }
        }
    }
}
