// UnityEngine.Host for scripts that .NET runs: the same members as library/extern/Host.cs, answered by the tests' scene.
using System;
using System.Collections.Generic;
using Scene = Civbb.ScriptCompiler.Tests.Scene;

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
            foreach (var s in scripts) if (s.handle == o.handle && s is T t) return t;
            return default;
        }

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
        public static void SetActive(Object h, bool on) => Call("set_active", h.handle, on ? 1 : 0);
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
    }
}
