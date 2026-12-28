// The imports of a module: what the host of a world provides (crates/script-host/api.txt).
using Civbb.Library;

namespace Civbb.Library
{
    sealed class ImportAttribute : System.Attribute
    {
        public ImportAttribute(string name) { }
    }
}

namespace UnityEngine
{
    static class Host
    {
        // No imports: a module needs no call for these, the compiler handles their callers itself.
        public static extern T Same<T>(Object o);
        public static extern T Find<T>(Object o);
        public static extern void Send(UdonSharp.UdonSharpBehaviour to, string name);
        [Import("time_delta")] public static extern float TimeDelta();
        [Import("time_since_load")] public static extern float TimeSinceLoad();
        [Import("random")] public static extern int Random();
        [Import("local_position")] public static extern Vector3 GetLocalPosition(Object h);
        [Import("set_local_position")] public static extern void SetLocalPosition(Object h, Vector3 v);
        [Import("local_rotation")] public static extern Quaternion GetLocalRotation(Object h);
        [Import("set_local_rotation")] public static extern void SetLocalRotation(Object h, Quaternion q);
        [Import("local_scale")] public static extern Vector3 GetLocalScale(Object h);
        [Import("set_local_scale")] public static extern void SetLocalScale(Object h, Vector3 v);
        [Import("position")] public static extern Vector3 GetPosition(Object h);
        [Import("set_position")] public static extern void SetPosition(Object h, Vector3 v);
        [Import("rotation")] public static extern Quaternion GetRotation(Object h);
        [Import("set_rotation")] public static extern void SetRotation(Object h, Quaternion q);
        [Import("point_to_world")] public static extern Vector3 PointToWorld(Object h, Vector3 v);
        [Import("point_to_local")] public static extern Vector3 PointToLocal(Object h, Vector3 v);
        [Import("vector_to_world")] public static extern Vector3 VectorToWorld(Object h, Vector3 v);
        [Import("vector_to_local")] public static extern Vector3 VectorToLocal(Object h, Vector3 v);
        [Import("parent")] public static extern Transform Parent(Object h);
        [Import("active")] public static extern bool Active(Object h);
        [Import("set_active")] public static extern void SetActive(Object h, bool on);
        [Import("active_in_scene")] public static extern bool ActiveInScene(Object h);
        [Import("key")] public static extern int Key(int code);
        [Import("button")] public static extern int Button(string name);
        [Import("axis")] public static extern float Axis(string name);
        [Import("log")] public static extern void Log(string text);
        [Import("math_sin")] public static extern double Sin(double x);
        [Import("math_cos")] public static extern double Cos(double x);
        [Import("math_tan")] public static extern double Tan(double x);
        [Import("math_asin")] public static extern double Asin(double x);
        [Import("math_acos")] public static extern double Acos(double x);
        [Import("math_atan")] public static extern double Atan(double x);
        [Import("math_atan2")] public static extern double Atan2(double y, double x);
        [Import("math_exp")] public static extern double Exp(double x);
        [Import("math_log")] public static extern double Log_(double x);
        [Import("math_log10")] public static extern double Log10(double x);
        [Import("math_pow")] public static extern double Pow(double x, double y);
    }
}
