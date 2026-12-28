// What the windows of Tools > CIVBB share (ADRs 0261, 0288): the program, the folder, the buttons, the compile and its
// report. UI only.
using System;
using System.Collections.Generic;
using System.IO;
using UnityEditor;
using UnityEngine;

namespace Civbb.Exporter
{
    public abstract class ExportWindow : EditorWindow
    {
        const string ExePref = "civbb.exporter.exe", OutPref = "civbb.exporter.out";

        /// What an export writes: the files' name, the GLB, of a world also the settings file and the module of its
        /// scripts, and what was left out.
        protected sealed class Written
        {
            public string name, toml;
            public byte[] glb, module;
            public List<(string what, int count)> dropped;
        }

        AvatarExport.Build build;
        string exe, folder, package, error, done, report;
        List<(string what, int count)> dropped;
        Vector2 scroll;

        /// "avatar" or "world", as the window says it.
        protected abstract string What { get; }

        /// The fields that say what is exported.
        protected abstract void Fields();

        /// Why it cannot be exported, or null.
        protected abstract string NotReady();

        /// Writes what is exported; null if there is nothing to write.
        protected abstract Written Write();

        protected bool Busy => build != null;

        /// The chosen civbb program, or an empty string.
        protected string Program => exe;

        protected void Clear()
        {
            error = done = report = null;
            dropped = null;
        }

        static string Key => Path.Combine(AvatarExport.UserFolder, "signing.key");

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
                Fields();
                exe = PathField("civbb program", exe, ExePref,
                    () => EditorUtility.OpenFilePanel("The civbb program", "", Application.platform == RuntimePlatform.WindowsEditor ? "exe" : ""));
                folder = PathField("Output folder", folder, OutPref,
                    () => EditorUtility.OpenFolderPanel("Output folder", folder, ""));
            }
            string noCheck = build != null ? "Compiling..."
                : EditorApplication.isPlayingOrWillChangePlaymode ? "Leave play mode first."
                : NotReady();
            string noExport = noCheck ?? (!File.Exists(exe) ? "Choose the civbb program (civbb.exe)."
                : string.IsNullOrWhiteSpace(folder) ? "Choose an output folder." : null);
            using (new EditorGUILayout.HorizontalScope())
            {
                // After this GUI pass: writing shows a progress bar and may reimport assets.
                using (new EditorGUI.DisabledScope(noCheck != null))
                {
                    if (GUILayout.Button("Check"))
                    {
                        EditorApplication.delayCall += () => Run(false);
                    }
                }
                using (new EditorGUI.DisabledScope(noExport != null))
                {
                    if (GUILayout.Button("Export"))
                    {
                        EditorApplication.delayCall += () => Run(true);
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
                EditorGUILayout.HelpBox($"Exported to {done}\nWhoever shall see the {What} also needs your public key: {Key}.pub",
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

        void Run(bool compile)
        {
            if (build != null)
            {
                return;
            }
            Clear();
            string temporary = null;
            try
            {
                EditorUtility.DisplayProgressBar("CIVBB", $"Writing your {What}", 0.5f);
                var written = Write();
                if (written == null)
                {
                    return;
                }
                dropped = written.dropped;
                if (compile)
                {
                    temporary = Path.GetFullPath(FileUtil.GetUniqueTempPathInProject());
                    Directory.CreateDirectory(temporary);
                    var glb = Path.Combine(temporary, "export.glb");
                    File.WriteAllBytes(glb, written.glb);
                    string settings = null;
                    if (written.toml != null)
                    {
                        settings = Path.Combine(temporary, "export.toml");
                        File.WriteAllText(settings, written.toml);
                    }
                    if (written.module != null)
                    {
                        File.WriteAllBytes(Path.Combine(temporary, WorldExport.ModuleFile), written.module);
                    }
                    package = Path.GetFullPath(Path.Combine(folder, AvatarExport.FileName(written.name) + ".civpkg"));
                    build = AvatarExport.Compile(exe, Key, glb, package, settings);
                    var files = temporary;
                    build.WhenDone(() => Directory.Delete(files, true));
                    // A domain reload would lose track of the compile.
                    EditorApplication.LockReloadAssemblies();
                    EditorApplication.update += Poll;
                }
            }
            catch (Exception e)
            {
                Debug.LogException(e);
                error = e.Message;
                if (temporary != null && Directory.Exists(temporary))
                {
                    Directory.Delete(temporary, true);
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
