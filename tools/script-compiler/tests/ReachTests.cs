// Which of a project's files are compiled for a world (`--reach`, ADR 0292).
using Xunit;

namespace Civbb.ScriptCompiler.Tests;

public class ReachTests
{
    const string Usings = "using UnityEngine; using UdonSharp;\n";
    const string World = "{\"scripts\":[{\"class\":\"Door\",\"object\":1}]}";

    // A base class, a field's type, a static class that only the base class names, an extension method that is called
    // without its class's name; what nobody reaches is refused code, and the project's own copy of the SDK's base class.
    static readonly (string Path, string Text)[] Project =
    {
        ("Door.cs", Usings + "public class Door : Moving { public Bell bell; void Start() { bell.id = speed.Twice(); Move(); } }"),
        ("Broken.cs", Usings + "public class Broken : UdonSharpBehaviour { System.Collections.Generic.List<int> many; }"),
        ("Moving.cs", Usings + "public class Moving : UdonSharpBehaviour { public int speed; public void Move() { speed = Easing.Next(speed); } }"),
        ("Bell.cs", Usings + "public class Bell : UdonSharpBehaviour { public int id; }"),
        ("Easing.cs", "public static class Easing { public static int Next(int x) => x + 1; }"),
        ("Numbers.cs", "public static class Numbers { public static int Twice(this int x) => x * 2; }"),
        ("UdonSharpBehaviour.cs", "namespace UdonSharp { public abstract class UdonSharpBehaviour : UnityEngine.MonoBehaviour { } }"),
    };

    [Fact]
    public void only_what_the_worlds_classes_reach_is_compiled()
    {
        var files = Reach.Files(Project, World);
        Assert.Equal(new[] { "Door.cs", "Moving.cs", "Bell.cs", "Easing.cs", "Numbers.cs" }, files.Select(f => f.Path));
        var o = Compiler.Compile(files, "world.json", World);
        Assert.True(o.Errors.Count == 0, string.Join("\n", o.Errors));
    }

    [Fact]
    public void a_class_that_no_file_has_is_the_compilers_error()
    {
        const string world = "{\"scripts\":[{\"class\":\"Window\",\"object\":1}]}";
        var files = Reach.Files(Project, world);
        Assert.Empty(files);
        var o = Compiler.Compile(files, "world.json", world);
        Assert.Equal("world.json(1,1): error: class Window: no such script", Assert.Single(o.Errors));
    }
}
