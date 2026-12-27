// VRChat's LookAt constraint, which is only counted as left out.
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Dynamics.Constraint.Components.VRCLookAtConstraint")]
    [AddComponentMenu("")]
    public sealed class VRCLookAtConstraint : MonoBehaviour
    {
    }
}
