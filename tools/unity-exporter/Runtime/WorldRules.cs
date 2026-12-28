// What visitors of an exported world may do (ADR 0288): a VRChat scene has nothing that says it.
using UnityEngine;

namespace Civbb.Exporter
{
    [AddComponentMenu("CIVBB/World rules")]
    [DisallowMultipleComponent]
    public sealed class WorldRules : MonoBehaviour
    {
        [Tooltip("Visitors may fly.")]
        public bool flight;

        [Tooltip("Visitors' eye height is held between the two below.")]
        public bool limitEyeHeight;

        [Tooltip("Metres.")]
        public float minEyeHeight = 0.2f;

        [Tooltip("Metres.")]
        public float maxEyeHeight = 5f;
    }
}
