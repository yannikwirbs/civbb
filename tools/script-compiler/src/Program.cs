// script-compiler <world.json> <source dir or files or @list...> [--reach] -o <out.wasm>
using System.Text;
using Civbb.ScriptCompiler;

// whoever runs it reads UTF-8, whatever the console's code page is
Console.OutputEncoding = new UTF8Encoding(false);
var inputs = new List<string>();
string output = null;
bool reach = false;
for (int i = 0; i < args.Length; i++)
{
    if (args[i] == "-o" && i + 1 < args.Length) output = args[++i];
    else if (args[i] == "--reach") reach = true;
    else inputs.Add(args[i]);
}
if (inputs.Count < 2 || output == null)
{
    Console.Error.WriteLine("usage: script-compiler <world.json> <source dir or files or @list...> [--reach] -o <out.wasm>");
    return 2;
}
try
{
    // `@<file>` names a list of paths, one a line: a command line holds 32,767 characters
    var files = inputs.Skip(1)
        .SelectMany(p => p.StartsWith('@') ? File.ReadAllLines(p[1..]).Where(l => l.Length > 0) : new[] { p })
        .SelectMany(p => Directory.Exists(p) ? Directory.GetFiles(p, "*.cs", SearchOption.AllDirectories) : new[] { p })
        .Select(p => (p, File.ReadAllText(p))).ToList();
    var world = File.ReadAllText(inputs[0]);
    // of a project's whole code, only what the world's classes reach (ADR 0292)
    if (reach) files = Reach.Files(files, world);
    var result = Compiler.Compile(files, inputs[0], world);
    foreach (var e in result.Errors) Console.Error.WriteLine(e);
    if (result.Wasm == null) return 1;
    File.WriteAllBytes(output, result.Wasm);
    return 0;
}
catch (Exception e) when (e is IOException or UnauthorizedAccessException)
{
    Console.Error.WriteLine("error: " + e.Message);
    return 1;
}
