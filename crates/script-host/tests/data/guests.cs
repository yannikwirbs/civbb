using UdonSharp; using UnityEngine; using VRC.SDKBase;
public class Guests : UdonSharpBehaviour
{
    public Guests other;
    void Start() { Debug.Log("start " + VRCPlayerApi.GetPlayerCount() + " " + Networking.LocalPlayer.displayName + " " + Networking.IsOwner(gameObject)); }
    public override void OnPlayerJoined(VRCPlayerApi player) { Debug.Log("joined " + player.displayName + " " + player.playerId + " " + player.isLocal + " " + player.isMaster); }
    public override void OnPlayerLeft(VRCPlayerApi player) { Debug.Log("left " + player.playerId + " " + Utilities.IsValid(player) + " owner " + Networking.GetOwner(gameObject).playerId); }
    public override void Interact()
    {
        Networking.SetOwner(Networking.LocalPlayer, gameObject);
        Networking.LocalPlayer.SetWalkSpeed(3f);
        Debug.Log("mine " + Networking.IsOwner(gameObject) + " " + Networking.LocalPlayer.GetTrackingData(VRCPlayerApi.TrackingDataType.Head).position.y);
    }
}
