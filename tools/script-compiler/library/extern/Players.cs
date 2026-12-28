// Who plays and who owns what (ADR 0295): a VRCPlayerApi is its number, as an engine object is its handle.
namespace Civbb.Library
{
    // The numbers of a player and the places on one, of ADR 0295.
    static class Of
    {
        public const int Valid = 0, Local = 1, Master = 2, InVR = 3;
        public const int WalkSpeed = 4, RunSpeed = 5, StrafeSpeed = 6, JumpImpulse = 7, GravityStrength = 8;
        public const int Player = 0, Tracking = 1, Bones = 16;
    }
}

namespace UnityEngine
{
    public enum HumanBodyBones
    {
        Hips, LeftUpperLeg, RightUpperLeg, LeftLowerLeg, RightLowerLeg, LeftFoot, RightFoot, Spine, Chest, Neck, Head,
        LeftShoulder, RightShoulder, LeftUpperArm, RightUpperArm, LeftLowerArm, RightLowerArm, LeftHand, RightHand,
        LeftToes, RightToes, LeftEye, RightEye, Jaw,
        LeftThumbProximal, LeftThumbIntermediate, LeftThumbDistal, LeftIndexProximal, LeftIndexIntermediate, LeftIndexDistal,
        LeftMiddleProximal, LeftMiddleIntermediate, LeftMiddleDistal, LeftRingProximal, LeftRingIntermediate, LeftRingDistal,
        LeftLittleProximal, LeftLittleIntermediate, LeftLittleDistal,
        RightThumbProximal, RightThumbIntermediate, RightThumbDistal, RightIndexProximal, RightIndexIntermediate, RightIndexDistal,
        RightMiddleProximal, RightMiddleIntermediate, RightMiddleDistal, RightRingProximal, RightRingIntermediate, RightRingDistal,
        RightLittleProximal, RightLittleIntermediate, RightLittleDistal, UpperChest, LastBone
    }
}

namespace VRC.SDKBase
{
    using Civbb.Library;
    using UnityEngine;

    public sealed class VRCPlayerApi
    {
        // For .NET only: in a module the reference is the number.
        internal int number;
        VRCPlayerApi() { }

        public enum TrackingDataType { Head, LeftHand, RightHand, Origin }

        public struct TrackingData
        {
            public Vector3 position;
            public Quaternion rotation;
        }

        public int playerId => Host.Number(this);
        public string displayName => Host.GetPlayerName(this);
        public bool isLocal => Host.PlayerNumber(this, Of.Local) != 0f;
        public bool isMaster => Host.PlayerNumber(this, Of.Master) != 0f;
        public bool IsValid() => Host.PlayerNumber(this, Of.Valid) != 0f;
        public bool IsUserInVR() => Host.PlayerNumber(this, Of.InVR) != 0f;
        public bool IsOwner(GameObject obj) => Networking.IsOwner(this, obj);

        public Vector3 GetPosition() => Host.PlayerPoint(this, Of.Player);
        public Quaternion GetRotation() => Host.PlayerTurn(this, Of.Player);
        public Vector3 GetBonePosition(HumanBodyBones bone) => Host.PlayerPoint(this, Of.Bones + (int)bone);
        public Quaternion GetBoneRotation(HumanBodyBones bone) => Host.PlayerTurn(this, Of.Bones + (int)bone);

        public TrackingData GetTrackingData(TrackingDataType type)
        {
            TrackingData d = new TrackingData();
            d.position = Host.PlayerPoint(this, Of.Tracking + (int)type);
            d.rotation = Host.PlayerTurn(this, Of.Tracking + (int)type);
            return d;
        }

        public float GetWalkSpeed() => Host.PlayerNumber(this, Of.WalkSpeed);
        public float GetRunSpeed() => Host.PlayerNumber(this, Of.RunSpeed);
        public float GetStrafeSpeed() => Host.PlayerNumber(this, Of.StrafeSpeed);
        public float GetJumpImpulse() => Host.PlayerNumber(this, Of.JumpImpulse);
        public float GetGravityStrength() => Host.PlayerNumber(this, Of.GravityStrength);
        public void SetWalkSpeed(float speed = 2f) => Host.SetPlayerNumber(this, Of.WalkSpeed, speed);
        public void SetRunSpeed(float speed = 4f) => Host.SetPlayerNumber(this, Of.RunSpeed, speed);
        public void SetStrafeSpeed(float speed = 2f) => Host.SetPlayerNumber(this, Of.StrafeSpeed, speed);
        public void SetJumpImpulse(float impulse = 3f) => Host.SetPlayerNumber(this, Of.JumpImpulse, impulse);
        public void SetGravityStrength(float strength = 1f) => Host.SetPlayerNumber(this, Of.GravityStrength, strength);

        public void PlayHapticEventInHand(VRC_Pickup.PickupHand hand, float duration, float amplitude, float frequency) =>
            Host.Pulse((int)hand, duration, amplitude, frequency);

        public static int GetPlayerCount() => Host.PlayerCount();

        // Null if nobody has that number.
        public static VRCPlayerApi GetPlayerById(int playerId)
        {
            for (int n = 0; ; n++)
            {
                VRCPlayerApi p = Host.PlayerAt(n);
                if (p == null || p.playerId == playerId) return p;
            }
        }

        // In the order of their numbers; entries past the count stay.
        public static VRCPlayerApi[] GetPlayers(VRCPlayerApi[] players)
        {
            for (int n = 0; n < players.Length; n++)
            {
                VRCPlayerApi p = Host.PlayerAt(n);
                if (p == null) break;
                players[n] = p;
            }
            return players;
        }
    }

    public static class Networking
    {
        public static VRCPlayerApi LocalPlayer
        {
            get
            {
                for (int n = 0; ; n++)
                {
                    VRCPlayerApi p = Host.PlayerAt(n);
                    if (p == null || p.isLocal) return p;
                }
            }
        }

        public static bool IsMaster
        {
            get
            {
                VRCPlayerApi p = LocalPlayer;
                return p != null && p.isMaster;
            }
        }

        public static bool IsOwner(GameObject obj) => IsOwner(LocalPlayer, obj);
        public static bool IsOwner(VRCPlayerApi player, GameObject obj) => player != null && GetOwner(obj) == player;
        public static VRCPlayerApi GetOwner(GameObject obj) => Host.Owner(obj);
        public static void SetOwner(VRCPlayerApi player, GameObject obj) => Host.SetOwner(obj, player);
    }

    public static class Utilities
    {
        public static bool IsValid(VRCPlayerApi player) => player != null && player.IsValid();
        public static bool IsValid(Object obj) => obj != null;
        public static bool IsValid(UdonSharp.UdonSharpBehaviour obj) => obj != null;
    }

    public static class VRC_Pickup
    {
        public enum PickupHand { None, Left, Right }
    }
}
