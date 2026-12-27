// Switches locomotion off and on.
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Avatars.Components.VRCAnimatorLocomotionControl")]
    public sealed class VRCAnimatorLocomotionControl : StateMachineBehaviour
    {
        public bool disableLocomotion;
    }
}
