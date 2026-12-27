// Hands body parts to tracking or to animation.
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Avatars.Components.VRCAnimatorTrackingControl")]
    public sealed class VRCAnimatorTrackingControl : StateMachineBehaviour
    {
        public enum TrackingType { NoChange, Tracking, Animation }

        public TrackingType trackingHead, trackingLeftHand, trackingRightHand, trackingHip, trackingLeftFoot, trackingRightFoot;
        public TrackingType trackingLeftFingers, trackingRightFingers, trackingEyes, trackingMouth;
    }
}
