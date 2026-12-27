// A contact volume that drives a parameter.
using System.Collections.Generic;
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver")]
    [AddComponentMenu("")]
    public sealed class VRCContactReceiver : MonoBehaviour
    {
        public enum ShapeType { Sphere, Capsule, Box }

        public Transform rootTransform;
        public ShapeType shapeType;
        public float radius = 0.5f, height = 2;
        public Vector3 size = Vector3.one;
        public Vector3 position;
        public Quaternion rotation = Quaternion.identity;
        public List<string> collisionTags = new List<string>();
        public bool localOnly;

        public enum ReceiverType { Constant, OnEnter, Proximity }

        public string parameter;
        public ReceiverType receiverType;
        public bool allowSelf = true, allowOthers = true;
        public float minVelocity = 0.05f;
        public bool useFaceProximity;
    }
}
