// What travels between the players' clients (ADR 0297): the synced fields as bytes, and the exports that save and load them,
// call what an event names and say who owns what now.
using System.Text;
using Microsoft.CodeAnalysis;

namespace Civbb.ScriptCompiler;

public sealed partial class Compiler
{
    // BehaviourSyncMode, by number.
    internal const int ModeAny = 0, ModeNone = 1, ModeNoVariableSync = 2, ModeContinuous = 3, ModeManual = 4;

    internal bool Networked; // some script sends or asks to be saved
    readonly Dictionary<ITypeSymbol, (Func Write, Func Read)> coders = new(SymbolEqualityComparer.Default);

    // The class's mode, which a derived class has too.
    internal static int Mode(ITypeSymbol t) => Chain(t)
        .SelectMany(k => k.GetAttributes().Where(a => a.AttributeClass.Name == "UdonBehaviourSyncModeAttribute"))
        .FirstOrDefault()?.ConstructorArguments.FirstOrDefault().Value as int? ?? ModeAny;

    internal static bool IsSynced(IFieldSymbol f) => f.GetAttributes()
        .Any(a => a.AttributeClass.Name == "UdonSyncedAttribute" && a.ConstructorArguments.FirstOrDefault().Value is not 0);

    internal static IEnumerable<IFieldSymbol> SyncedFields(ITypeSymbol t) => ScriptFields(t).Where(IsSynced);

    // What the export `sync` gives: 0 not synced, 1 continuous, 2 manual.
    internal static int SyncOf(ITypeSymbol t) => Mode(t) switch
    {
        ModeManual => 2,
        ModeNone or ModeNoVariableSync => 0,
        _ => SyncedFields(t).Any() ? 1 : 0
    };

    // Writes (object, buffer) and reads (object, buffer, whether to store) of a class.
    internal (Func Write, Func Read) Coder(ITypeSymbol t)
    {
        if (coders.TryGetValue(t, out var done)) return done;
        var write = NewFunc("save " + t.ToDisplayString(), new[] { V.I32, V.I32 }, Array.Empty<byte>());
        var read = NewFunc("load " + t.ToDisplayString(), new[] { V.I32, V.I32, V.I32 }, Array.Empty<byte>());
        coders[t] = (write, read);
        new Body(this, new Method { Func = write }).Write(t);
        new Body(this, new Method { Func = read }).Read(t);
        return (write, read);
    }

    void Syncing(Errors errors)
    {
        void Export(string name, int parameters, bool gives, Action<Body> emit)
        {
            var f = NewFunc(name, Enumerable.Repeat(V.I32, parameters).ToArray(), gives ? new[] { V.I32 } : Array.Empty<byte>());
            exports.Add((name, f));
            Guard(errors, () => emit(new Body(this, new Method { Func = f })));
        }
        Export("scripts", 0, true, b => b.Scripts());
        Export("object_of", 1, true, b => b.ObjectOf());
        Export("sync", 1, true, b => b.SyncKind());
        Export("save", 1, false, b => b.Save());
        Export("load", 2, false, b => b.LoadState());
        Export("receive", 2, false, b => b.Receive());
        Export("owned", 2, false, b => b.Owned());
    }
}

sealed partial class Body
{
    const int MaxState = 8192, MaxName = 256;

    void Sync(string name) => f.Call(c.Runtime("Sync", name));

    // FNV-1a of the synced fields' names and types: bytes of other fields are not taken.
    static int Hash(ITypeSymbol k)
    {
        uint hash = 2166136261;
        foreach (var field in Compiler.SyncedFields(k))
            foreach (var b in Encoding.UTF8.GetBytes(field.Name + ":" + field.Type.ToDisplayString() + ";"))
                hash = unchecked((hash ^ b) * 16777619);
        return unchecked((int)hash);
    }

    // The fewest bytes a value takes.
    int Least(ITypeSymbol t) => t.SpecialType == SpecialType.System_String ? 2 : c.Types.Size(t);

    // In both of the following, local 0 is the script and local 1 the buffer.
    void Next(int bytes) { f.Get(1); f.I32(bytes); Sync("Next"); }

    public void Write(ITypeSymbol k)
    {
        Next(4); f.I32(Hash(k)); f.Store32();
        foreach (var field in Compiler.SyncedFields(k)) Put(field.Type, 0, c.FieldOffset(field));
    }

    // Writes the value at the address in `at` plus offset.
    void Put(ITypeSymbol t, int at, int offset)
    {
        if (Types.IsStruct(t))
        {
            foreach (var x in Types.Fields(t)) Put(x.Type, at, offset + c.Types.Within(t, x).offset);
            return;
        }
        if (t is IArrayTypeSymbol a)
        {
            int array = f.Local(V.I32);
            f.Get(at); f.Load32(offset); f.Set(array);
            f.Get(1); f.Get(array); f.I32(Least(a.ElementType)); Sync("PutCount");
            Each(array, c.Types.Size(a.ElementType), e => Put(a.ElementType, e, 0));
            return;
        }
        if (t.SpecialType == SpecialType.System_String)
        {
            f.Get(1); f.Get(at); f.Load32(offset); Sync("PutText");
            return;
        }
        var leaf = c.Types.Of(t)[0];
        Next(leaf.Size);
        f.Get(at); f.Load(leaf.LoadOp, offset);
        f.Load(leaf.StoreOp, 0);
    }

    // As many turns as the number on the stack says (none below 1), with each element's address in a local.
    void Each(int array, int size, Action<int> one)
    {
        int n = f.Local(V.I32), i = f.Local(V.I32), element = f.Local(V.I32);
        f.Set(n);
        f.I32(0); f.Set(i);
        var exit = Open(0x02);
        var top = Open(0x03);
        f.Get(i); f.Get(n); f.Op(0x4E); BrIf(exit);
        f.Get(array); f.I32(8); f.Op(0x6A); f.Get(i); f.I32(size); f.Op(0x6C); f.Op(0x6A); f.Set(element);
        one(element);
        f.Get(i); f.I32(1); f.Op(0x6A); f.Set(i);
        Br(top);
        End();
        End();
    }

    // Local 2 says whether to store: the first pass only checks.
    public void Read(ITypeSymbol k)
    {
        Next(4); f.Load32(); f.I32(Hash(k)); f.Op(0x47);
        Open(0x04);
        f.Get(1); Sync("Fail");
        End();
        foreach (var field in Compiler.SyncedFields(k))
        {
            int offset = c.FieldOffset(field);
            if (Compiler.Callback(field) is not { } name) { Take(field.Type, 0, offset); continue; }
            // aside first: the property takes it from there
            var set = Accessor(Compiler.CallbackProperty(field, name), get: false);
            int aside = f.Local(V.I32);
            f.I32(c.Types.Size(field.Type)); f.Call(c.Runtime("Heap", "Scratch")); f.Set(aside);
            Take(field.Type, aside, 0);
            f.Get(2);
            Open(0x04);
            var value = new MemPlace(this, field.Type, aside, 0);
            if (field.Type is IArrayTypeSymbol) // always a new one
            {
                f.Get(0); value.Load();
                f.Call(c.Overridable(set) ? c.Virtual(set) : c.Use(set).Func);
            }
            else
            {
                value.Load();
                new CallbackPlace(this, new MemPlace(this, field.Type, 0, offset), set).EndStore();
            }
            End();
        }
    }

    // Reads a value to the address in `at` plus offset.
    void Take(ITypeSymbol t, int at, int offset)
    {
        if (Types.IsStruct(t))
        {
            foreach (var x in Types.Fields(t)) Take(x.Type, at, offset + c.Types.Within(t, x).offset);
            return;
        }
        if (t is IArrayTypeSymbol a)
        {
            int n = f.Local(V.I32), array = f.Local(V.I32);
            f.Get(1); f.I32(Least(a.ElementType)); Sync("TakeCount"); f.Set(n);
            f.Get(2);
            Open(0x04);
            f.I32(0); f.Set(array);
            f.Get(n); f.I32(0); f.Op(0x4E);
            Open(0x04);
            NewArray(a, () => f.Get(n)); f.Set(array);
            End();
            f.Get(at); f.Get(array); f.Store32(offset);
            End();
            f.Get(n);
            Each(array, c.Types.Size(a.ElementType), e => Take(a.ElementType, e, 0));
            return;
        }
        if (t.SpecialType == SpecialType.System_String)
        {
            int s = f.Local(V.I32);
            f.Get(1); f.Get(2); Sync("TakeText"); f.Set(s);
            f.Get(2);
            Open(0x04);
            f.Get(at); f.Get(s); f.Store32(offset);
            End();
            return;
        }
        var leaf = c.Types.Of(t)[0];
        int from = f.Local(V.I32);
        Next(leaf.Size); f.Set(from);
        if (Types.Under(t).SpecialType == SpecialType.System_Boolean)
        {
            f.Get(from); f.Load(leaf.LoadOp, 0); f.I32(1); f.Op(0x4B);
            Open(0x04);
            f.Get(1); Sync("Fail");
            End();
        }
        f.Get(2);
        Open(0x04);
        f.Get(at); f.Get(from); f.Load(leaf.LoadOp, 0); f.Load(leaf.StoreOp, offset);
        End();
    }

    public void Scripts() => f.I32(world.Count);

    public void ObjectOf() => Table(i => world[i].Object);

    public void SyncKind() => Table(i => Compiler.SyncOf(world[i].Class));

    // The value of the script whose number is the parameter, 0 for every other number.
    void Table(Func<int, int> value)
    {
        for (int i = 0; i < world.Count; i++)
        {
            if (value(i) == 0) continue;
            f.Get(0); f.I32(i); f.Op(0x46);
            Open(0x04);
            f.I32(value(i)); f.Op(0x0F);
            End();
        }
        f.I32(0);
    }

    // One branch for each synced script, by the first parameter.
    void EachSynced(Action<int> one)
    {
        for (int i = 0; i < world.Count; i++)
        {
            if (Compiler.SyncOf(world[i].Class) == 0) continue;
            f.Get(0); f.I32(i); f.Op(0x46);
            Open(0x04);
            one(i);
            End();
        }
        f.Call(c.Runtime("Heap", "Collect"));
    }

    public void Save() => EachSynced(i =>
    {
        if (Message(i, "OnPreSerialization") is { } before) Tell(i, () => Call(i, before));
        int buffer = f.Local(V.I32);
        Sync("Writer"); f.Set(buffer);
        Instance(i); f.Get(buffer); f.Call(c.Coder(world[i].Class).Write);
        f.Get(buffer);
        f.I32(c.Memory.String($"{world[i].Class.Name}: synced fields over {MaxState} bytes are not sent"));
        Sync("Give");
    });

    // Parameters: the script and the number of bytes.
    public void LoadState()
    {
        Over(1, MaxState);
        EachSynced(i =>
        {
            var read = c.Coder(world[i].Class).Read;
            int buffer = f.Local(V.I32);
            f.Get(1); Sync("Reader"); f.Set(buffer);
            Instance(i); f.Get(buffer); f.I32(0); f.Call(read);
            f.Get(buffer); Sync("Done");
            Open(0x04);
            Instance(i); f.Get(buffer); f.I32(1); f.Call(read);
            if (Message(i, "OnDeserialization") is { } after) Tell(i, () => Call(i, after));
            End();
        });
    }

    // Returns where the parameter is above max, taken unsigned.
    void Over(int parameter, int max)
    {
        f.Get(parameter); f.I32(max); f.Op(0x4B);
        Open(0x04);
        f.Op(0x0F);
        End();
    }

    // Parameters: the script and the units of the name.
    public void Receive()
    {
        if (world.Count == 0) return;
        Over(0, world.Count - 1);
        Over(1, MaxName);
        int name = f.Local(V.I32);
        f.Get(1); Sync("Name"); f.Set(name);
        f.Get(0); f.I32(4); f.Op(0x6C); f.Load32(Memory.Roots);
        f.Get(name);
        f.Call(c.NetworkEvent());
        f.Call(c.Runtime("Heap", "Collect"));
    }

    // Parameters: the object and its new owner. Every script on it that has a method for it hears of it.
    public void Owned()
    {
        for (int i = 0; i < world.Count; i++)
        {
            if (world[i].Object == 0 || PlayerMessage(world[i], "OnOwnershipTransferred") is not { } m) continue;
            f.Get(0); f.I32(world[i].Object); f.Op(0x46);
            Open(0x04);
            Tell(i, () => CallWithPlayer(i, m));
            End();
        }
        f.Call(c.Runtime("Heap", "Collect"));
    }
}
