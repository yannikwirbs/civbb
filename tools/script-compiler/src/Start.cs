// The exports: start makes the instances, gives them their values and calls Start; update calls FixedUpdate, then Update, then
// LateUpdate, then PostLateUpdate; event calls what the player did to an object; player_event says who joined or left; wants says which events an
// object has a method for. These calls are only on active objects, and Start once, before the first of them. OnEnable and
// OnDisable follow whether the object is active: before the Starts, at the start of update and after each SetActive (ADR 0301).
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

sealed partial class Body
{
    const int Asset = 0x40000000; // an asset's handle is this bit and its number

    static int Root(int i) => Memory.Roots + 4 * i;

    // Pushes the address of instance i.
    void Instance(int i) { f.I32(Root(i)); f.Load32(); }

    // The address of the object of all static fields, in a local.
    int Statics()
    {
        int a = f.Local(V.I32);
        f.I32(Root(world.Count)); f.Load32(); f.Set(a);
        return a;
    }

    public void Start(Dictionary<INamedTypeSymbol, (int type, int size)> layouts, List<IFieldSymbol> statics,
        (int type, int size) shared, Action<Action> guard)
    {
        f.I32(Root(world.Count));
        f.I32(shared.type); f.I32(shared.size);
        f.Call(c.Runtime("Heap", "Object"));
        f.Store32();
        for (int i = 0; i < world.Count; i++)
        {
            var (type, size) = layouts[world[i].Class];
            f.I32(Root(i));
            f.I32(type); f.I32(size);
            f.Call(c.Runtime("Heap", "Object"));
            f.Store32();
            Instance(i); f.I32(world[i].Object); f.Store32(4);
        }
        int statically = Statics();
        foreach (var field in statics) Initialize(field, statically, guard);
        for (int i = 0; i < world.Count; i++)
        {
            int self = f.Local(V.I32);
            Instance(i); f.Set(self);
            var fields = Compiler.ScriptFields(world[i].Class).ToList();
            // initialisers of a class before those of its base, as C# runs them
            foreach (var field in Compiler.Chain(world[i].Class).SelectMany(Types.Fields)) Initialize(field, self, guard);
            var script = world[i].Class.Name;
            foreach (var (name, value) in world[i].Fields.OrderBy(p => p.Key, StringComparer.Ordinal))
                guard(() =>
                {
                    var field = fields.LastOrDefault(x => x.Name == name); // a derived class hides
                    if (field == null || !ScriptCompiler.World.Serialized(field))
                        throw ScriptCompiler.World.Fail(worldPath, $"{script} has no inspector field {name}");
                    Value(field.Type, self, c.FieldOffset(field), value, script + "." + name);
                });
            // an array in the inspector is never null
            foreach (var field in fields.Where(x => x.Type is IArrayTypeSymbol && ScriptCompiler.World.Serialized(x)))
            {
                f.Get(self); f.Load32(c.FieldOffset(field)); f.Op(0x45);
                Open(0x04);
                f.Get(self);
                NewArray((IArrayTypeSymbol)field.Type, () => f.I32(0));
                f.Store32(c.FieldOffset(field));
                End();
            }
        }
        if (c.Switches) f.Call(c.Switched());
        foreach (int i in Ordered())
            if (Message(i, "Start") is { } m) WhenActive(i, () => Begin(i, m));
        f.Call(c.Runtime("Heap", "Collect"));
    }

    // Runs the field's initialiser, if it has one, on the object in `of`.
    void Initialize(IFieldSymbol field, int of, Action<Action> guard)
    {
        if (Initializer(field) is not { } init) return;
        guard(() =>
        {
            if (c.Model(init).GetOperation(init) is not ISymbolInitializerOperation fi) throw CompileError.At(init.GetLocation(), "initializer not bound");
            var place = new MemPlace(this, field.Type, of, c.FieldOffset(field));
            place.BeginStore();
            Expr(fi.Value);
            place.EndStore();
        });
    }

    // The initialiser of a field, or of the property it backs.
    static EqualsValueClauseSyntax Initializer(IFieldSymbol field) =>
        (field.AssociatedSymbol ?? field).DeclaringSyntaxReferences.FirstOrDefault()?.GetSyntax() switch
        {
            VariableDeclaratorSyntax v => v.Initializer,
            PropertyDeclarationSyntax p => p.Initializer,
            _ => null
        };

    // The root that holds the delayed events.
    int Queue => Root(world.Count + 1);

    // What is due runs before the Updates. It is taken out of the queue first, so what it sends waits for the next one.
    void RunDelayed()
    {
        int e = f.Local(V.I32);
        f.I32(Queue); f.Call(c.Runtime("Later", "Take")); f.Set(e);
        var exit = Open(0x02);
        var top = Open(0x03);
        f.Get(e); f.Op(0x45); BrIf(exit);
        f.Get(e); f.Load32(8); f.Get(e); f.Load32(12); f.Call(c.CustomEvent());
        f.Get(e); f.Load32(4); f.Set(e);
        Br(top);
        End();
        End();
    }

    // The scripts' numbers in the order their messages run: by DefaultExecutionOrder, then as in world.json.
    IEnumerable<int> Ordered() => Enumerable.Range(0, world.Count).OrderBy(i => Compiler.Chain(world[i].Class)
        .SelectMany(t => t.GetAttributes())
        .FirstOrDefault(a => a.AttributeClass.ToDisplayString() == "UnityEngine.DefaultExecutionOrder")
        ?.ConstructorArguments[0].Value as int? ?? 0);

    // Tells every script whose object is now active, or no longer, unlike what it was told last.
    public void Switched()
    {
        foreach (int i in Ordered())
        {
            var on = Message(i, "OnEnable");
            var off = Message(i, "OnDisable");
            if (on == null && off == null) continue;
            int told = c.Memory.Word(), now = f.Local(V.I32);
            if (world[i].Object == 0) f.I32(1);
            else { f.I32(world[i].Object); f.Call(c.HostImport("ActiveInScene")); }
            f.Set(now);
            f.Get(now); f.I32(told); f.Load(0x2D, 0); f.Op(0x47);
            Open(0x04);
            f.I32(told); f.Get(now); f.Load(0x3A, 0); // first, so that a SetActive in the handler finds it told
            f.Get(now);
            Open(0x04);
            if (on != null) Call(i, on);
            Else();
            if (off != null) Call(i, off);
            End();
            End();
        }
    }

    public void Update()
    {
        if (c.Switches) f.Call(c.Switched());
        foreach (int i in Ordered())
            if (Message(i, "FixedUpdate") is { } step) Tell(i, () => Call(i, step));
        if (c.Delayed) RunDelayed();
        foreach (int i in Ordered())
        {
            var start = Message(i, "Start");
            var update = Message(i, "Update");
            if (update != null)
                WhenActive(i, () =>
                {
                    if (start != null) { NotStarted(i); Begin(i, start); End(); }
                    Call(i, update);
                });
            else if (start != null)
            {
                NotStarted(i);
                WhenActive(i, () => Begin(i, start));
                End();
            }
        }
        foreach (var name in new[] { "LateUpdate", "PostLateUpdate" })
            foreach (int i in Ordered())
                if (Message(i, name) is { } late) Tell(i, () => Call(i, late));
        f.Call(c.Runtime("Heap", "Collect"));
    }

    // The events, by the number the host gives them (Event in crates/script-host/src/actor.rs).
    public static readonly string[] Events = { "Interact", "OnPickup", "OnDrop", "OnPickupUseDown", "OnPickupUseUp" };

    // Parameters: the event's number and the object's. Every script on the object that has a method for it gets it.
    public void Event()
    {
        for (int e = 0; e < Events.Length; e++)
        {
            var name = Events[e];
            if (!world.Any(i => Message(i, name) != null)) continue;
            f.Get(0); f.I32(e); f.Op(0x46);
            Open(0x04);
            for (int i = 0; i < world.Count; i++)
            {
                if (world[i].Object == 0 || Message(i, name) is not { } m) continue;
                f.Get(1); f.I32(world[i].Object); f.Op(0x46);
                Open(0x04);
                Tell(i, () => Call(i, m));
                End();
            }
            End();
        }
        f.Call(c.Runtime("Heap", "Collect"));
    }

    // The events of players, by their number (ADR 0295).
    public static readonly string[] PlayerEvents = { "OnPlayerJoined", "OnPlayerLeft" };

    public static IMethodSymbol PlayerMessage(Instance i, string name) => Compiler.Chain(i.Class).SelectMany(t => t.GetMembers(name))
        .OfType<IMethodSymbol>().FirstOrDefault(m => Compiler.IsMessage(m, name, "VRC.SDKBase.VRCPlayerApi"));

    // Parameters: the event's number and the player's. Every script that has a method for it gets it.
    public void PlayerEvent()
    {
        for (int e = 0; e < PlayerEvents.Length; e++)
        {
            var name = PlayerEvents[e];
            if (!world.Any(i => PlayerMessage(i, name) != null)) continue;
            f.Get(0); f.I32(e); f.Op(0x46);
            Open(0x04);
            for (int i = 0; i < world.Count; i++)
            {
                if (PlayerMessage(world[i], name) is not { } m) continue;
                Tell(i, () => CallWithPlayer(i, m));
            }
            End();
        }
        f.Call(c.Runtime("Heap", "Collect"));
    }

    // On an active object, after Start if that has not run yet.
    void Tell(int i, Action call) => WhenActive(i, () =>
    {
        if (Message(i, "Start") is { } start) { NotStarted(i); Begin(i, start); End(); }
        call();
    });

    // The player is the second parameter.
    void CallWithPlayer(int i, IMethodSymbol m)
    {
        Instance(i);
        f.Get(1);
        f.Call(c.Use(m).Func);
    }

    // Parameter: the object's number. Gives bit e for event e if a script on it, active or not, has a method for it.
    public void Wants()
    {
        foreach (var on in world.Where(i => i.Object != 0).GroupBy(i => i.Object))
        {
            int bits = 0;
            for (int e = 0; e < Events.Length; e++)
                if (on.Any(i => Message(i, Events[e]) != null)) bits |= 1 << e;
            if (bits == 0) continue;
            f.Get(0); f.I32(on.Key); f.Op(0x46);
            Open(0x04);
            f.I32(bits); f.Op(0x0F);
            End();
        }
        f.I32(0);
    }

    IMethodSymbol Message(int i, string name) => Message(world[i], name);

    // The most derived method of that name, private ones too, and only that one.
    public static IMethodSymbol Message(Instance i, string name) => Compiler.Chain(i.Class).SelectMany(t => t.GetMembers(name))
        .OfType<IMethodSymbol>().FirstOrDefault(m => Compiler.IsMessage(m, name));

    // The byte that says whether instance i has started.
    int Started(int i) => Root(c.Memory.Count) + i;

    void Call(int i, IMethodSymbol m)
    {
        Instance(i);
        f.Call(c.Use(m).Func);
    }

    void Begin(int i, IMethodSymbol start)
    {
        f.I32(Started(i)); f.I32(1); f.Load(0x3A, 0);
        Call(i, start);
    }

    void NotStarted(int i)
    {
        f.I32(Started(i)); f.Load(0x2D, 0); f.Op(0x45);
        Open(0x04);
    }

    // The host is asked whether the object of instance i is active; no object always is.
    void WhenActive(int i, Action then)
    {
        if (world[i].Object == 0) { then(); return; }
        f.I32(world[i].Object); f.Call(c.HostImport("ActiveInScene"));
        Open(0x04);
        then();
        End();
    }

    // Stores an inspector value of type t at the address in `at` plus offset.
    void Value(ITypeSymbol t, int at, int offset, JsonElement v, string what)
    {
        CompileError Bad() => ScriptCompiler.World.Fail(worldPath, $"{what}: {v.GetRawText()} is no {t.ToDisplayString()}");
        try
        {
            if (Types.IsStruct(t))
            {
                if (v.ValueKind != JsonValueKind.Object) throw Bad();
                foreach (var p in v.EnumerateObject())
                {
                    var field = Types.Fields(t).FirstOrDefault(x => x.Name == p.Name) ?? throw Bad();
                    Value(field.Type, at, offset + c.Types.Within(t, field).offset, p.Value, what + "." + p.Name);
                }
                return;
            }
            if (v.ValueKind == JsonValueKind.Null)
            {
                if (c.Types.Of(t)[0].T != V.I32 || Types.Under(t).SpecialType is not (SpecialType.None or SpecialType.System_String)
                    && t is not IArrayTypeSymbol) throw Bad();
                return; // memory is zero, or the initialiser's value stays only when nothing is said
            }
            var leaf = c.Types.Of(t)[0];
            f.Get(at);
            if (t is IArrayTypeSymbol array)
            {
                if (v.ValueKind != JsonValueKind.Array) throw Bad();
                NewArray(array, () => f.I32(v.GetArrayLength()));
                int a = f.Local(V.I32);
                f.Tee(a);
                f.Store32(offset);
                int size = c.Types.Size(array.ElementType), k = 0;
                foreach (var e in v.EnumerateArray())
                    Value(array.ElementType, a, 8 + size * k++, e, $"{what}[{k - 1}]");
                return;
            }
            switch (Types.Under(t).SpecialType)
            {
                case SpecialType.System_Boolean: f.I32(v.GetBoolean() ? 1 : 0); break;
                case SpecialType.System_SByte: f.I32(v.GetSByte()); break;
                case SpecialType.System_Byte: f.I32(v.GetByte()); break;
                case SpecialType.System_Int16: f.I32(v.GetInt16()); break;
                case SpecialType.System_UInt16: f.I32(v.GetUInt16()); break;
                case SpecialType.System_Char:
                    var s = v.GetString();
                    if (s.Length != 1) throw Bad();
                    f.I32(s[0]);
                    break;
                case SpecialType.System_Int32: f.I32(v.GetInt32()); break;
                case SpecialType.System_UInt32: f.I32(unchecked((int)v.GetUInt32())); break;
                case SpecialType.System_Int64: f.I64(v.GetInt64()); break;
                case SpecialType.System_UInt64: f.I64(unchecked((long)v.GetUInt64())); break;
                case SpecialType.System_Single: f.F32((float)v.GetDouble()); break;
                case SpecialType.System_String: f.I32(c.Memory.String(v.GetString())); break;
                default:
                    if (Types.IsEngine(t))
                    {
                        // a field of type UnityEngine.Object takes either
                        if (Types.IsAsset(t) || t.ToDisplayString() == "UnityEngine.Object" && v.TryGetProperty("asset", out _))
                        {
                            int n = v.GetProperty("asset").GetInt32();
                            if (n < 1 || n >= Asset) throw Bad();
                            f.I32(Asset + n);
                        }
                        else f.I32(v.GetProperty("object").GetInt32());
                    }
                    else
                    {
                        int k = v.GetProperty("script").GetInt32();
                        if (k < 0 || k >= world.Count || !Compiler.IsA(world[k].Class, t)) throw Bad();
                        Instance(k);
                    }
                    break;
            }
            f.Load(leaf.StoreOp, offset);
        }
        catch (Exception e) when (e is InvalidOperationException or FormatException or KeyNotFoundException) { throw Bad(); }
    }
}
