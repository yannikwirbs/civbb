// The window of Tools > CIVBB > Export avatar (ADR 0261): UI only, the steps are `AvatarExport`'s.
using System;
using System.Collections.Generic;
using System.IO;
using UnityEditor;
using UnityEngine;

namespace Civbb.Exporter
{
    public sealed class ExportWindow : EditorWindow
    {
        const string ExePref = "civbb.exporter.exe", OutPref = "civbb.exporter.out";

        [SerializeField] GameObject avatar;
        AvatarExport.Build build;
        string exe, folder, package, error, done, report;
        List<(string what, int count)> dropped;
        Vector2 scroll;

        static string Key => Path.Combine(AvatarExport.UserFolder, "signing.key");

        [MenuItem("Tools/CIVBB/Export avatar")]
        static void Open()
        {
            var window = GetWindow<ExportWindow>("CIVBB export");
            var selected = AvatarExport.Root(Selection.activeGameObject);
            if (selected != null && window.build == null)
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

        void Clear()
        {
            error = done = report = null;
            dropped = null;
        }

        void OnEnable()
        {
            exe = EditorPrefs.GetString(ExePref, "");
            folder = EditorPrefs.GetString(OutPref,
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), "CIVBB"));
        }

        /// A compile that still runs finishes on its own.
        void OnDisable()
        {
            if (build != null)
            {
                Release();
            }
        }

        void OnGUI()
        {
            using (new EditorGUI.DisabledScope(build != null))
            {
                var picked = (GameObject)EditorGUILayout.ObjectField("Avatar", avatar, typeof(GameObject), true);
                if (picked != avatar)
                {
                    var root = AvatarExport.Root(picked);
                    Choose(root != null ? root : picked);
                }
                exe = PathField("civbb program", exe, ExePref,
                    () => EditorUtility.OpenFilePanel("The civbb program", "", Application.platform == RuntimePlatform.WindowsEditor ? "exe" : ""));
                folder = PathField("Output folder", folder, OutPref,
                    () => EditorUtility.OpenFolderPanel("Output folder", folder, ""));
            }
            var target = AvatarExport.Root(avatar);
            string noCheck = build != null ? "Compiling..."
                : EditorApplication.isPlayingOrWillChangePlaymode ? "Leave play mode first."
                : avatar == null ? "Choose your avatar."
                : target == null ? "This is no avatar: it needs a humanoid Animator or a VRChat avatar descriptor."
                : null;
            string noExport = noCheck ?? (!File.Exists(exe) ? "Choose the civbb program (civbb.exe)."
                : string.IsNullOrWhiteSpace(folder) ? "Choose an output folder." : null);
            using (new EditorGUILayout.HorizontalScope())
            {
                // After this GUI pass: writing shows a progress bar and may reimport assets.
                using (new EditorGUI.DisabledScope(noCheck != null))
                {
                    if (GUILayout.Button("Check"))
                    {
                        EditorApplication.delayCall += () => Run(target, false);
                    }
                }
                using (new EditorGUI.DisabledScope(noExport != null))
                {
                    if (GUILayout.Button("Export"))
                    {
                        EditorApplication.delayCall += () => Run(target, true);
                    }
                }
            }
            if (noExport != null)
            {
                EditorGUILayout.LabelField(noExport, EditorStyles.wordWrappedMiniLabel);
            }
            EditorGUILayout.LabelField($"Your signing key (secret, never send it): {Key}", EditorStyles.wordWrappedMiniLabel);
            if (build != null)
            {
                EditorGUILayout.HelpBox(build.Last, MessageType.None);
            }
            scroll = EditorGUILayout.BeginScrollView(scroll);
            if (error != null)
            {
                EditorGUILayout.HelpBox(error, MessageType.Error);
            }
            if (done != null)
            {
                EditorGUILayout.HelpBox($"Exported to {done}\nWhoever shall see the avatar also needs your public key: {Key}.pub",
                    MessageType.Info);
                if (GUILayout.Button("Show in folder"))
                {
                    EditorUtility.RevealInFinder(done);
                }
            }
            if (dropped != null)
            {
                EditorGUILayout.LabelField(dropped.Count == 0 ? "Nothing is left out." : "Left out:", EditorStyles.boldLabel);
                foreach (var (what, count) in dropped)
                {
                    EditorGUILayout.LabelField($"{what}: {count}", EditorStyles.wordWrappedLabel);
                }
            }
            if (report != null)
            {
                EditorGUILayout.LabelField("Compiler report", EditorStyles.boldLabel);
                EditorGUILayout.TextArea(report, EditorStyles.wordWrappedLabel);
            }
            EditorGUILayout.EndScrollView();
        }

        /// A text field with a Browse button, remembered for this user.
        static string PathField(string label, string value, string pref, Func<string> browse)
        {
            var next = value;
            bool picked = false;
            using (new EditorGUILayout.HorizontalScope())
            {
                next = EditorGUILayout.TextField(label, next);
                if (GUILayout.Button("Browse", GUILayout.Width(70)))
                {
                    var chosen = browse();
                    picked = !string.IsNullOrEmpty(chosen);
                    next = picked ? chosen : next;
                    GUI.FocusControl(null);
                }
            }
            if (next != value)
            {
                EditorPrefs.SetString(pref, next);
            }
            return next;
        }

        void Run(GameObject target, bool compile)
        {
            if (target == null || build != null)
            {
                return;
            }
            Clear();
            string glb = null;
            try
            {
                EditorUtility.DisplayProgressBar("CIVBB", $"Writing {target.name}", 0.5f);
                var written = AvatarExport.Write(target);
                dropped = written.dropped;
                if (compile)
                {
                    glb = Path.GetFullPath(FileUtil.GetUniqueTempPathInProject() + ".glb");
                    File.WriteAllBytes(glb, written.glb);
                    package = Path.GetFullPath(Path.Combine(folder, AvatarExport.FileName(target.name) + ".civpkg"));
                    build = AvatarExport.Compile(exe, Key, glb, package);
                    var temporary = glb;
                    build.WhenDone(() => File.Delete(temporary));
                    // A domain reload would lose track of the compile.
                    EditorApplication.LockReloadAssemblies();
                    EditorApplication.update += Poll;
                }
            }
            catch (Exception e)
            {
                Debug.LogException(e);
                error = e.Message;
                if (glb != null)
                {
                    File.Delete(glb);
                }
            }
            finally
            {
                EditorUtility.ClearProgressBar();
                Repaint();
            }
        }

        void Poll()
        {
            Repaint();
            if (!build.Done)
            {
                return;
            }
            var finished = build;
            Release();
            try
            {
                error = finished.Error;
                if (error == null)
                {
                    done = package;
                    report = finished.Markdown;
                }
            }
            catch (IOException e)
            {
                error = e.Message;
            }
        }

        void Release()
        {
            build = null;
            EditorApplication.update -= Poll;
            EditorApplication.UnlockReloadAssemblies();
        }
    }
}
