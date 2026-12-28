// The window of Tools > CIVBB > Export world (ADR 0288): the open scene; the steps are `WorldExport`'s.
using System.IO;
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
            // our script compiler lies beside the civbb program
            var compiler = string.IsNullOrEmpty(Program) ? null
                : Path.Combine(Path.GetDirectoryName(Path.GetFullPath(Program)), "script-compiler", "script-compiler.dll");
            var (glb, toml, module, _, dropped) = WorldExport.Write(active, File.Exists(compiler) ? compiler : null);
            return new Written { name = active.name, glb = glb, toml = toml, module = module, dropped = dropped };
        }
    }
}
