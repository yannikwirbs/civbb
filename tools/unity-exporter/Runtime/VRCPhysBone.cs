// A chain of bones that moves by itself: forces, limits, collision.
using System;
using System.Collections.Generic;
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Dynamics.PhysBone.Components.VRCPhysBone")]
    [AddComponentMenu("")]
    public sealed class VRCPhysBone : MonoBehaviour
    {
        public enum Version { Version_1_0, Version_1_1 }
        public enum IntegrationType { Simplified, Advanced }
        public enum MultiChildType { Ignore, First, Average }
        public enum ImmobileType { AllMotion, World }
        public enum LimitType { None, Angle, Hinge, Polar }
        public enum AdvancedBool { False, True, Other }

        [Serializable]
        public struct PermissionFilter
        {
            public bool allowSelf, allowOthers;
        }

        public Version version;
        public IntegrationType integrationType;
        public Transform rootTransform;
        public List<Transform> ignoreTransforms = new List<Transform>();
        public Vector3 endpointPosition;
        public MultiChildType multiChildType;
        public float pull = 0.2f, spring = 0.2f, stiffness = 0.2f, gravity, gravityFalloff, immobile, radius;
        public AnimationCurve pullCurve, springCurve, stiffnessCurve, gravityCurve, gravityFalloffCurve, immobileCurve, radiusCurve;
        public ImmobileType immobileType;
        public AdvancedBool allowCollision = AdvancedBool.True;
        public PermissionFilter collisionFilter = new PermissionFilter { allowSelf = true, allowOthers = true };
        public List<MonoBehaviour> colliders = new List<MonoBehaviour>();
        public LimitType limitType;
        public float maxAngleX = 45, maxAngleZ = 45;
        public AnimationCurve maxAngleXCurve, maxAngleZCurve;
        public Vector3 limitRotation;
        public AdvancedBool allowGrabbing = AdvancedBool.True, allowPosing = AdvancedBool.True;
        public PermissionFilter grabFilter = new PermissionFilter { allowSelf = true, allowOthers = true };
        public PermissionFilter poseFilter = new PermissionFilter { allowSelf = true, allowOthers = true };
        public float maxStretch, maxSquish;
        public AnimationCurve maxStretchCurve, maxSquishCurve;
        public string parameter;
    }
}
