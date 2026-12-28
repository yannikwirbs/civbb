// script-compiler <world.json> <source dir or files...> -o <out.wasm>
using Civbb.ScriptCompiler;

var inputs = new List<string>();
string output = null;
for (int i = 0; i < args.Length; i++)
{
    if (args[i] == "-o" && i + 1 < args.Length) output = args[++i];
    else inputs.Add(args[i]);
}
if (inputs.Count < 2 || output == null)
{
    Console.Error.WriteLine("usage: script-compiler <world.json> <source dir or files...> -o <out.wasm>");
    return 2;
}
try
{
    var files = inputs.Skip(1)
        .SelectMany(p => Directory.Exists(p) ? Directory.GetFiles(p, "*.cs", SearchOption.AllDirectories) : new[] { p })
        .Select(p => (p, File.ReadAllText(p))).ToList();
    var result = Compiler.Compile(files, inputs[0], File.ReadAllText(inputs[0]));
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
