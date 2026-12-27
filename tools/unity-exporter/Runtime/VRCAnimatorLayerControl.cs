// Blends the weight of one layer of a playable layer.
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Avatars.Components.VRCAnimatorLayerControl")]
    public sealed class VRCAnimatorLayerControl : StateMachineBehaviour
    {
        public enum BlendableLayer { Action, FX, Gesture, Additive }

        public BlendableLayer playable;
        public int layer;
        public float goalWeight, blendDuration;
    }
}
