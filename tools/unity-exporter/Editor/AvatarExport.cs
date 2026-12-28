// The steps of the menu's export (ADR 0261), without UI: find the avatar, write it as if it stood alone at the origin, and
// compile the GLB with the `civbb` program.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using UnityEngine;

namespace Civbb.Exporter
{
    public static class AvatarExport
    {
        /// Where the signing key and the texture cache lie: per user, never in a project, which people share.
        public static string UserFolder =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "CIVBB");

        /// The avatar that `selected` is part of: the topmost object at or above it with a humanoid Animator or a VRChat avatar
        /// descriptor (an outfit below an avatar may have an Animator of its own). Null if there is none.
        public static GameObject Root(GameObject selected)
        {
            GameObject found = null;
            for (var t = selected != null ? selected.transform : null; t != null; t = t.parent)
            {
                var animator = t.GetComponent<Animator>();
                if (animator != null && animator.avatar != null && animator.avatar.isHuman
                    || t.GetComponents<Component>().Any(c => c != null && VrcExport.TypeName(c.GetType()) == VrcExport.Descriptor))
                {
                    found = t.gameObject;
                }
            }
            return found;
        }

        /// The GLB of a scene object or prefab, written from a copy that stands at the origin with its own scale.
        public static (byte[] glb, string report, List<(string what, int count)> dropped) Write(GameObject avatar)
        {
            var copy = UnityEngine.Object.Instantiate(avatar);
            try
            {
                copy.name = avatar.name;
                copy.hideFlags = HideFlags.HideAndDontSave;
                copy.transform.localPosition = Vector3.zero;
                copy.transform.localRotation = Quaternion.identity;
                copy.transform.localScale = avatar.transform.localScale;
                copy.SetActive(true);
                var dropped = new List<(string what, int count)>();
                var (glb, report) = Glb.WriteListed(copy, new List<(string, string)>(), dropped);
                return (glb, report, dropped);
            }
            finally
            {
                UnityEngine.Object.DestroyImmediate(copy);
            }
        }

        /// The avatar's name as a file name.
        public static string FileName(string name)
        {
            var invalid = Path.GetInvalidFileNameChars();
            var file = new string(name.Select(c => invalid.Contains(c) ? '_' : c).ToArray()).Trim();
            return file.Length > 0 ? file : "avatar";
        }

        /// Starts `civbb build`, of a world if `settings` names its file, and first makes the key if there is none. Throws if the program cannot be started or no key
        /// can be made.
        public static Build Compile(string civbb, string key, string glb, string package, string settings = null)
        {
            if (!File.Exists(key))
            {
                Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(key)));
                var keygen = new Build(civbb, null, "keygen", key);
                keygen.Wait();
                if (keygen.Error != null)
                {
                    throw new InvalidOperationException(keygen.Error);
                }
            }
            Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(package)));
            var report = Path.ChangeExtension(package, null) + ".report.json";
            var args = new List<string> { "build", glb, "--key", key, "-o", package, "--report", report, "--texture-cache",
                Path.Combine(UserFolder, "textures") };
            if (settings != null)
            {
                args.AddRange(new[] { "--world", settings });
            }
            return new Build(civbb, Path.ChangeExtension(report, "md"), args.ToArray());
        }

        /// A running `civbb`.
        public sealed class Build
        {
            readonly Process process;
            readonly string markdown;
            readonly List<string> output = new List<string>(), errors = new List<string>();

            internal Build(string civbb, string markdown, params string[] args)
            {
                this.markdown = markdown;
                var start = new ProcessStartInfo(civbb, string.Join(" ", args.Select(Quote)))
                {
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    RedirectStandardOutput = true,
                    RedirectStandardError = true,
                    StandardOutputEncoding = Encoding.UTF8,
                    StandardErrorEncoding = Encoding.UTF8,
                };
                process = new Process { StartInfo = start };
                // Both at once: reading one to its end first can deadlock.
                process.OutputDataReceived += (_, e) => Add(output, e.Data);
                process.ErrorDataReceived += (_, e) => Add(errors, e.Data);
                process.Start();
                process.BeginOutputReadLine();
                process.BeginErrorReadLine();
            }

            /// One argument as Windows programs split a command line: backslashes count only before a quote.
            static string Quote(string arg)
            {
                var quoted = new StringBuilder("\"");
                int backslashes = 0;
                foreach (var c in arg)
                {
                    if (c == '"')
                    {
                        quoted.Append('\\', backslashes + 1);
                    }
                    backslashes = c == '\\' ? backslashes + 1 : 0;
                    quoted.Append(c);
                }
                return quoted.Append('\\', backslashes).Append('"').ToString();
            }

            void Add(List<string> lines, string line)
            {
                if (line != null)
                {
                    lock (output)
                    {
                        lines.Add(line);
                    }
                }
            }

            public bool Done => process.HasExited;

            /// The last line it printed.
            public string Last
            {
                get
                {
                    lock (output)
                    {
                        return output.LastOrDefault() ?? "";
                    }
                }
            }

            public void Wait() => process.WaitForExit();

            /// Calls `then` when the program has ended, on another thread.
            public void WhenDone(Action then)
            {
                process.Exited += (_, __) => then();
                process.EnableRaisingEvents = true;
            }

            /// Once done: null if it worked, else what it says went wrong.
            public string Error
            {
                get
                {
                    // Also waits for the last lines.
                    process.WaitForExit();
                    if (process.ExitCode == 0)
                    {
                        return null;
                    }
                    lock (output)
                    {
                        var lines = errors.Count > 0 ? errors : output;
                        return lines.Count > 0 ? string.Join("\n", lines) : $"civbb ended with code {process.ExitCode}";
                    }
                }
            }

            /// Once done and without error: the compiler's report.
            public string Markdown => File.ReadAllText(markdown);
        }
    }
}
