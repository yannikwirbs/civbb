// A seat, as the world export reads it.
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Components.VRCStation")]
    [AddComponentMenu("")]
    public sealed class VRCStation : MonoBehaviour
    {
        public Transform stationEnterPlayerLocation;
        public Transform stationExitPlayerLocation;
        public bool seated = true;
    }
}
