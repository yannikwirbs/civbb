// The window of Tools > CIVBB > Export world (ADR 0288): the open scene; the steps are `WorldExport`'s.
using UnityEditor;
using UnityEngine.SceneManagement;

namespace Civbb.Exporter
{
    public sealed class WorldWindow : ExportWindow
    {
        /// The scene the shown results are of.
        string scene;

        protected override string What => "world";

        [MenuItem("Tools/CIVBB/Export world")]
        static void Open() => GetWindow<WorldWindow>("CIVBB world export");

        void OnHierarchyChange() => Repaint();

        protected override void Fields()
        {
            var active = SceneManager.GetActiveScene();
            if (active.path != scene && !Busy)
            {
                scene = active.path;
                Clear();
            }
            EditorGUILayout.LabelField("Scene", string.IsNullOrEmpty(active.path) ? "(not saved)" : active.name);
        }

        protected override string NotReady() =>
            string.IsNullOrEmpty(SceneManager.GetActiveScene().path) ? "Save the scene first." : null;

        protected override Written Write()
        {
            var active = SceneManager.GetActiveScene();
            var (glb, toml, _, dropped) = WorldExport.Write(active);
            return new Written { name = active.name, glb = glb, toml = toml, dropped = dropped };
        }
    }
}
