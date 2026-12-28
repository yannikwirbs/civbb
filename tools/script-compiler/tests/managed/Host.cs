// UnityEngine.Host for scripts that .NET runs: the same members as library/extern/Host.cs, answered by the tests' scene.
using System;
using System.Collections.Generic;
using VRC.SDKBase;
using Scene = Civbb.ScriptCompiler.Tests.Scene;

namespace Civbb.Library
{
    sealed class KindsAttribute : Attribute
    {
        public readonly int Mask;
        public KindsAttribute(int mask) { Mask = mask; }
    }
}

namespace UnityEngine
{
    public static class Host
    {
        public static Scene scene;
        public static readonly List<Object> scripts = new List<Object>(); // in the order of world.json
        static readonly Dictionary<(int, Type), Object> objects = new Dictionary<(int, Type), Object>();

        public static Object Get(int handle, Type type)
        {
            if (handle == 0) return null;
            if (!objects.TryGetValue((handle, type), out var o))
            {
                objects[(handle, type)] = o = (Object)Activator.CreateInstance(type);
                o.handle = handle;
            }
            return o;
        }

        public static T Same<T>(Object o) => (T)(object)Get(o.handle, typeof(T));
        public static T Find<T>(Object o)
        {
            if (typeof(T) == typeof(Transform)) return Same<T>(o);
            if (Attribute.GetCustomAttribute(typeof(T), typeof(Civbb.Library.KindsAttribute), false) is Civbb.Library.KindsAttribute kinds)
                return (T)(object)Get(I("component", o.handle, kinds.Mask), typeof(T));
            foreach (var s in scripts) if (s.handle == o.handle && s is T t) return t;
            return default;
        }

        public static Component FindType(Object o, Type type) =>
            (Component)typeof(Host).GetMethod("Find").MakeGenericMethod(type).Invoke(null, new object[] { o });

        public static void Send(UdonSharp.UdonSharpBehaviour to, string name)
        {
            for (var t = to.GetType(); name != null && t != typeof(UdonSharp.UdonSharpBehaviour); t = t.BaseType)
                if (t.GetMethod(name, System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.Public
                    | System.Reflection.BindingFlags.DeclaredOnly, Type.EmptyTypes) is { } m)
                {
                    m.Invoke(to, null);
                    return;
                }
        }

        // The queue of library/runtime/Later.cs.
        sealed class Waiting { public UdonSharp.UdonSharpBehaviour to; public string name; public float due; public int left; public bool counts; }
        static List<Waiting> waiting = new List<Waiting>();

        static void Wait(Waiting w) { if (waiting.Count < 4096) waiting.Add(w); }
        public static void Delay(UdonSharp.UdonSharpBehaviour to, string name, float seconds) =>
            Wait(new Waiting { to = to, name = name, due = seconds > 0f ? TimeSinceLoad() + seconds : 0f });
        public static void DelayFrames(UdonSharp.UdonSharpBehaviour to, string name, int frames) =>
            Wait(new Waiting { to = to, name = name, left = Math.Max(frames, 1), counts = true });

        public static void RunDelayed()
        {
            var now = TimeSinceLoad();
            var due = new List<Waiting>();
            var kept = new List<Waiting>();
            foreach (var w in waiting) ((w.counts ? --w.left <= 0 : now >= w.due) ? due : kept).Add(w);
            waiting = kept;
            foreach (var w in due) Send(w.to, w.name);
        }

        // Saving and loading happen in the module alone.
        public static void RequestSerialization(UdonSharp.UdonSharpBehaviour from) => Call("request_state", scripts.IndexOf(from));
        public static void SendNetwork(UdonSharp.UdonSharpBehaviour from, VRC.Udon.Common.Interfaces.NetworkEventTarget target, string name) =>
            Call("send", scripts.IndexOf(from), (int)target, name ?? "");

        static object[] Call(string name, params object[] a) => scene.Call(name, a);
        static float F(string name, params object[] a) => (float)Call(name, a)[0];
        static int I(string name, params object[] a) => (int)Call(name, a)[0];
        static double M(string name, params object[] a) => (double)Call("math_" + name, a)[0];
        static Vector3 V(string name, params object[] a) { var r = Call(name, a); return new Vector3((float)r[0], (float)r[1], (float)r[2]); }
        static Quaternion Q(string name, params object[] a) { var r = Call(name, a); return new Quaternion((float)r[0], (float)r[1], (float)r[2], (float)r[3]); }

        public static float TimeDelta() => F("time_delta");
        public static float TimeSinceLoad() => F("time_since_load");
        public static int Random() => I("random");
        public static Vector3 GetLocalPosition(Object h) => V("local_position", h.handle);
        public static void SetLocalPosition(Object h, Vector3 v) => Call("set_local_position", h.handle, v.x, v.y, v.z);
        public static Quaternion GetLocalRotation(Object h) => Q("local_rotation", h.handle);
        public static void SetLocalRotation(Object h, Quaternion q) => Call("set_local_rotation", h.handle, q.x, q.y, q.z, q.w);
        public static Vector3 GetLocalScale(Object h) => V("local_scale", h.handle);
        public static void SetLocalScale(Object h, Vector3 v) => Call("set_local_scale", h.handle, v.x, v.y, v.z);
        public static Vector3 GetPosition(Object h) => V("position", h.handle);
        public static void SetPosition(Object h, Vector3 v) => Call("set_position", h.handle, v.x, v.y, v.z);
        public static Quaternion GetRotation(Object h) => Q("rotation", h.handle);
        public static void SetRotation(Object h, Quaternion q) => Call("set_rotation", h.handle, q.x, q.y, q.z, q.w);
        public static Vector3 PointToWorld(Object h, Vector3 v) => V("point_to_world", h.handle, v.x, v.y, v.z);
        public static Vector3 PointToLocal(Object h, Vector3 v) => V("point_to_local", h.handle, v.x, v.y, v.z);
        public static Vector3 VectorToWorld(Object h, Vector3 v) => V("vector_to_world", h.handle, v.x, v.y, v.z);
        public static Vector3 VectorToLocal(Object h, Vector3 v) => V("vector_to_local", h.handle, v.x, v.y, v.z);
        public static Transform Parent(Object h) => (Transform)Get(I("parent", h.handle), typeof(Transform));
        public static bool Active(Object h) => I("active", h.handle) != 0;
        public static Action switched; // ManagedRun's: what follows a SetActive
        public static void SetActive(Object h, bool on)
        {
            Call("set_active", h.handle, on ? 1 : 0);
            switched?.Invoke();
        }
        public static bool ActiveInScene(Object h) => I("active_in_scene", h.handle) != 0;
        public static int Key(int code) => I("key", code);
        public static int Button(string name) => I("button", name);
        public static float Axis(string name) => F("axis", name);
        public static void Log(string text) => Call("log", text ?? "");
        public static double Sin(double x) => M("sin", x);
        public static double Cos(double x) => M("cos", x);
        public static double Tan(double x) => M("tan", x);
        public static double Asin(double x) => M("asin", x);
        public static double Acos(double x) => M("acos", x);
        public static double Atan(double x) => M("atan", x);
        public static double Atan2(double y, double x) => M("atan2", y, x);
        public static double Exp(double x) => M("exp", x);
        public static double Log_(double x) => M("log", x);
        public static double Log10(double x) => M("log10", x);
        public static double Pow(double x, double y) => M("pow", x, y);

        static int Id(Object o) => o == null ? 0 : o.handle;
        static T A<T>(string name, params object[] a) where T : Object => (T)Get(I(name, a), typeof(T));
        public static float GetNumber(Object h, int property) => F("get_number", h.handle, property);
        public static void SetNumber(Object h, int property, float v) => Call("set_number", h.handle, property, v);
        public static Vector3 GetVector(Object h, int property) => V("get_vector", h.handle, property);
        public static void SetVector(Object h, int property, Vector3 v) => Call("set_vector", h.handle, property, v.x, v.y, v.z);
        public static Material GetMaterial(Object h, int property) => A<Material>("get_asset", h.handle, property);
        public static Mesh GetMesh(Object h, int property) => A<Mesh>("get_asset", h.handle, property);
        public static AudioClip GetClip(Object h, int property) => A<AudioClip>("get_asset", h.handle, property);
        public static void SetAsset(Object h, int property, Object asset) => Call("set_asset", h.handle, property, Id(asset));
        public static string GetText(Object h, int property) => scene.Text(h.handle, property);
        public static void SetText(Object h, int property, string text) => Call("set_text", h.handle, property, text ?? "");
        public static int NameId(string name) => I("name_id", name ?? "");
        public static float GetMaterialNumber(Object m, int name) => F("material_number", m.handle, name);
        public static void SetMaterialNumber(Object m, int name, float v) => Call("set_material_number", m.handle, name, v);
        public static Vector4 GetMaterialVector(Object m, int name)
        {
            var r = Call("material_vector", m.handle, name);
            return new Vector4((float)r[0], (float)r[1], (float)r[2], (float)r[3]);
        }
        public static Color GetMaterialColor(Object m, int name) => GetMaterialVector(m, name);
        public static void SetMaterialVector(Object m, int name, Vector4 v) => Call("set_material_vector", m.handle, name, v.x, v.y, v.z, v.w);
        public static void SetMaterialColor(Object m, int name, Color v) => SetMaterialVector(m, name, v);
        public static Texture GetMaterialTexture(Object m, int name) => A<Texture>("material_asset", m.handle, name);
        public static void SetMaterialAsset(Object m, int name, Object asset) => Call("set_material_asset", m.handle, name, Id(asset));
        public static void SetMaterialColumn(Object m, int name, int column, Vector4 v) => Call("set_material_matrix", m.handle, name, column, v.x, v.y, v.z, v.w);
        public static float GetBlendShape(Object h, int index) => F("blend_shape", h.handle, index);
        public static void SetBlendShape(Object h, int index, float v) => Call("set_blend_shape", h.handle, index, v);
        public static void Play(Object h) => Call("play", h.handle);
        public static void Stop(Object h) => Call("stop", h.handle);
        public static void PlayOneShot(Object h, Object clip, float volume) => Call("play_one_shot", h.handle, Id(clip), volume);
        public static void PlayAt(Object clip, Vector3 p, float volume) => Call("play_at", Id(clip), p.x, p.y, p.z, volume);
        public static void RenderProbe(Object h) => Call("render_probe", h.handle);
        public static void Drop(Object h) => Call("drop", h.handle);

        static readonly Dictionary<int, VRCPlayerApi> players = new Dictionary<int, VRCPlayerApi>();

        // One instance per number: scripts compare players by reference.
        public static VRCPlayerApi Player(int number)
        {
            if (number == 0) return null;
            if (!players.TryGetValue(number, out var p))
            {
                players[number] = p = (VRCPlayerApi)Activator.CreateInstance(typeof(VRCPlayerApi), true);
                p.number = number;
            }
            return p;
        }

        public static int Number(VRCPlayerApi p) => p.number;
        public static string GetPlayerName(VRCPlayerApi p) => scene.PlayerName(p.number);
        public static int PlayerCount() => I("player_count");
        public static VRCPlayerApi PlayerAt(int n) => Player(I("player_at", n));
        public static float PlayerNumber(VRCPlayerApi p, int what) => F("player_number", p.number, what);
        public static void SetPlayerNumber(VRCPlayerApi p, int what, float v) => Call("set_player_number", p.number, what, v);
        public static Vector3 PlayerPoint(VRCPlayerApi p, int place) => V("player_point", p.number, place);
        public static Quaternion PlayerTurn(VRCPlayerApi p, int place) => Q("player_turn", p.number, place);
        public static void Pulse(int hand, float seconds, float amplitude, float frequency) => Call("pulse", hand, seconds, amplitude, frequency);
        public static VRCPlayerApi Owner(Object h) => Player(I("owner", Id(h)));
        public static void SetOwner(Object h, VRCPlayerApi p) => Call("set_owner", Id(h), p == null ? 0 : p.number);
    }
}
