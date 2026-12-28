// VRChat components (ADR 0042): avatar descriptor (playable layers, viewpoint, visemes, blink, eye look,
// expressions), PhysBones and their colliders, contacts and VRChat constraints, as format JSON in glTF space. Read
// by type name and serialized field names through SerializedObject, so the exporter links no VRChat SDK code. In a
// project without the SDK the components are our stand-ins (ADR 0258), which have the same names.
using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using Civbb.Exporter.StandIns;
using UnityEditor;
using UnityEngine;
using static Civbb.Exporter.Json;

namespace Civbb.Exporter
{
    sealed class VrcExport
    {
        const string AvatarsNs = "VRC.SDK3.Avatars.Components.", DynamicsNs = "VRC.SDK3.Dynamics.";

        internal const string Descriptor = AvatarsNs + "VRCAvatarDescriptor";

        /// The playable layers in VRChat's order; groups keep these names even when empty.
        static readonly string[] Playable = { "Base", "Additive", "Gesture", "Action", "FX" };

        /// The 15 visemes in VRChat's descriptor order, which is the format's `Viseme` order.
        static readonly string[] Visemes = { "Sil", "Pp", "Ff", "Th", "Dd", "Kk", "Ch", "Ss", "Nn", "Rr", "Aa", "E", "I", "O", "U" };

        readonly Transform root;
        readonly Func<Transform, int> node;
        readonly SerializedObject descriptor;
        readonly List<string> notes = new List<string>();
        readonly Dictionary<string, int> skipped = new Dictionary<string, int>();

        /// The descriptor's layer masks by group, filled by `Layers`: the animator export intersects each layer's mask
        /// with its group's; reference renders apply them as VRChat does.
        public readonly Dictionary<string, AvatarMask> Masks = new Dictionary<string, AvatarMask>();
        /// The controllers by group, filled by `Layers`; also those an optimiser generated in memory, which have no path.
        public readonly Dictionary<string, RuntimeAnimatorController> Controllers = new Dictionary<string, RuntimeAnimatorController>();

        public VrcExport(Transform root, Func<Transform, int> node)
        {
            this.root = root;
            this.node = node;
            var d = Components(Descriptor).FirstOrDefault();
            descriptor = d != null ? new SerializedObject(d) : null;
        }

        public bool HasDescriptor => descriptor != null;

        public string Report() => (descriptor == null ? "no VRChat descriptor" : $"VRChat: {string.Join(", ", notes)}") +
            (skipped.Count > 0 ? $"; skipped {string.Join(", ", skipped.Select(s => $"{s.Key} {s.Value}"))}" : "");

        /// What was skipped as a JSON object of counts, for the source package: the compiler repeats it in its report.
        public string Dropped() => skipped.Count == 0 ? null
            : $"{{{string.Join(",", skipped.Select(s => $"{Json.Str(s.Key)}:{s.Value}"))}}}";

        public IEnumerable<(string what, int count)> Skipped() => skipped.Select(s => (s.Key, s.Value));

        public void Skip(string what) => Skip(what, 1);

        public void Skip(string what, int count)
        {
            if (count > 0)
            {
                skipped[what] = skipped.TryGetValue(what, out int n) ? n + count : count;
            }
        }

        /// A type's full name; for a stand-in (ADR 0258) that of the VRChat class it stands for.
        internal static string TypeName(Type type) => type.GetCustomAttribute<StandsForAttribute>()?.Name ?? type.FullName ?? "";

        IEnumerable<Component> Components(string type) => root.GetComponentsInChildren<Component>(true)
            .Where(c => c != null && TypeName(c.GetType()) == type && node(c.transform) >= 0);

        /// The components of a type that do anything, see `Works`.
        IEnumerable<Component> Working(string type) => Components(type).Where(Works);

        /// The components clips switch on, by path and type; set once the animator is exported.
        public HashSet<(string, Type)> SwitchedOn = new HashSet<(string, Type)>();

        /// Whether a component does anything: it is not part of an `EditorOnly` object, and on or switched on by a clip. Those
        /// left out for being off are counted; so are VRChat's that a clip switches on, since they work from the start here.
        public bool Works(Component c)
        {
            if (node(c.transform) < 0)
            {
                return false;
            }
            if (((Behaviour)c).enabled)
            {
                return true;
            }
            var type = c.GetType();
            bool later = SwitchedOn.Contains((AnimationUtility.CalculateTransformPath(c.transform, root), type));
            if (!later || !(c is UnityEngine.Animations.IConstraint))
            {
                Skip(later ? $"disabled start of {type.Name}" : $"{type.Name} (disabled)");
            }
            return later;
        }

        /// A serialized property that must exist; a missing one means an SDK version this exporter does not know.
        static SerializedProperty P(SerializedObject so, string path) =>
            so.FindProperty(path) ?? throw new MissingFieldException(so.targetObject.GetType().Name, path);

        static SerializedProperty P(SerializedProperty p, string path) =>
            p.FindPropertyRelative(path) ?? throw new MissingFieldException(p.propertyPath, path);

        static string EnumName(SerializedProperty p) =>
            p.enumValueIndex >= 0 && p.enumValueIndex < p.enumNames.Length ? p.enumNames[p.enumValueIndex] : "";

        /// The component's own transform when a root transform field is empty.
        static Transform Or(SerializedProperty p, Component c) => p.objectReferenceValue as Transform ?? c.transform;

        /// Playable layer controllers from the descriptor: `(group, controller asset path or null)` in VRChat's
        /// order. Default layers and SDK-owned controllers stay empty (ADR 0042); special layers are left out.
        public List<(string group, string path)> Layers()
        {
            var groups = Playable.ToDictionary(g => g, g => (string)null);
            if (descriptor == null)
            {
                return new List<(string, string)>();
            }
            bool custom = P(descriptor, "customizeAnimationLayers").boolValue;
            var layers = P(descriptor, "baseAnimationLayers");
            int used = 0, defaults = 0, masks = 0;
            for (int i = 0; i < layers.arraySize; i++)
            {
                var l = layers.GetArrayElementAtIndex(i);
                var type = EnumName(P(l, "type"));
                var controller = P(l, "animatorController").objectReferenceValue;
                if (!groups.ContainsKey(type))
                {
                    continue;
                }
                if (!custom || P(l, "isDefault").boolValue || controller == null || AnimatorExport.SdkAsset(controller))
                {
                    defaults++;
                    continue;
                }
                masks += P(l, "mask").objectReferenceValue != null ? 1 : 0;
                Masks[type] = P(l, "mask").objectReferenceValue as AvatarMask;
                groups[type] = AssetDatabase.GetAssetPath(controller);
                Controllers[type] = controller as RuntimeAnimatorController;
                used++;
            }
            int special = 0;
            var specials = P(descriptor, "specialAnimationLayers");
            for (int i = 0; i < specials.arraySize; i++)
            {
                var l = specials.GetArrayElementAtIndex(i);
                special += custom && !P(l, "isDefault").boolValue && P(l, "animatorController").objectReferenceValue != null ? 1 : 0;
            }
            notes.Add($"{used} playable layers ({defaults} default, {masks} masks applied, {special} special layers ignored)");
            return Playable.Select(g => (g, groups[g])).ToList();
        }

        /// Avatar-space eye position. VRChat's view position is a distance in the world from the avatar's root, which the
        /// root's scale does not change (NDMF's `VRChatPlatform` reads it so), as the format's is.
        public Vector3? Viewpoint() => descriptor != null ? P(descriptor, "ViewPosition").vector3Value : (Vector3?)null;

        /// `X_avatar.face`: format `Face` JSON whose binds name the glTF node carrying the mesh (ADR 0042).
        public string Face()
        {
            if (descriptor == null)
            {
                return null;
            }
            var visemes = new List<string>();
            var lipSync = EnumName(P(descriptor, "lipSync"));
            if (lipSync == "VisemeBlendShape" && P(descriptor, "VisemeSkinnedMesh").objectReferenceValue is SkinnedMeshRenderer smr)
            {
                var names = P(descriptor, "VisemeBlendShapes");
                for (int v = 0; v < Visemes.Length && v < names.arraySize; v++)
                {
                    var bind = Bind(smr, names.GetArrayElementAtIndex(v).stringValue);
                    if (bind != null)
                    {
                        visemes.Add($"[\"{Visemes[v]}\",[{bind}]]");
                    }
                }
            }
            notes.Add($"lip sync {lipSync} ({visemes.Count} visemes)");

            var eye = P(descriptor, "customEyeLookSettings");
            var blink = new List<string>();
            if (EnumName(P(eye, "eyelidType")) == "Blendshapes" && P(eye, "eyelidsSkinnedMesh").objectReferenceValue is SkinnedMeshRenderer lids)
            {
                var shapes = P(eye, "eyelidsBlendshapes");
                int index = shapes.arraySize > 0 ? shapes.GetArrayElementAtIndex(0).intValue : -1;
                if (index >= 0 && lids.sharedMesh != null && index < lids.sharedMesh.blendShapeCount && node(lids.transform) >= 0)
                {
                    blink.Add($"{{\"mesh\":{node(lids.transform)},\"shape\":{index},\"weight\":1}}");
                }
                // Looking up and down eyelid shapes have no format field yet.
            }
            notes.Add($"blink {blink.Count}");

            string eyes = "null";
            var left = P(eye, "leftEye").objectReferenceValue as Transform;
            var right = P(eye, "rightEye").objectReferenceValue as Transform;
            if (P(descriptor, "enableEyeLook").boolValue && (node(left) >= 0 || node(right) >= 0))
            {
                // VRChat stores each look direction as the eyes' local rotations; the format keeps the angle from
                // looking straight, followed one to one up to it.
                var straight = P(eye, "eyesLookingStraight.left").quaternionValue;
                string Range(string direction)
                {
                    var q = P(eye, direction + ".left").quaternionValue;
                    float a = Valid(straight) && Valid(q) ? Quaternion.Angle(straight, q) : 0;
                    return $"{{\"input_max\":{Num(a)},\"output_scale\":{Num(a)}}}";
                }
                string Node(Transform t) => node(t) >= 0 ? node(t).ToString() : "null";
                // For the left eye, the nose is to its right: looking right turns it inwards.
                eyes = $"{{\"driver\":{{\"Bones\":{{\"left\":{Node(left)},\"right\":{Node(right)}}}}}," +
                    $"\"horizontal_inner\":{Range("eyesLookingRight")},\"horizontal_outer\":{Range("eyesLookingLeft")}," +
                    $"\"vertical_down\":{Range("eyesLookingDown")},\"vertical_up\":{Range("eyesLookingUp")}}}";
            }
            notes.Add(eyes == "null" ? "no eye look" : "eye look");
            if (visemes.Count == 0 && blink.Count == 0 && eyes == "null")
            {
                return null;
            }
            return $"{{\"visemes\":[{string.Join(",", visemes)}],\"blink\":[{string.Join(",", blink)}],\"eyes\":{eyes}}}";
        }

        static bool Valid(Quaternion q) => q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w > 0.5f;

        string Bind(SkinnedMeshRenderer smr, string shape)
        {
            int index = smr.sharedMesh != null && !string.IsNullOrEmpty(shape) ? smr.sharedMesh.GetBlendShapeIndex(shape) : -1;
            return index >= 0 && node(smr.transform) >= 0
                ? $"{{\"mesh\":{node(smr.transform)},\"shape\":{index},\"weight\":1}}" : null;
        }

        /// `X_expressions`: synced parameters and the menu tree (icons are not exported).
        public string Expressions()
        {
            if (descriptor == null || !P(descriptor, "customExpressions").boolValue)
            {
                return null;
            }
            var parameters = new List<string>();
            if (P(descriptor, "expressionParameters").objectReferenceValue is ScriptableObject ps)
            {
                var list = P(new SerializedObject(ps), "parameters");
                for (int i = 0; i < list.arraySize; i++)
                {
                    var p = list.GetArrayElementAtIndex(i);
                    var name = P(p, "name").stringValue;
                    if (string.IsNullOrEmpty(name))
                    {
                        continue;
                    }
                    parameters.Add($"{{\"name\":{Str(name)},\"kind\":\"{EnumName(P(p, "valueType"))}\"," +
                        $"\"default\":{Num(P(p, "defaultValue").floatValue)},\"saved\":{Bool(P(p, "saved").boolValue)}," +
                        $"\"synced\":{Bool(P(p, "networkSynced").boolValue)}}}");
                }
            }
            int controls = 0;
            var menu = Menu(P(descriptor, "expressionsMenu").objectReferenceValue as ScriptableObject,
                new HashSet<ScriptableObject>(), ref controls);
            notes.Add($"{parameters.Count} expression parameters, {controls} menu controls");
            return $"{{\"parameters\":[{string.Join(",", parameters)}],\"menu\":{menu}}}";
        }

        /// A menu page; a submenu already open higher up becomes an empty page (menus may loop).
        string Menu(ScriptableObject m, HashSet<ScriptableObject> open, ref int count)
        {
            if (m == null || !open.Add(m))
            {
                return "{\"controls\":[]}";
            }
            var list = P(new SerializedObject(m), "controls");
            var controls = new List<string>();
            for (int i = 0; i < list.arraySize; i++)
            {
                var c = list.GetArrayElementAtIndex(i);
                var type = EnumName(P(c, "type"));
                string kind = type == "SubMenu"
                    ? $"{{\"SubMenu\":{Menu(P(c, "subMenu").objectReferenceValue as ScriptableObject, open, ref count)}}}"
                    : $"\"{type}\"";
                var parameter = P(c, "parameter.name").stringValue;
                var subs = P(c, "subParameters");
                var names = Enumerable.Range(0, subs.arraySize)
                    .Select(k => Str(P(subs.GetArrayElementAtIndex(k), "name").stringValue));
                controls.Add($"{{\"name\":{Str(P(c, "name").stringValue)},\"icon\":null,\"kind\":{kind}," +
                    $"\"parameter\":{(string.IsNullOrEmpty(parameter) ? "null" : Str(parameter))}," +
                    $"\"value\":{Num(P(c, "value").floatValue)},\"sub_parameters\":[{string.Join(",", names)}]}}");
                count++;
            }
            open.Remove(m);
            return $"{{\"controls\":[{string.Join(",", controls)}]}}";
        }

        /// `X_dynamics`: PhysBones as chains and the colliders they use.
        public string Dynamics()
        {
            var colliders = new List<string>();
            var colliderIndex = new Dictionary<Component, int>();
            var shared = new List<string>();
            foreach (var c in Working(DynamicsNs + "PhysBone.Components.VRCPhysBoneCollider"))
            {
                try
                {
                    var so = new SerializedObject(c);
                    int n = node(Or(P(so, "rootTransform"), c));
                    var type = EnumName(P(so, "shapeType"));
                    float r = P(so, "radius").floatValue, h = P(so, "height").floatValue;
                    string shape = type == "Sphere" ? $"{{\"Sphere\":{{\"radius\":{Num(r)}}}}}"
                        : type == "Capsule" ? $"{{\"Capsule\":{{\"radius\":{Num(r)},\"height\":{Num(h)}}}}}"
                        : type == "Plane" ? "\"Plane\"" : null;
                    if (n < 0 || shape == null)
                    {
                        Skip("collider");
                        continue;
                    }
                    colliderIndex[c] = colliders.Count;
                    colliders.Add($"{{\"node\":{n},\"shape\":{shape},\"position\":{Vec(P(so, "position").vector3Value)}," +
                        $"\"rotation\":{Quat(P(so, "rotation").quaternionValue)},\"inside\":{Bool(P(so, "insideBounds").boolValue)}}}");
                    var (own, others) = Global(so);
                    if (own || others)
                    {
                        if (type == "Plane" || P(so, "insideBounds").boolValue)
                        {
                            Skip("global collider (not a sphere or capsule that pushes outwards)");
                        }
                        else if (shared.Count == 4)
                        {
                            Skip("global collider (more than four)");
                        }
                        else
                        {
                            shared.Add($"{{\"collider\":{colliderIndex[c]},\"touch\":{{\"own\":{Bool(own)},\"others\":{Bool(others)}}}}}");
                        }
                    }
                }
                catch (MissingFieldException)
                {
                    Skip("collider (unknown fields)");
                }
            }
            var chains = new List<string>();
            int v11 = 0;
            foreach (var c in Working(DynamicsNs + "PhysBone.Components.VRCPhysBone"))
            {
                try
                {
                    var so = new SerializedObject(c);
                    int rootNode = node(Or(P(so, "rootTransform"), c));
                    if (rootNode < 0)
                    {
                        Skip("PhysBone outside the avatar");
                        continue;
                    }
                    v11 += EnumName(P(so, "version")) == "Version_1_0" ? 0 : 1;
                    var ignore = P(so, "ignoreTransforms");
                    var ignored = Enumerable.Range(0, ignore.arraySize)
                        .Select(i => node(ignore.GetArrayElementAtIndex(i).objectReferenceValue as Transform)).Where(i => i >= 0);
                    // The listed colliders count whatever `allowCollision` says; it rules the hands alone (ADR 0256).
                    var used = new List<int>();
                    var list = P(so, "colliders");
                    for (int i = 0; i < list.arraySize; i++)
                    {
                        if (list.GetArrayElementAtIndex(i).objectReferenceValue is Component col && colliderIndex.TryGetValue(col, out int k))
                        {
                            used.Add(k);
                        }
                    }
                    // Whom a permission lets: the avatar's own hands, others'.
                    (bool own, bool others) Who(string allow, string filter)
                    {
                        var mode = EnumName(P(so, allow));
                        return (mode == "True" || (mode == "Other" && P(so, filter + ".allowSelf").boolValue),
                            mode == "True" || (mode == "Other" && P(so, filter + ".allowOthers").boolValue));
                    }
                    var (own, others) = Who("allowCollision", "collisionFilter");
                    string Permission(string name, string filterName, (bool own, bool others) who) =>
                        $"\"{name}\":{Bool(who.own || who.others)}," +
                        (who.own != who.others ? $"\"{filterName}\":{{\"own\":{Bool(who.own)},\"others\":{Bool(who.others)}}}," : "");
                    string G(string field) => Graded(so, field);
                    var rotation = Euler(P(so, "limitRotation").vector3Value);
                    string limit;
                    switch (EnumName(P(so, "limitType")))
                    {
                        case "Angle": limit = $"{{\"Angle\":{{\"max_angle\":{G("maxAngleX")},\"rotation\":{rotation}}}}}"; break;
                        case "Hinge": limit = $"{{\"Hinge\":{{\"max_angle\":{G("maxAngleX")},\"rotation\":{rotation}}}}}"; break;
                        case "Polar": limit = $"{{\"Polar\":{{\"max_pitch\":{G("maxAngleX")},\"max_yaw\":{G("maxAngleZ")},\"rotation\":{rotation}}}}}"; break;
                        default: limit = "\"None\""; break;
                    }
                    var parameter = P(so, "parameter").stringValue;
                    chains.Add($"{{\"root\":{rootNode},\"ignore\":[{string.Join(",", ignored)}]," +
                        $"\"endpoint\":{Vec(P(so, "endpointPosition").vector3Value)}," +
                        $"\"multi_child\":\"{EnumName(P(so, "multiChildType"))}\",\"version\":\"{EnumName(P(so, "version"))}\"," +
                        $"\"integration\":\"{EnumName(P(so, "integrationType"))}\"," +
                        $"\"pull\":{G("pull")},\"spring\":{G("spring")},\"stiffness\":{G("stiffness")},\"gravity\":{G("gravity")}," +
                        $"\"gravity_falloff\":{G("gravityFalloff")},\"immobile\":{G("immobile")}," +
                        $"\"immobile_type\":\"{EnumName(P(so, "immobileType"))}\",\"limit\":{limit},\"radius\":{G("radius")}," +
                        $"\"colliders\":[{string.Join(",", used)}],\"touch\":{{\"own\":{Bool(own)},\"others\":{Bool(others)}}},\"max_stretch\":{G("maxStretch")},\"max_squish\":{G("maxSquish")}," +
                        Permission("allow_grab", "grab_filter", Who("allowGrabbing", "grabFilter")) +
                        Permission("allow_posing", "pose_filter", Who("allowPosing", "poseFilter")) +
                        $"\"parameter\":{(string.IsNullOrEmpty(parameter) ? "null" : Str(parameter))}}}");
                }
                catch (MissingFieldException)
                {
                    Skip("PhysBone (unknown fields)");
                }
            }
            // The hands and fingers, which push every PhysBone that lets them (ADR 0256).
            var global = StandardColliders()
                .Where(c => (c.field.StartsWith("hand") || c.field.StartsWith("finger")) && c.node >= 0 && c.radius > 0)
                .Select(c => $"{{\"node\":{c.node},\"shape\":{Round(c.radius, c.height)},\"position\":{Vec(c.position)}," +
                    $"\"rotation\":{Quat(c.rotation)},\"inside\":false}}")
                .ToList();
            notes.Add($"{chains.Count} PhysBones ({v11} version 1.1), {colliders.Count} colliders, {global.Count} hand colliders" +
                (shared.Count > 0 ? $", {shared.Count} global colliders" : ""));
            return chains.Count + colliders.Count + global.Count > 0
                ? $"{{\"chains\":[{string.Join(",", chains)}],\"colliders\":[{string.Join(",", colliders)}]," +
                    $"\"global\":[{string.Join(",", global)}]" +
                    (shared.Count > 0 ? $",\"shared\":[{string.Join(",", shared)}]" : "") + "}" : null;
        }

        /// Whose chains an author's collider pushes without being in their lists (ADR 0264). An SDK without the fields
        /// has no such colliders. That bit 0 of the flags is the avatars' (bit 1 the worlds', -1 everything) is assumed.
        static (bool own, bool others) Global(SerializedObject so)
        {
            var mode = so.FindProperty("globalCollision");
            var self = so.FindProperty("globalCollisionAllowSelf");
            var others = so.FindProperty("globalCollisionAllowOthers");
            var flags = so.FindProperty("globalCollisionFlags");
            switch (mode == null ? "False" : EnumName(mode))
            {
                case "True":
                    return (true, true);
                case "Other" when flags != null && (flags.intValue & 1) != 0:
                    return (self?.boolValue ?? false, others?.boolValue ?? false);
                default:
                    return (false, false);
            }
        }

        /// A sphere, or with a height a capsule.
        static string Round(float r, float h) =>
            h > 0 ? $"{{\"Capsule\":{{\"radius\":{Num(r)},\"height\":{Num(h)}}}}}" : $"{{\"Sphere\":{{\"radius\":{Num(r)}}}}}";

        /// A PhysBone value and its curve over depth, sampled at nine points (VRChat multiplies the value by it).
        static string Graded(SerializedObject so, string field)
        {
            var curve = P(so, field + "Curve").animationCurveValue;
            var points = curve != null && curve.length > 0
                ? Enumerable.Range(0, 9).Select(i => Nums(i / 8f, curve.Evaluate(i / 8f))) : Enumerable.Empty<string>();
            return $"{{\"value\":{Num(P(so, field).floatValue)},\"curve\":[{string.Join(",", points)}]}}";
        }

        /// `X_contacts`: senders and receivers; the component's node when it is not the root transform (ADR 0047).
        public string Contacts()
        {
            var senders = new List<string>();
            var receivers = new List<string>();
            foreach (var receiver in new[] { false, true })
            {
                var type = DynamicsNs + "Contact.Components." + (receiver ? "VRCContactReceiver" : "VRCContactSender");
                foreach (var c in Working(type))
                {
                    try
                    {
                        var so = new SerializedObject(c);
                        int n = node(Or(P(so, "rootTransform"), c));
                        int own = node(c.transform);
                        var shapeType = EnumName(P(so, "shapeType"));
                        float r = P(so, "radius").floatValue, h = P(so, "height").floatValue;
                        var size = P(so, "size").vector3Value;
                        string shape = shapeType == "Sphere" ? $"{{\"Sphere\":{{\"radius\":{Num(r)}}}}}"
                            : shapeType == "Capsule" ? $"{{\"Capsule\":{{\"radius\":{Num(r)},\"height\":{Num(h)}}}}}"
                            : shapeType == "Box" ? $"{{\"Box\":{{\"size\":{Nums(size.x, size.y, size.z)}}}}}" : null;
                        if (n < 0 || shape == null)
                        {
                            Skip($"contact {shapeType}");
                            continue;
                        }
                        var tags = P(so, "collisionTags");
                        var tagList = Enumerable.Range(0, tags.arraySize).Select(i => Str(tags.GetArrayElementAtIndex(i).stringValue));
                        var component = own >= 0 && own != n ? $"\"component\":{own}," : "";
                        var head = $"{{\"volume\":{{\"node\":{n},{component}\"shape\":{shape},\"position\":{Vec(P(so, "position").vector3Value)}," +
                            $"\"rotation\":{Quat(P(so, "rotation").quaternionValue)}}},\"tags\":[{string.Join(",", tagList)}]," +
                            $"\"local_only\":{Bool(P(so, "localOnly").boolValue)}";
                        if (!receiver)
                        {
                            senders.Add(head + "}");
                            continue;
                        }
                        receivers.Add(head + $",\"parameter\":{Str(P(so, "parameter").stringValue)}," +
                            $"\"kind\":\"{EnumName(P(so, "receiverType"))}\",\"allow_self\":{Bool(P(so, "allowSelf").boolValue)}," +
                            $"\"allow_others\":{Bool(P(so, "allowOthers").boolValue)},\"min_velocity\":{Num(P(so, "minVelocity").floatValue)}," +
                            $"\"face\":{Bool(P(so, "useFaceProximity").boolValue)}}}");
                    }
                    catch (MissingFieldException)
                    {
                        Skip("contact (unknown fields)");
                    }
                }
            }
            int authored = senders.Count;
            senders.AddRange(StandardSenders(senders));
            notes.Add($"{authored} contact senders, {senders.Count - authored} standard senders, {receivers.Count} receivers");
            return senders.Count + receivers.Count > 0
                ? $"{{\"senders\":[{string.Join(",", senders)}],\"receivers\":[{string.Join(",", receivers)}]}}" : null;
        }

        /// The descriptor's standard colliders as senders with VRChat's body-part tags (ADR 0061); those whose most
        /// specific tag an author's sender already carries are left out.
        IEnumerable<string> StandardSenders(List<string> authored)
        {
            foreach (var c in StandardColliders())
            {
                if (authored.Any(s => s.Contains(Str(c.tags[c.tags.Length - 1]))))
                {
                    continue;
                }
                if (c.node < 0 || c.radius <= 0)
                {
                    Skip("standard collider (no bone)");
                    continue;
                }
                yield return $"{{\"volume\":{{\"node\":{c.node},\"shape\":{Round(c.radius, c.height)},\"position\":{Vec(c.position)}," +
                    $"\"rotation\":{Quat(c.rotation)}}},\"tags\":[{string.Join(",", c.tags.Select(Str))}],\"local_only\":false}}";
            }
        }

        List<(string field, string[] tags, int node, float radius, float height, Vector3 position, Quaternion rotation)> standard;

        /// The descriptor's standard colliders that are not disabled, once. Automatic ones are computed by the SDK's own
        /// `UpdateAutoColliders` (by reflection). Without it, one the file stores is taken as it is, and any other is sized
        /// from the skeleton (ADR 0259).
        List<(string field, string[] tags, int node, float radius, float height, Vector3 position, Quaternion rotation)> StandardColliders()
        {
            if (standard != null)
            {
                return standard;
            }
            standard = new List<(string, string[], int, float, float, Vector3, Quaternion)>();
            if (descriptor == null)
            {
                return standard;
            }
            var update = descriptor.targetObject.GetType().GetMethod("UpdateAutoColliders", Type.EmptyTypes);
            if (update != null)
            {
                update.Invoke(descriptor.targetObject, null);
                descriptor.Update();
            }
            var animator = root.GetComponent<Animator>();
            var view = root.TransformPoint(P(descriptor, "ViewPosition").vector3Value);
            var fields = new List<(string field, string[] tags)> { ("head", new[] { "Head" }), ("torso", new[] { "Torso" }) };
            foreach (var side in new[] { "L", "R" })
            {
                fields.Add(("hand" + side, new[] { "Hand", "Hand" + side }));
                fields.Add(("foot" + side, new[] { "Foot", "Foot" + side }));
                foreach (var finger in new[] { "Index", "Middle", "Ring", "Little" })
                {
                    fields.Add(($"finger{finger}{side}", new[] { "Finger", "Finger" + side, "Finger" + finger, $"Finger{finger}{side}" }));
                }
            }
            foreach (var (field, tags) in fields)
            {
                var c = descriptor.FindProperty("collider_" + field);
                if (c == null || EnumName(P(c, "state")) == "Disabled")
                {
                    continue;
                }
                var bone = P(c, "transform").objectReferenceValue as Transform;
                float radius = P(c, "radius").floatValue;
                if (update == null && (bone == null || radius <= 0))
                {
                    var sized = StandardCollider.Size(animator, field, view);
                    standard.Add((field, tags, node(sized.bone), sized.radius, sized.height, sized.position, sized.rotation));
                    continue;
                }
                standard.Add((field, tags, node(bone), radius, P(c, "height").floatValue, P(c, "position").vector3Value,
                    P(c, "rotation").quaternionValue));
            }
            return standard;
        }

        /// VRChat constraints as format `Constraint` JSON with their options (ADR 0040).
        public List<string> Constraints()
        {
            var list = new List<string>();
            foreach (var kind in new[] { "Position", "Rotation", "Scale", "Parent" })
            {
                foreach (var c in Working(DynamicsNs + $"Constraint.Components.VRC{kind}Constraint"))
                {
                    try
                    {
                        list.Add(Constraint(kind, c));
                    }
                    catch (MissingFieldException)
                    {
                        Skip($"VRC{kind}Constraint (unknown fields)");
                    }
                }
            }
            foreach (var kind in new[] { "Aim", "LookAt" })
            {
                foreach (var _ in Working(DynamicsNs + $"Constraint.Components.VRC{kind}Constraint"))
                {
                    Skip($"VRC{kind}Constraint");
                }
            }
            notes.Add($"{list.Count} VRChat constraints");
            return list;
        }

        string Constraint(string kind, Component c)
        {
            var so = new SerializedObject(c);
            int target = node(Or(P(so, "TargetTransform"), c));
            if (target < 0)
            {
                throw new MissingFieldException(c.name, "TargetTransform outside the avatar");
            }
            string Axes(string what) => $"[{Bool(P(so, $"Affects{what}X").boolValue)},{Bool(P(so, $"Affects{what}Y").boolValue)}," +
                $"{Bool(P(so, $"Affects{what}Z").boolValue)}]";
            Vector3 V(string f) => P(so, f).vector3Value;
            string json, axes, rest;
            switch (kind)
            {
                case "Position":
                    json = $"{{\"Position\":{{\"offset\":{Vec(V("PositionOffset"))}}}}}";
                    axes = Axes("Position");
                    rest = Transform(V("PositionAtRest"), Quaternion.identity, Vector3.one);
                    break;
                case "Rotation":
                    json = $"{{\"Rotation\":{{\"offset\":{Euler(V("RotationOffset"))}}}}}";
                    axes = Axes("Rotation");
                    rest = Transform(Vector3.zero, Quaternion.Euler(V("RotationAtRest")), Vector3.one);
                    break;
                case "Scale":
                    var s = V("ScaleOffset");
                    json = $"{{\"Scale\":{{\"offset\":{Nums(s.x, s.y, s.z)}}}}}";
                    axes = Axes("Scale");
                    rest = Transform(Vector3.zero, Quaternion.identity, V("ScaleAtRest"));
                    break;
                default:
                    json = $"{{\"Parent\":{{\"rotation_axes\":{Axes("Rotation")}}}}}";
                    axes = Axes("Position");
                    rest = Transform(V("PositionAtRest"), Quaternion.Euler(V("RotationAtRest")), Vector3.one);
                    break;
            }
            var sources = P(so, "Sources");
            int count = P(sources, "totalLength").intValue;
            var overflow = P(sources, "overflowList");
            var parts = new List<string>();
            for (int i = 0; i < count; i++)
            {
                var src = i < 16 ? P(sources, $"source{i}") : overflow.GetArrayElementAtIndex(i - 16);
                int n = node(P(src, "SourceTransform").objectReferenceValue as Transform);
                if (n < 0)
                {
                    Skip("constraint source outside the avatar");
                    continue;
                }
                var offset = kind == "Parent"
                    ? Transform(P(src, "ParentPositionOffset").vector3Value, Quaternion.Euler(P(src, "ParentRotationOffset").vector3Value), Vector3.one)
                    : Transform(Vector3.zero, Quaternion.identity, Vector3.one);
                parts.Add($"{{\"node\":{n},\"weight\":{Num(P(src, "Weight").floatValue)},\"offset\":{offset}}}");
            }
            return $"{{\"kind\":{json},\"target\":{target},\"sources\":[{string.Join(",", parts)}]," +
                $"\"weight\":{Num(P(so, "GlobalWeight").floatValue)},\"active\":{Bool(P(so, "IsActive").boolValue)},\"axes\":{axes}," +
                $"\"rest\":{rest},\"options\":{{\"local_space\":{Bool(P(so, "SolveInLocalSpace").boolValue)}," +
                $"\"freeze\":{Bool(P(so, "FreezeToWorld").boolValue)},\"rebake\":{Bool(P(so, "RebakeOffsetsWhenUnfrozen").boolValue)}}}}}";
        }

        /// Counts every component this exporter does not carry, so no part of an avatar is lost silently: VRChat's (head
        /// chops, spatial audio settings, station, ...), Unity's (particles, lights, cloth, ...), missing scripts, and those of
        /// build-time tools (Modular Avatar, NDMF, VRCFury), whose avatar is not in its final form yet (#97).
        public void CountOthers()
        {
            var known = new HashSet<string> { "VRCAvatarDescriptor", "VRCPhysBone", "VRCPhysBoneCollider", "VRCContactSender",
                "VRCContactReceiver", "VRCPositionConstraint", "VRCRotationConstraint", "VRCScaleConstraint",
                "VRCParentConstraint", "VRCAimConstraint", "VRCLookAtConstraint", "PipelineManager",
                "Transform", "Animator", "SkinnedMeshRenderer", "MeshRenderer", "MeshFilter", "PositionConstraint",
                "RotationConstraint", "ScaleConstraint", "ParentConstraint", "AimConstraint", "LookAtConstraint",
                "AudioSource" };
            foreach (var c in root.GetComponentsInChildren<Component>(true))
            {
                if (c == null)
                {
                    Skip("missing script");
                    continue;
                }
                if (node(c.transform) < 0)
                {
                    continue;
                }
                var type = c.GetType();
                if (type.FullName.StartsWith("nadena.") || type.FullName.StartsWith("VF."))
                {
                    Skip($"unbuilt {type.Name}");
                }
                else if (!known.Contains(type.Name))
                {
                    Skip(type.Name);
                }
            }
        }
    }
}
