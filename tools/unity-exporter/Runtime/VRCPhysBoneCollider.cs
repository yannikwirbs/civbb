// A shape that pushes PhysBones.
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Dynamics.PhysBone.Components.VRCPhysBoneCollider")]
    [AddComponentMenu("")]
    public sealed class VRCPhysBoneCollider : MonoBehaviour
    {
        public enum ShapeType { Sphere, Capsule, Plane }

        public Transform rootTransform;
        public ShapeType shapeType;
        public bool insideBounds;
        public float radius = 0.5f, height = 2;
        public Vector3 position;
        public Quaternion rotation = Quaternion.identity;
        public VRCPhysBone.AdvancedBool globalCollision = VRCPhysBone.AdvancedBool.False;
        public bool globalCollisionAllowSelf = true, globalCollisionAllowOthers = true;
        public int globalCollisionFlags;
    }
}
