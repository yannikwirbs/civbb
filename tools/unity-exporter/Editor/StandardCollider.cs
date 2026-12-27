// A standard collider sized from the humanoid's bones, for a descriptor that stores none, in a project without the SDK to
// compute it (#217, ADR 0259). Plain proportions fitted to stored values, not the SDK's rule.
using System;
using System.Linq;
using UnityEngine;

namespace Civbb.Exporter
{
    static class StandardCollider
    {
        /// The collider of the descriptor's `field` (`collider_<field>`): its bone, and its size and pose in that bone's
        /// space. A height of 0 is a sphere, else a capsule along local Y. `view`: the viewpoint in world space. Without a
        /// humanoid or the bones it needs, no bone.
        public static (Transform bone, float radius, float height, Vector3 position, Quaternion rotation) Size(Animator animator,
            string field, Vector3 view)
        {
            if (animator == null || !animator.isHuman)
            {
                return default;
            }
            Transform Bone(string name) => animator.GetBoneTransform((HumanBodyBones)Enum.Parse(typeof(HumanBodyBones), name));
            var side = field.EndsWith("L", StringComparison.Ordinal) ? "Left" : "Right";
            float shoulders = Vector3.Distance(Bone("LeftUpperArm").position, Bone("RightUpperArm").position);
            var up = Vector3.up;
            if (field == "head")
            {
                var head = Bone("Head");
                Transform left = Bone("LeftEye"), right = Bone("RightEye");
                float eyes = (left != null && right != null ? (left.position.y + right.position.y) / 2 : view.y) - head.position.y;
                return In(head, Mathf.Max(shoulders / 3, 0.8f * eyes), 0, head.position + up * eyes, up);
            }
            if (field == "torso")
            {
                var chest = Bone("Chest");
                var neck = Bone("Neck");
                Vector3 from = Bone("Hips").position, to = (neck != null ? neck : Bone("Head")).position;
                float length = Vector3.Distance(from, to);
                return In(chest != null ? chest : Bone("Spine"), Mathf.Min(shoulders / 2, length / 2), length, (from + to) / 2,
                    (to - from).normalized);
            }
            if (field.StartsWith("hand", StringComparison.Ordinal))
            {
                var hand = Bone(side + "Hand");
                var middle = Bone(side + "MiddleProximal");
                if (middle == null)
                {
                    var arm = Bone(side + "LowerArm").position;
                    return In(hand, Vector3.Distance(arm, hand.position) / 6, 0, hand.position + 0.2f * (hand.position - arm), up);
                }
                var along = middle.position - hand.position;
                var across = Vector3.Cross(along.normalized, up);
                var axis = across.magnitude > 1e-3f ? across.normalized : animator.transform.forward;
                float height = 0.95f * along.magnitude;
                return In(hand, height / 4, height, hand.position + 0.8f * along, axis);
            }
            if (field.StartsWith("foot", StringComparison.Ordinal))
            {
                var foot = Bone(side + "Foot");
                var toes = Bone(side + "Toes");
                var at = toes != null ? toes : foot.childCount == 1 ? foot.GetChild(0) : foot;
                return In(at, 0.19f * Vector3.Distance(Bone(side + "LowerLeg").position, foot.position), 0, at.position, up);
            }
            // `finger<name><L or R>`.
            var finger = side + field.Substring(6, field.Length - 7);
            var joints = new[] { "Proximal", "Intermediate", "Distal" }.Select(j => Bone(finger + j)).Where(t => t != null).ToArray();
            if (joints.Length < 2)
            {
                return default;
            }
            Transform tip = joints[joints.Length - 1];
            var last = tip.position - joints[joints.Length - 2].position;
            return In(tip, 2 * last.magnitude / 5, 2 * last.magnitude, tip.position, last.normalized);
        }

        /// World sizes and a world pose in a bone's space.
        static (Transform, float, float, Vector3, Quaternion) In(Transform bone, float radius, float height, Vector3 centre, Vector3 axis)
        {
            float scale = Mathf.Abs(bone.lossyScale.x);
            return (bone, radius / scale, height / scale, bone.InverseTransformPoint(centre),
                Quaternion.Inverse(bone.rotation) * Quaternion.FromToRotation(Vector3.up, axis));
        }
    }
}
