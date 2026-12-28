// The scene's UdonSharp scripts for our script compiler (ADR 0292): which there are, `world.json` with their inspector
// values, the project's sources, and the compiler's run. No SDK reference.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Text.RegularExpressions;
using UnityEditor;
using UnityEditor.Compilation;
using UnityEngine;
using static Civbb.Exporter.Json;
using Assembly = UnityEditor.Compilation.Assembly;
using Object = UnityEngine.Object;

namespace Civbb.Exporter
{
    sealed class ScriptExport
    {
        /// The base class of every script, known by its name.
        const string Base = "UdonSharp.UdonSharpBehaviour";

        /// Code that is not the project's: Unity's, the SDK's and ours.
        static readonly string[] Foreign = { "Packages/com.unity.", "Packages/com.vrchat.", "Packages/civbb.", "Library/PackageCache/" };

        readonly List<MonoBehaviour> scripts = new List<MonoBehaviour>();
        readonly Func<Transform, int> node;
        readonly Action<string, int> skip;
        readonly Func<Object, int> asset;

        ScriptExport(Func<Transform, int> node, Action<string, int> skip, Func<Object, int> asset)
        {
            (this.node, this.skip, this.asset) = (node, skip, asset);
        }

        public int Count => scripts.Count;

        public static bool IsScript(Component c)
        {
            for (var t = c == null ? null : c.GetType().BaseType; t != null; t = t.BaseType)
            {
                if (t.FullName == Base)
                {
                    return true;
                }
            }
            return false;
        }

        /// The scripts on the exported objects, in the hierarchy's order and then the components'.
        /// `asset` gives an asset its number, -1 if there is no kind for it, less if that is counted already.
        public static ScriptExport Collect(IEnumerable<Transform> exported, Func<Transform, int> node, Action<string, int> skip,
            Func<Object, int> asset)
        {
            var found = new ScriptExport(node, skip, asset);
            foreach (var script in exported.SelectMany(t => t.GetComponents<MonoBehaviour>()).Where(IsScript))
            {
                found.scripts.Add(script);
                if (!script.enabled)
                {
                    skip("script that is off (runs all the same)", 1);
                }
            }
            return found;
        }

        /// The module of the scripts, made by `script-compiler.dll`; null if they do not compile, then `failed` says as
        /// what every script is to be counted.
        public byte[] Compile(string compiler, out string failed)
        {
            failed = null;
            var folder = Path.GetFullPath(FileUtil.GetUniqueTempPathInProject());
            Directory.CreateDirectory(folder);
            try
            {
                var world = Path.Combine(folder, "world.json");
                var list = Path.Combine(folder, "sources.txt");
                var wasm = Path.Combine(folder, "scripts.wasm");
                File.WriteAllText(world, World());
                File.WriteAllLines(list, Sources());
                var dotnet = Path.Combine(EditorApplication.applicationContentsPath, "NetCoreRuntime",
                    Application.platform == RuntimePlatform.WindowsEditor ? "dotnet.exe" : "dotnet");
                var error = new AvatarExport.Build(dotnet, null, compiler, world, "@" + list, "--reach", "-o", wasm).Error;
                if (error == null)
                {
                    return File.ReadAllBytes(wasm);
                }
                failed = Report(error, world);
                return null;
            }
            finally
            {
                Directory.Delete(folder, true);
            }
        }

        /// The compiler's lines in the console, each a link to its place; gives what to count the scripts as.
        string Report(string error, string world)
        {
            var project = Path.GetDirectoryName(Application.dataPath) + Path.DirectorySeparatorChar;
            int errors = 0;
            foreach (var line in error.Split('\n').Select(l => l.TrimEnd('\r')).Where(l => l.Length > 0))
            {
                var at = Regex.Match(line, @"^(.*)\((\d+),\d+\): error: (.*)$");
                if (!at.Success)
                {
                    Debug.LogError($"CIVBB script compiler: {line}");
                    continue;
                }
                errors++;
                var path = at.Groups[1].Value;
                if (path == world)
                {
                    Debug.LogError($"CIVBB script compiler: {at.Groups[3].Value}");
                    continue;
                }
                if (path.StartsWith(project, StringComparison.OrdinalIgnoreCase))
                {
                    path = path.Substring(project.Length);
                }
                path = path.Replace('\\', '/');
                var row = at.Groups[2].Value;
                Debug.LogError($"<a href=\"{path}\" line=\"{row}\">{path}:{row}</a>: {at.Groups[3].Value}");
            }
            var many = errors == 0 ? "" : $": {errors} {(errors == 1 ? "error" : "errors")}";
            return $"script (not compiled{many}, see the console)";
        }

        /// The source files of the assemblies the scripts are in and of those these reference: the compiler picks
        /// what the scripts reach.
        IEnumerable<string> Sources()
        {
            var all = CompilationPipeline.GetAssemblies(AssembliesType.PlayerWithoutTestAssemblies).ToDictionary(a => a.name);
            var todo = new Queue<Assembly>(scripts.Select(s => s.GetType().Assembly.GetName().Name).Distinct()
                .Where(all.ContainsKey).Select(name => all[name]));
            var seen = new HashSet<string>(todo.Select(a => a.name));
            var files = new List<string>();
            while (todo.Count > 0)
            {
                var assembly = todo.Dequeue();
                files.AddRange(assembly.sourceFiles.Where(f => !Foreign.Any(p => f.Replace('\\', '/').StartsWith(p, StringComparison.Ordinal)))
                    .Select(f => Path.GetFullPath(FileUtil.GetPhysicalPath(f))));
                foreach (var next in assembly.assemblyReferences.Where(a => seen.Add(a.name)))
                {
                    todo.Enqueue(next);
                }
            }
            return files;
        }

        /// `world.json` (`tools/script-compiler/README.md`); counts what of the values it cannot say.
        string World()
        {
            var lines = scripts.Select(s =>
            {
                var type = s.GetType();
                var fields = new List<string>();
                foreach (var field in Fields(type))
                {
                    if (Supported(field.FieldType))
                    {
                        fields.Add($"{Str(field.Name)}:{Value(field.FieldType, field.GetValue(s))}");
                    }
                    else
                    {
                        skip($"script field of type {field.FieldType.Name.Split('`')[0]}", 1);
                    }
                }
                return $"  {{\"class\":{Str(type.FullName.Replace('+', '.'))},\"object\":{node(s.transform) + 1}," +
                    $"\"fields\":{{{string.Join(",", fields)}}}}}";
            }).ToList();
            return $"{{\"scripts\":[\n{string.Join(",\n", lines)}\n]}}\n";
        }

        /// The fields the inspector holds, the most derived class's first, a name once.
        static IEnumerable<FieldInfo> Fields(Type type)
        {
            const BindingFlags Own = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
            var seen = new HashSet<string>();
            for (; type != null && type.FullName != Base; type = type.BaseType)
            {
                foreach (var f in type.GetFields(Own))
                {
                    var element = f.FieldType;
                    while (element.IsArray)
                    {
                        element = element.GetElementType();
                    }
                    // a name hides those of the classes below it, whether it is serialized or not
                    if (seen.Add(f.Name) && (f.IsPublic || f.IsDefined(typeof(SerializeField))) && !f.IsInitOnly && !f.IsNotSerialized
                        && element != typeof(object))
                    {
                        yield return f;
                    }
                }
            }
        }

        static bool IsStruct(Type t) => t.IsValueType && !t.IsPrimitive && !t.IsEnum && t != typeof(decimal);

        static bool IsInteger(Type t) => Type.GetTypeCode(t) >= TypeCode.SByte && Type.GetTypeCode(t) <= TypeCode.UInt64;

        static bool Supported(Type t) => t == typeof(bool) || t == typeof(char) || t == typeof(string) || t == typeof(float)
            || t.IsEnum || IsInteger(t) || IsStruct(t) || typeof(Object).IsAssignableFrom(t)
            || t.IsArray && t.GetArrayRank() == 1 && !t.GetElementType().IsArray && Supported(t.GetElementType());

        /// A value of a `Supported` type.
        string Value(Type type, object value)
        {
            if (typeof(Object).IsAssignableFrom(type))
            {
                return Reference((Object)value, type);
            }
            switch (value)
            {
                case null: return "null";
                case bool b: return Bool(b);
                case char c: return Str(c.ToString());
                case string s: return Str(s);
                case float f: return Num(f);
                case Array array:
                    return $"[{string.Join(",", array.Cast<object>().Select(e => Value(type.GetElementType(), e)))}]";
            }
            if (type.IsEnum)
            {
                value = Convert.ChangeType(value, Enum.GetUnderlyingType(type), CultureInfo.InvariantCulture);
            }
            if (value is IFormattable number && !IsStruct(type))
            {
                return number.ToString(null, CultureInfo.InvariantCulture);
            }
            var members = Fields(type).Where(f => Supported(f.FieldType))
                .Select(f => $"{Str(f.Name)}:{Value(f.FieldType, f.GetValue(value))}");
            return $"{{{string.Join(",", members)}}}";
        }

        /// What a field of type `declared` refers to: a script by its place in the list, an object of the world by its
        /// number, an asset by its own. What is none of these is null and counted.
        string Reference(Object to, Type declared)
        {
            // Unity's missing and destroyed references equal null
            if (to == null)
            {
                return "null";
            }
            var transform = to is GameObject g ? g.transform : to is Component c ? c.transform : null;
            if (transform != null && !EditorUtility.IsPersistent(to))
            {
                // a field typed wider than a script holds the object the script is on
                int script = to is MonoBehaviour m && IsScriptType(declared) ? scripts.IndexOf(m) : -1;
                if (script >= 0)
                {
                    return $"{{\"script\":{script}}}";
                }
                int at = node(transform);
                if (at >= 0)
                {
                    return $"{{\"object\":{at + 1}}}";
                }
                skip("script reference to an object that is not exported", 1);
                return "null";
            }
            int n = asset(to);
            if (n >= 0)
            {
                return $"{{\"asset\":{n + 1}}}";
            }
            if (n == -1)
            {
                skip("script reference to an asset", 1);
            }
            return "null";
        }

        static bool IsScriptType(Type t) => t != null && (t.FullName == Base || IsScriptType(t.BaseType));
    }
}
