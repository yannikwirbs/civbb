// The components of the engine, its assets and what a script does with them (ADR 0291), as Engine.cs written from the
// public documentation.
namespace Civbb.Library
{
    // The numbers of the properties of ADR 0291.
    static class Property
    {
        public const int RendererEnabled = 0, ColliderEnabled = 1, IsTrigger = 2, IsKinematic = 3;
        public const int Volume = 4, Pitch = 5, Loop = 6;
        public const int Mode = 7, RefreshMode = 8, TimeSlicingMode = 9, Radius = 10;
        public const int Velocity = 11, AngularVelocity = 12, Center = 13, Size = 14;
        public const int SharedMaterial = 15, SharedMesh = 16, Clip = 17, Text = 18;
        public const int Pickupable = 19, DisallowTheft = 20, InteractionText = 21, UseText = 22, Holder = 23, Hand = 24;
    }
}

namespace UnityEngine
{
    using Civbb.Library;

    // Its handle is the object's; the mask has the kinds GetComponent looks for.
    [Kinds(0b11)]
    public class Renderer : Component
    {
        public bool enabled
        {
            get => Host.GetNumber(this, Property.RendererEnabled) != 0f;
            set => Host.SetNumber(this, Property.RendererEnabled, value ? 1f : 0f);
        }
        public Material sharedMaterial { get => Host.GetMaterial(this, Property.SharedMaterial); set => Host.SetAsset(this, Property.SharedMaterial, value); }
    }

    [Kinds(0b1)]
    public sealed class MeshRenderer : Renderer { }

    [Kinds(0b10)]
    public sealed class SkinnedMeshRenderer : Renderer
    {
        public void SetBlendShapeWeight(int index, float value) => Host.SetBlendShape(this, index, value);
        public float GetBlendShapeWeight(int index) => Host.GetBlendShape(this, index);
    }

    [Kinds(0b100)]
    public sealed class MeshFilter : Component
    {
        public Mesh sharedMesh { get => Host.GetMesh(this, Property.SharedMesh); set => Host.SetAsset(this, Property.SharedMesh, value); }
    }

    [Kinds(0b1111000)]
    public class Collider : Component
    {
        public bool enabled
        {
            get => Host.GetNumber(this, Property.ColliderEnabled) != 0f;
            set => Host.SetNumber(this, Property.ColliderEnabled, value ? 1f : 0f);
        }
        public bool isTrigger
        {
            get => Host.GetNumber(this, Property.IsTrigger) != 0f;
            set => Host.SetNumber(this, Property.IsTrigger, value ? 1f : 0f);
        }
    }

    [Kinds(0b1000)]
    public sealed class BoxCollider : Collider
    {
        public Vector3 center { get => Host.GetVector(this, Property.Center); set => Host.SetVector(this, Property.Center, value); }
        public Vector3 size { get => Host.GetVector(this, Property.Size); set => Host.SetVector(this, Property.Size, value); }
    }

    [Kinds(0b10000)]
    public sealed class SphereCollider : Collider
    {
        public float radius { get => Host.GetNumber(this, Property.Radius); set => Host.SetNumber(this, Property.Radius, value); }
    }

    [Kinds(0b100000)]
    public sealed class CapsuleCollider : Collider { }

    [Kinds(0b1000000)]
    public sealed class MeshCollider : Collider { }

    [Kinds(0b10000000)]
    public sealed class Rigidbody : Component
    {
        public bool isKinematic
        {
            get => Host.GetNumber(this, Property.IsKinematic) != 0f;
            set => Host.SetNumber(this, Property.IsKinematic, value ? 1f : 0f);
        }
        public Vector3 velocity { get => Host.GetVector(this, Property.Velocity); set => Host.SetVector(this, Property.Velocity, value); }
        public Vector3 angularVelocity { get => Host.GetVector(this, Property.AngularVelocity); set => Host.SetVector(this, Property.AngularVelocity, value); }
    }

    [Kinds(0b100000000)]
    public sealed class AudioSource : Component
    {
        public float volume { get => Host.GetNumber(this, Property.Volume); set => Host.SetNumber(this, Property.Volume, value); }
        public float pitch { get => Host.GetNumber(this, Property.Pitch); set => Host.SetNumber(this, Property.Pitch, value); }
        public bool loop
        {
            get => Host.GetNumber(this, Property.Loop) != 0f;
            set => Host.SetNumber(this, Property.Loop, value ? 1f : 0f);
        }
        public AudioClip clip { get => Host.GetClip(this, Property.Clip); set => Host.SetAsset(this, Property.Clip, value); }
        public void Play() => Host.Play(this);
        public void Stop() => Host.Stop(this);
        public void PlayOneShot(AudioClip clip) => Host.PlayOneShot(this, clip, 1f);
        public void PlayOneShot(AudioClip clip, float volumeScale) => Host.PlayOneShot(this, clip, volumeScale);
        public static void PlayClipAtPoint(AudioClip clip, Vector3 position) => Host.PlayAt(clip, position, 1f);
        public static void PlayClipAtPoint(AudioClip clip, Vector3 position, float volume) => Host.PlayAt(clip, position, volume);
    }

    [Kinds(0b1000000000)]
    public sealed class ReflectionProbe : Component
    {
        public Rendering.ReflectionProbeMode mode
        {
            get => (Rendering.ReflectionProbeMode)(int)Host.GetNumber(this, Property.Mode);
            set => Host.SetNumber(this, Property.Mode, (float)value);
        }
        public Rendering.ReflectionProbeRefreshMode refreshMode
        {
            get => (Rendering.ReflectionProbeRefreshMode)(int)Host.GetNumber(this, Property.RefreshMode);
            set => Host.SetNumber(this, Property.RefreshMode, (float)value);
        }
        public Rendering.ReflectionProbeTimeSlicingMode timeSlicingMode
        {
            get => (Rendering.ReflectionProbeTimeSlicingMode)(int)Host.GetNumber(this, Property.TimeSlicingMode);
            set => Host.SetNumber(this, Property.TimeSlicingMode, (float)value);
        }
        // Unity gives the render's number back; here there is none.
        public void RenderProbe() => Host.RenderProbe(this);
    }

    // Assets: what the world has, numbered apart from its objects.
    public sealed class Material : Object
    {
        public void SetColor(string name, Color value) => SetColor(Shader.PropertyToID(name), value);
        public void SetColor(int nameID, Color value) => Host.SetMaterialColor(this, nameID, value);
        public Color GetColor(string name) => GetColor(Shader.PropertyToID(name));
        public Color GetColor(int nameID) => Host.GetMaterialColor(this, nameID);
        public void SetVector(string name, Vector4 value) => SetVector(Shader.PropertyToID(name), value);
        public void SetVector(int nameID, Vector4 value) => Host.SetMaterialVector(this, nameID, value);
        public Vector4 GetVector(string name) => GetVector(Shader.PropertyToID(name));
        public Vector4 GetVector(int nameID) => Host.GetMaterialVector(this, nameID);
        public void SetFloat(string name, float value) => SetFloat(Shader.PropertyToID(name), value);
        public void SetFloat(int nameID, float value) => Host.SetMaterialNumber(this, nameID, value);
        public float GetFloat(string name) => GetFloat(Shader.PropertyToID(name));
        public float GetFloat(int nameID) => Host.GetMaterialNumber(this, nameID);
        public void SetInt(string name, int value) => SetFloat(Shader.PropertyToID(name), value);
        public void SetInt(int nameID, int value) => SetFloat(nameID, value);
        public int GetInt(string name) => (int)GetFloat(Shader.PropertyToID(name));
        public int GetInt(int nameID) => (int)GetFloat(nameID);
        public void SetInteger(string name, int value) => SetFloat(Shader.PropertyToID(name), value);
        public void SetInteger(int nameID, int value) => SetFloat(nameID, value);
        public int GetInteger(string name) => (int)GetFloat(Shader.PropertyToID(name));
        public int GetInteger(int nameID) => (int)GetFloat(nameID);
        public void SetTexture(string name, Texture value) => SetTexture(Shader.PropertyToID(name), value);
        public void SetTexture(int nameID, Texture value) => Host.SetMaterialAsset(this, nameID, value);
        public Texture GetTexture(string name) => GetTexture(Shader.PropertyToID(name));
        public Texture GetTexture(int nameID) => Host.GetMaterialTexture(this, nameID);
        public void SetMatrix(string name, Matrix4x4 value) => SetMatrix(Shader.PropertyToID(name), value);
        public void SetMatrix(int nameID, Matrix4x4 value)
        {
            Host.SetMaterialColumn(this, nameID, 0, new Vector4(value.m00, value.m10, value.m20, value.m30));
            Host.SetMaterialColumn(this, nameID, 1, new Vector4(value.m01, value.m11, value.m21, value.m31));
            Host.SetMaterialColumn(this, nameID, 2, new Vector4(value.m02, value.m12, value.m22, value.m32));
            Host.SetMaterialColumn(this, nameID, 3, new Vector4(value.m03, value.m13, value.m23, value.m33));
        }
    }

    public sealed class Mesh : Object { }
    public class Texture : Object { }
    public sealed class Texture2D : Texture { }
    public sealed class AudioClip : Object { }

    public sealed class Shader : Object
    {
        public static int PropertyToID(string name) => Host.NameId(name);
    }
}

// What a hand can take (ADR 0303). Who holds it is the host's to say.
namespace VRC.SDKBase
{
    using Civbb.Library;
    using UnityEngine;

    [Kinds(0b100000000000)]
    public class VRC_Pickup : Component
    {
        public enum PickupHand { None, Left, Right }

        public bool pickupable
        {
            get => Host.GetNumber(this, Property.Pickupable) != 0f;
            set => Host.SetNumber(this, Property.Pickupable, value ? 1f : 0f);
        }
        public bool DisallowTheft
        {
            get => Host.GetNumber(this, Property.DisallowTheft) != 0f;
            set => Host.SetNumber(this, Property.DisallowTheft, value ? 1f : 0f);
        }
        public string InteractionText { get => Host.GetText(this, Property.InteractionText); set => Host.SetText(this, Property.InteractionText, value); }
        public string UseText { get => Host.GetText(this, Property.UseText); set => Host.SetText(this, Property.UseText, value); }
        public bool IsHeld => Host.GetNumber(this, Property.Holder) != 0f;
        // Null if nobody holds it.
        public VRCPlayerApi currentPlayer => VRCPlayerApi.GetPlayerById((int)Host.GetNumber(this, Property.Holder));
        public PickupHand currentHand => (PickupHand)(int)Host.GetNumber(this, Property.Hand);

        public void Drop() => Host.Drop(this);

        // Only if that player holds it.
        public void Drop(VRCPlayerApi player)
        {
            if (player != null && Host.GetNumber(this, Property.Holder) == player.playerId) Host.Drop(this);
        }
    }
}

namespace VRC.SDK3.Components
{
    using Civbb.Library;

    [Kinds(0b100000000000)]
    public class VRCPickup : VRC.SDKBase.VRC_Pickup { }
}

namespace UnityEngine.UI
{
    using Civbb.Library;

    [Kinds(0b10000000000)]
    public sealed class Text : Component
    {
        public string text { get => Host.GetText(this, Property.Text); set => Host.SetText(this, Property.Text, value); }
    }
}

namespace UnityEngine.Rendering
{
    public enum ReflectionProbeMode { Baked, Realtime, Custom }
    public enum ReflectionProbeRefreshMode { OnAwake, EveryFrame, ViaScripting }
    public enum ReflectionProbeTimeSlicingMode { AllFacesAtOnce, IndividualFaces, NoTimeSlicing }
}
