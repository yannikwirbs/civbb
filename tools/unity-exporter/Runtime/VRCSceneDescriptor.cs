// Where players start, as the world export reads it.
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Components.VRCSceneDescriptor")]
    [AddComponentMenu("")]
    public sealed class VRCSceneDescriptor : MonoBehaviour
    {
        public Transform[] spawns = new Transform[0];
    }
}
