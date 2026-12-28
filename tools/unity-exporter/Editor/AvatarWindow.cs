// The window of Tools > CIVBB > Export avatar (ADR 0261): which avatar; the steps are `AvatarExport`'s.
using UnityEditor;
using UnityEngine;

namespace Civbb.Exporter
{
    public sealed class AvatarWindow : ExportWindow
    {
        [SerializeField] GameObject avatar;

        protected override string What => "avatar";

        [MenuItem("Tools/CIVBB/Export avatar")]
        static void Open()
        {
            var window = GetWindow<AvatarWindow>("CIVBB export");
            var selected = AvatarExport.Root(Selection.activeGameObject);
            if (selected != null && !window.Busy)
            {
                window.Choose(selected);
            }
        }

        void Choose(GameObject other)
        {
            if (other != avatar)
            {
                avatar = other;
                Clear();
            }
        }

        protected override void Fields()
        {
            var picked = (GameObject)EditorGUILayout.ObjectField("Avatar", avatar, typeof(GameObject), true);
            if (picked != avatar)
            {
                var root = AvatarExport.Root(picked);
                Choose(root != null ? root : picked);
            }
        }

        protected override string NotReady() => avatar == null ? "Choose your avatar."
            : AvatarExport.Root(avatar) == null ? "This is no avatar: it needs a humanoid Animator or a VRChat avatar descriptor."
            : null;

        protected override Written Write()
        {
            var target = AvatarExport.Root(avatar);
            if (target == null)
            {
                return null;
            }
            var (glb, _, dropped) = AvatarExport.Write(target);
            return new Written { name = target.name, glb = glb, dropped = dropped };
        }
    }
}
