// Things a hand can take (ADR 0303): found, read, written and let go of, while hands take them from outside.
using UnityEngine;
using VRC.SDK3.Components;
using VRC.SDKBase;
using UdonSharp;

public class Pickups : UdonSharpBehaviour
{
    public VRC_Pickup pickup;
    public VRCPickup sdk;
    public GameObject other;
    int frame;

    void Start()
    {
        Debug.Log("found " + (GetComponent<VRC_Pickup>() != null) + (GetComponent<VRCPickup>() != null)
            + (GetComponent(typeof(VRC_Pickup)) != null) + (GetComponent(typeof(VRCPickup)) != null));
        Debug.Log("none " + (other.GetComponent<VRC_Pickup>() == null) + (other.GetComponent<VRCPickup>() == null)
            + ((VRC_Pickup)other.GetComponent(typeof(VRC_Pickup)) == null) + (other.GetComponent(typeof(VRCPickup)) as VRCPickup == null));
        VRC_Pickup found = (VRC_Pickup)GetComponent(typeof(VRC_Pickup));
        Debug.Log("same " + (found == pickup) + (GetComponent<VRCPickup>() == sdk));
        Debug.Log("defaults " + pickup.pickupable + pickup.DisallowTheft + "[" + pickup.InteractionText + pickup.UseText + "]");
        pickup.pickupable = false;
        pickup.DisallowTheft = true;
        pickup.InteractionText = "Take";
        pickup.UseText = "Shoot";
        Debug.Log("written " + sdk.pickupable + sdk.DisallowTheft + sdk.InteractionText + sdk.UseText);
        sdk.pickupable = true;
        sdk.DisallowTheft = false;
        sdk.InteractionText = "Lift";
        sdk.UseText = "Break";
        Debug.Log("written " + pickup.pickupable + pickup.DisallowTheft + pickup.InteractionText + pickup.UseText);
    }

    void Say(string when, VRC_Pickup p)
    {
        VRCPlayerApi who = p.currentPlayer;
        VRC_Pickup.PickupHand hand = p.currentHand;
        Debug.Log(when + " " + p.IsHeld + " " + (who == null ? "nobody" : "" + who.playerId) + " " + (int)hand
            + (hand == VRC_Pickup.PickupHand.None) + (hand == VRC_Pickup.PickupHand.Left) + (hand == VRC_Pickup.PickupHand.Right));
    }

    void Update()
    {
        frame++;
        Say("update " + frame, pickup);
        Say("sdk", sdk);
        // The local player holds it in one frame, player 2 in another, player 3 never.
        pickup.Drop(Networking.LocalPlayer);
        sdk.Drop(VRCPlayerApi.GetPlayerById(2));
        pickup.Drop(VRCPlayerApi.GetPlayerById(3));
    }

    public override void OnPickup() { Say("taken", pickup); }
    public override void OnDrop() { Say("dropped", sdk); }
    public override void OnPickupUseDown() { pickup.Drop(); sdk.Drop(); }
    public override void OnPickupUseUp() { Debug.Log("released " + pickup.IsHeld); }
}
