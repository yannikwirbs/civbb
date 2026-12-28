using UdonSharp; using UnityEngine; using VRC.SDKBase; using VRC.Udon.Common.Interfaces;
[UdonBehaviourSyncMode(BehaviourSyncMode.Manual)]
public class Shared : UdonSharpBehaviour
{
    [UdonSynced] int turn;
    [UdonSynced] string text;
    [UdonSynced] Vector3[] balls;
    [UdonSynced, FieldChangeCallback(nameof(Score))] byte score;
    byte Score { get => score; set { score = value; Debug.Log("score " + value); } }
    public override void Interact()
    {
        Networking.SetOwner(Networking.LocalPlayer, gameObject);
        turn++; text = "turn " + turn; balls = new Vector3[] { new Vector3(1f, 2f, 3f), Vector3.up * turn }; Score = (byte)(turn * 2);
        RequestSerialization();
        SendCustomNetworkEvent(NetworkEventTarget.All, nameof(Ding));
        SendCustomNetworkEvent(NetworkEventTarget.Owner, "_Hidden");
    }
    public void Ding() { Debug.Log("ding " + turn); }
    public void _Hidden() { Debug.Log("hidden"); }
    public override void OnPreSerialization() { Debug.Log("saving"); }
    public override void OnDeserialization() { Debug.Log("got " + turn + " " + text + " " + balls.Length + " " + balls[1].y); }
    public override void OnOwnershipTransferred(VRCPlayerApi player) { Debug.Log("owner " + player.displayName); }
}
