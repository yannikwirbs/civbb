// The scripts of tests/scripts, one per topic: run by .NET and as a module, with the same log and the same scene afterwards.
using Xunit;

namespace Civbb.ScriptCompiler.Tests;

public class ScriptTests
{
    const int Frames = 5;
    static readonly string Dir = Path.Combine(AppContext.BaseDirectory, "scripts");

    public static IEnumerable<object[]> Names() => Directory.GetFiles(Dir, "*.cs").Select(Path.GetFileNameWithoutExtension)
        .OrderBy(x => x, StringComparer.Ordinal).Select(n => new object[] { n });

    static ((string, string)[] files, string world) Read(string name)
    {
        var json = Path.Combine(Dir, name + ".json");
        return (new[] { (name + ".cs", File.ReadAllText(Path.Combine(Dir, name + ".cs"))) },
            File.Exists(json) ? File.ReadAllText(json) : $"{{\"scripts\":[{{\"class\":\"{name}\",\"object\":1}}]}}");
    }

    // Who joins (0) or leaves (1) in each frame; player 1 is there from the start.
    static readonly (int Event, int Player)[][] Changes =
        { new[] { (0, 1) }, new[] { (0, 2) }, new[] { (0, 3) }, new[] { (1, 2), (0, 4) }, new[] { (1, 1) } };

    // The players change, then every event happens to every object, a different one first each frame.
    static void Play(Scene scene, Action<int, int> player, Action<int, int> happen, Action update, Action<int> outside = null)
    {
        for (int i = 0; i < Frames; i++)
        {
            foreach (var (what, who) in Changes[i])
            {
                if (what == 0) scene.Join(who); else scene.Leave(who);
                player(what, who);
            }
            for (int k = 0; k < ManagedRun.Events.Length * 6; k++) happen((k + i) % ManagedRun.Events.Length, 1 + k % 6);
            outside?.Invoke(i);
            update();
        }
    }

    [Fact]
    public void garbage_is_freed()
    {
        var (files, world) = Read("Garbage");
        var managed = new ManagedRun(files, world);
        using var module = new ModuleRun(Build("Garbage"));
        managed.Start();
        module.Start();
        for (int i = 0; i < 100_000; i++) { managed.Update(); module.Update(); }
        Assert.True(managed.Scene.Logs.Count > 100);
        Assert.Equal(managed.Scene.Logs, module.Scene.Logs);
        Assert.True(module.Memory.GetLength() < 1 << 20, $"{module.Memory.GetLength()} bytes");
    }

    [Fact]
    public void delayed_events_survive_collections()
    {
        var (files, world) = Read("Later");
        var managed = new ManagedRun(files, world);
        using var module = new ModuleRun(Build("Later"));
        managed.Start();
        module.Start();
        for (int i = 0; i < 1000; i++) { managed.Update(); module.Update(); }
        Assert.True(managed.Scene.Logs.Count > 300);
        Assert.Equal(managed.Scene.Logs, module.Scene.Logs);
        Assert.True(module.Memory.GetLength() < 1 << 20, $"{module.Memory.GetLength()} bytes");
    }

    static byte[] Build(string name)
    {
        var (files, world) = Read(name);
        var output = Compiler.Compile(files, name + ".json", world);
        Assert.True(output.Errors.Count == 0, string.Join("\n", output.Errors));
        return output.Wasm;
    }

    // Who holds object 6, and with which hand, in each frame of Pickups.
    static readonly (int Player, int Hand)[] Held = { (0, 0), (2, 2), (1, 1), (2, 1), (0, 0) };

    // Both sides of the comparison run the library, so what `Drop` asks of the host is counted here.
    [Fact]
    public void drop_reaches_the_host_only_for_who_holds()
    {
        using var module = new ModuleRun(Build("Pickups"));
        module.Start();
        Play(module.Scene, module.PlayerEvent, module.Event, module.Update, i => module.Scene.Hold(6, Held[i].Player, Held[i].Hand));
        // Two for every OnPickupUseDown, one a frame; with a player, one for player 2 and one for player 1.
        Assert.Equal(2 * Frames + 2, module.Scene.Trace.Count(line => line == "drop 6"));
    }

    [Theory, MemberData(nameof(Names))]
    public void scripts_equal_dotnet(string name)
    {
        var (files, world) = Read(name);
        // In Enabling an object is also switched from outside the scripts, which only the next update can see. In
        // Pickups hands take and let go.
        Action<int> Outside(Scene scene) => name switch
        {
            "Enabling" => i => scene.Call("set_active", new object[] { 6, i % 2 }),
            "Pickups" => i => scene.Hold(6, Held[i].Player, Held[i].Hand),
            _ => null
        };
        var managed = new ManagedRun(files, world);
        managed.Start();
        Play(managed.Scene, managed.PlayerEvent, managed.Event, managed.Update, Outside(managed.Scene));
        var want = managed.Scene.Dump();

        using var module = new ModuleRun(Build(name));
        string end = "";
        try
        {
            module.Start();
            Play(module.Scene, module.PlayerEvent, module.Event, module.Update, Outside(module.Scene));
        }
        catch (Wasmtime.WasmtimeException e) { end = e.Message; }
        var got = module.Scene.Dump();
        Assert.True(managed.Scene.Trace.Count > 0, "the script did nothing");
        for (int i = 0; i < want.Count; i++)
            if (i >= got.Count || got[i] != want[i])
                Assert.Fail($"step {i}, after {(i > 0 ? want[i - 1] : "nothing")}:\nwant {want[i]}\ngot  {(i < got.Count ? got[i] : "nothing")}\n{end}");
        Assert.Equal("", end);
        Assert.Equal(want.Count, got.Count);
    }

    [Theory, MemberData(nameof(Names))]
    public void only_known_imports(string name)
    {
        using var module = ModuleRun.Load(Build(name));
        foreach (var import in module.Imports)
        {
            Assert.Equal("civbb:world@0", import.ModuleName);
            var f = Assert.IsType<Wasmtime.FunctionImport>(import);
            Assert.True(ModuleRun.Api.TryGetValue(f.Name, out var api), "not in api.txt: " + f.Name);
            Assert.Equal(api.P, f.Parameters);
            Assert.Equal(api.R, f.Results);
        }
    }
}
