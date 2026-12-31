//! Stands for the SDK's pickup: its name and the four fields the export reads, with their defaults.
namespace VRC.SDKBase
{
    public class VRC_Pickup : UnityEngine.MonoBehaviour
    {
        public bool pickupable = true;
        public bool DisallowTheft;
        public string InteractionText = "";
        public string UseText = "";
    }
}
