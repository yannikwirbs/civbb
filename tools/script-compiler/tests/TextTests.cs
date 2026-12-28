// Numbers as text against tables: floats as Unity's Mono printed them, ints as .NET prints them.
using System.Globalization;
using System.Text.Json;
using Xunit;

namespace Civbb.ScriptCompiler.Tests;

public class TextTests
{
    static readonly string Dir = Path.Combine(AppContext.BaseDirectory, "scripts");

    static (string, string)[] Script(string name) => new[] { (name + ".cs", File.ReadAllText(Path.Combine(Dir, "table", name + ".cs"))) };

    static string World(string name, object fields) =>
        JsonSerializer.Serialize(new { scripts = new[] { new Dictionary<string, object> { ["class"] = name, ["object"] = 1, ["fields"] = fields } } });

    static ModuleRun Module(string name, string world)
    {
        var output = Compiler.Compile(Script(name), "world.json", world);
        Assert.True(output.Errors.Count == 0, string.Join("\n", output.Errors));
        return new ModuleRun(output.Wasm);
    }

    // A row of the table per input: its first column, then what was logged for it.
    static void Same(string[] rows, List<string> logs)
    {
        var header = rows[0].Split('|');
        int n = header.Length - 1;
        Assert.Equal((rows.Length - 1) * n, logs.Count);
        var differ = new List<string>();
        for (int i = 1; i < rows.Length; i++)
        {
            var want = rows[i].Split('|');
            for (int k = 0; k < n; k++)
                if (logs[(i - 1) * n + k] != want[k + 1])
                    differ.Add($"{want[0]} \"{header[k + 1]}\": want {want[k + 1]} got {logs[(i - 1) * n + k]}");
        }
        Assert.True(differ.Count == 0, differ.Count + " differ:\n" + string.Join("\n", differ.Take(20)));
    }

    [Fact]
    public void floats_print_as_unitys_mono()
    {
        var rows = File.ReadAllLines(Path.Combine(Dir, "float-text.txt"));
        var floats = rows.Skip(1).Select(r => BitConverter.Int32BitsToSingle(int.Parse(r[..8], NumberStyles.HexNumber))).ToArray();
        Assert.Equal(2043, floats.Length);
        // JSON has no NaN and no infinities: the script computes them
        var world = World("FloatText", new
        {
            values = floats.Select(x => float.IsFinite(x) ? (double)x : 0.0).ToArray(),
            special = floats.Select(x => float.IsNaN(x) ? 1 : float.IsPositiveInfinity(x) ? 2 : float.IsNegativeInfinity(x) ? 3 : 0).ToArray()
        });
        using var module = Module("FloatText", world);
        module.Start();
        for (int i = 0; i <= floats.Length / 100; i++) module.Update();
        Same(rows, module.Scene.Logs);
    }

    [Fact]
    public void ints_print_as_dotnet()
    {
        var rows = File.ReadAllLines(Path.Combine(Dir, "int-text.txt"));
        var world = World("IntText", new { values = rows.Skip(1).Select(r => int.Parse(r[..r.IndexOf('|')], CultureInfo.InvariantCulture)).ToArray() });
        using var module = Module("IntText", world);
        module.Start();
        Same(rows, module.Scene.Logs);

        var others = World("IntTypes", new { });
        var managed = new ManagedRun(Script("IntTypes"), others);
        managed.Start();
        using var compiled = Module("IntTypes", others);
        compiled.Start();
        Assert.True(managed.Scene.Logs.Count > 100);
        Assert.Equal(managed.Scene.Logs, compiled.Scene.Logs);
    }
}
