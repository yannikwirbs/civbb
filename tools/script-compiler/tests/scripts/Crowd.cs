// Players: who plays, who owns, where they are, and hearing who joins and leaves (ADR 0295).
using UnityEngine;
using UdonSharp;
using VRC.SDKBase;
using VRC.SDK3.Components;

public struct Seat { public VRCPlayerApi who; public int n; }

public class Crowd : UdonSharpBehaviour
{
    public GameObject watched, asleep, owned;
    public VRCPlayerApi[] shown; // not the inspector's: stays null
    public VRCPlayerApi favourite;
    VRCPlayerApi local, none;
    VRCPlayerApi[] players = new VRCPlayerApi[3];
    Seat seat;
    int joined;

    void Start()
    {
        local = Networking.LocalPlayer;
        Debug.Log("start " + (shown == null) + (favourite == null) + " " + local.displayName + " " + local.playerId + local.isLocal + local.isMaster);
        watched.SetActive(false);
        asleep.SetActive(false);
        Debug.Log("none " + (none == null) + (none == local) + (none != local) + Utilities.IsValid(none) + Utilities.IsValid(local));
        Debug.Log("objects " + Utilities.IsValid(watched) + Utilities.IsValid((GameObject)null));
        VRCPlayerApi nobody = VRCPlayerApi.GetPlayerById(99);
        Debug.Log("nobody " + (nobody == null) + (VRCPlayerApi.GetPlayerById(1) == local));
        object boxed = local;
        VRCPlayerApi back = (VRCPlayerApi)boxed;
        object empty = none;
        Debug.Log("boxed " + (back == local) + (empty == null));
        Debug.Log(boxed);
        VRCPlayerApi either = none ?? local;
        Debug.Log("either " + (either == local));
    }

    public override void OnPlayerJoined(VRCPlayerApi player)
    {
        joined++;
        Debug.Log("joined " + player.playerId + " " + player.displayName + " " + player.displayName.Length + player.isLocal + player.isMaster + player.IsUserInVR() + player.IsValid());
        if (joined == 2) watched.SetActive(true);
        favourite = player;
        seat.who = player;
        seat.n = joined;
    }

    public override void OnPlayerLeft(VRCPlayerApi player)
    {
        Debug.Log("left " + player.playerId + player.IsValid() + Utilities.IsValid(player) + " '" + player.displayName + "' " + (player == favourite));
        Debug.Log("owner now " + Networking.GetOwner(owned).playerId);
    }

    void Update()
    {
        Debug.Log("count " + VRCPlayerApi.GetPlayerCount() + " " + Networking.IsMaster);
        VRCPlayerApi[] got = VRCPlayerApi.GetPlayers(players);
        foreach (VRCPlayerApi p in got)
        {
            if (p == null) { Debug.Log("free"); continue; }
            Debug.Log("here " + p.playerId + " " + p.IsValid() + (p == local));
        }
        if (seat.who != null && seat.who.IsValid()) Debug.Log("seat " + seat.who.displayName + seat.n);
        if (favourite == null) return;

        transform.position = favourite.GetPosition();
        transform.rotation = favourite.GetRotation();
        transform.position += favourite.GetBonePosition(HumanBodyBones.RightHand) + local.GetBonePosition(HumanBodyBones.LastBone);
        transform.rotation = favourite.GetBoneRotation(HumanBodyBones.Head);
        VRCPlayerApi.TrackingData d = local.GetTrackingData(VRCPlayerApi.TrackingDataType.RightHand);
        transform.localPosition = d.position;
        transform.localRotation = d.rotation;
        transform.position = local.GetTrackingData(VRCPlayerApi.TrackingDataType.Origin).position;

        Debug.Log("own " + Networking.IsOwner(owned) + Networking.IsOwner(favourite, owned) + favourite.IsOwner(owned)
            + Networking.IsOwner(none, owned) + Networking.GetOwner(owned).playerId);
        if (joined == 2) Networking.SetOwner(favourite, owned);

        local.SetWalkSpeed(local.GetWalkSpeed() + 1f);
        local.SetRunSpeed();
        local.SetStrafeSpeed(joined);
        local.SetJumpImpulse();
        local.SetGravityStrength(0.5f);
        favourite.SetWalkSpeed(9f);
        Debug.Log("speeds " + local.GetWalkSpeed() + " " + local.GetRunSpeed() + " " + local.GetStrafeSpeed() + " "
            + local.GetJumpImpulse() + " " + local.GetGravityStrength() + " " + favourite.GetWalkSpeed());
        local.PlayHapticEventInHand(VRC_Pickup.PickupHand.Right, 0.1f, 0.5f, 100f);
        local.PlayHapticEventInHand(VRC_Pickup.PickupHand.Left, 0.2f, 1f, 50f);
    }
}

// Hears of players only while its object is active, and starts first.
public class Watcher : UdonSharpBehaviour
{
    int heard;
    bool started;

    void Start() { started = true; Debug.Log("watcher starts"); }

    public override void OnPlayerJoined(VRCPlayerApi player)
    {
        Debug.Log("watcher " + gameObject.activeSelf + started + " joined " + player.playerId + " " + ++heard);
    }

    public override void OnPlayerLeft(VRCPlayerApi player) => Debug.Log("watcher left " + player.playerId);
}

public class Base : UdonSharpBehaviour
{
    public override void OnPlayerJoined(VRCPlayerApi player) { Debug.Log("base " + player.playerId); }
}

// The most derived method only; one without a player is no message.
public class Derived : Base
{
    public override void OnPlayerJoined(VRCPlayerApi player) { base.OnPlayerJoined(player); Debug.Log("derived"); }
    public void OnPlayerLeft() { Debug.Log("never"); }
}
