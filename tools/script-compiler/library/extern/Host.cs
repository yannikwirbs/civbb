// The imports of a module: what the host of a world provides (crates/script-host/api.txt).
using Civbb.Library;
using VRC.SDKBase;

namespace Civbb.Library
{
    sealed class ImportAttribute : System.Attribute
    {
        public ImportAttribute(string name) { }
    }

    // On an engine's component class: the kinds (ADR 0291) GetComponent looks for.
    sealed class KindsAttribute : System.Attribute
    {
        public KindsAttribute(int mask) { }
    }
}

namespace UnityEngine
{
    static class Host
    {
        // No imports: a module needs no call for these, the compiler handles their callers itself.
        public static extern T Same<T>(Object o);
        public static extern T Find<T>(Object o);
        public static extern Component FindType(Object o, System.Type type);
        public static extern void Send(UdonSharp.UdonSharpBehaviour to, string name);
        public static extern void Delay(UdonSharp.UdonSharpBehaviour to, string name, float seconds);
        public static extern void DelayFrames(UdonSharp.UdonSharpBehaviour to, string name, int frames);
        public static extern void RequestSerialization(UdonSharp.UdonSharpBehaviour from);
        public static extern void SendNetwork(UdonSharp.UdonSharpBehaviour from, VRC.Udon.Common.Interfaces.NetworkEventTarget target, string name);
        public static extern string GetText(Object h, int property);
        public static extern string GetPlayerName(VRCPlayerApi p);
        public static extern int Number(VRCPlayerApi p);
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
        [Import("component")] public static extern int FindComponent(Object h, int kinds);
        [Import("asset_kind")] public static extern int AssetKind(Object h);
        [Import("get_number")] public static extern float GetNumber(Object h, int property);
        [Import("set_number")] public static extern void SetNumber(Object h, int property, float v);
        [Import("get_vector")] public static extern Vector3 GetVector(Object h, int property);
        [Import("set_vector")] public static extern void SetVector(Object h, int property, Vector3 v);
        [Import("get_asset")] public static extern Material GetMaterial(Object h, int property);
        [Import("get_asset")] public static extern Mesh GetMesh(Object h, int property);
        [Import("get_asset")] public static extern AudioClip GetClip(Object h, int property);
        [Import("set_asset")] public static extern void SetAsset(Object h, int property, Object asset);
        [Import("text_length")] public static extern int TextLength(int h, int property);
        [Import("get_text")] public static extern void ReadText(int h, int property, int address);
        [Import("set_text")] public static extern void SetText(Object h, int property, string text);
        [Import("name_id")] public static extern int NameId(string name);
        [Import("material_number")] public static extern float GetMaterialNumber(Object m, int name);
        [Import("set_material_number")] public static extern void SetMaterialNumber(Object m, int name, float v);
        [Import("material_vector")] public static extern Color GetMaterialColor(Object m, int name);
        [Import("set_material_vector")] public static extern void SetMaterialColor(Object m, int name, Color v);
        [Import("material_vector")] public static extern Vector4 GetMaterialVector(Object m, int name);
        [Import("set_material_vector")] public static extern void SetMaterialVector(Object m, int name, Vector4 v);
        [Import("material_asset")] public static extern Texture GetMaterialTexture(Object m, int name);
        [Import("set_material_asset")] public static extern void SetMaterialAsset(Object m, int name, Object asset);
        [Import("set_material_matrix")] public static extern void SetMaterialColumn(Object m, int name, int column, Vector4 v);
        [Import("blend_shape")] public static extern float GetBlendShape(Object h, int index);
        [Import("set_blend_shape")] public static extern void SetBlendShape(Object h, int index, float v);
        [Import("play")] public static extern void Play(Object h);
        [Import("stop")] public static extern void Stop(Object h);
        [Import("play_one_shot")] public static extern void PlayOneShot(Object h, Object clip, float volume);
        [Import("play_at")] public static extern void PlayAt(Object clip, Vector3 position, float volume);
        [Import("render_probe")] public static extern void RenderProbe(Object h);
        [Import("drop")] public static extern void Drop(Object h);
        [Import("player_count")] public static extern int PlayerCount();
        [Import("player_at")] public static extern VRCPlayerApi PlayerAt(int n);
        [Import("player_number")] public static extern float PlayerNumber(VRCPlayerApi p, int what);
        [Import("set_player_number")] public static extern void SetPlayerNumber(VRCPlayerApi p, int what, float v);
        [Import("player_name_length")] public static extern int PlayerNameLength(int p);
        [Import("player_name")] public static extern void ReadPlayerName(int p, int address);
        [Import("player_point")] public static extern Vector3 PlayerPoint(VRCPlayerApi p, int place);
        [Import("player_turn")] public static extern Quaternion PlayerTurn(VRCPlayerApi p, int place);
        [Import("pulse")] public static extern void Pulse(int hand, float seconds, float amplitude, float frequency);
        [Import("owner")] public static extern VRCPlayerApi Owner(Object h);
        [Import("set_owner")] public static extern void SetOwner(Object h, VRCPlayerApi p);
        [Import("state")] public static extern void State(int address, int length);
        [Import("read_state")] public static extern void ReadState(int address);
        [Import("request_state")] public static extern void RequestState(int script);
        [Import("send")] public static extern void Network(int script, int target, string name);
    }
}
