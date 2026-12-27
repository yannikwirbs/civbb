// Blends the weight of a whole playable layer.
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Avatars.Components.VRCPlayableLayerControl")]
    public sealed class VRCPlayableLayerControl : StateMachineBehaviour
    {
        public enum BlendableLayer { Action, FX, Gesture, Additive }

        public BlendableLayer layer;
        public float goalWeight, blendDuration;
    }
}
