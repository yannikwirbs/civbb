// The avatar descriptor: viewpoint, lip sync, eye look, playable layers, expressions and standard colliders.
using System;
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Avatars.Components.VRCAvatarDescriptor")]
    [AddComponentMenu("")]
    public sealed class VRCAvatarDescriptor : MonoBehaviour
    {
        public enum LipSyncStyle { Default, JawFlapBone, JawFlapBlendShape, VisemeBlendShape, VisemeParameterOnly }
        public enum EyelidType { None, Bones, Blendshapes }
        public enum AnimLayerType { Base, Deprecated0, Additive, Gesture, Action, FX, Sitting, TPose, IKPose }
        public enum ColliderState { Automatic, Custom, Disabled }

        [Serializable]
        public struct CustomAnimLayer
        {
            public AnimLayerType type;
            public RuntimeAnimatorController animatorController;
            public AvatarMask mask;
            public bool isDefault;
        }

        [Serializable]
        public struct EyeRotations
        {
            public Quaternion left, right;
        }

        [Serializable]
        public struct CustomEyeLookSettings
        {
            public Transform leftEye, rightEye;
            public EyeRotations eyesLookingStraight, eyesLookingUp, eyesLookingDown, eyesLookingLeft, eyesLookingRight;
            public EyelidType eyelidType;
            public SkinnedMeshRenderer eyelidsSkinnedMesh;
            public int[] eyelidsBlendshapes;
        }

        [Serializable]
        public struct ColliderConfig
        {
            public ColliderState state;
            public Transform transform;
            public float radius, height;
            public Vector3 position;
            public Quaternion rotation;
        }

        public Vector3 ViewPosition;
        public LipSyncStyle lipSync;
        public SkinnedMeshRenderer VisemeSkinnedMesh;
        public string[] VisemeBlendShapes;
        public bool enableEyeLook;
        public CustomEyeLookSettings customEyeLookSettings;
        public bool customizeAnimationLayers;
        public CustomAnimLayer[] baseAnimationLayers = new CustomAnimLayer[0];
        public CustomAnimLayer[] specialAnimationLayers = new CustomAnimLayer[0];
        public bool customExpressions;
        public VRCExpressionsMenu expressionsMenu;
        public VRCExpressionParameters expressionParameters;
        public ColliderConfig collider_head, collider_torso, collider_handL, collider_handR, collider_footL, collider_footR;
        public ColliderConfig collider_fingerIndexL, collider_fingerMiddleL, collider_fingerRingL, collider_fingerLittleL;
        public ColliderConfig collider_fingerIndexR, collider_fingerMiddleR, collider_fingerRingR, collider_fingerLittleR;
    }
}
