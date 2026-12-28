// The small scene both sides of a comparison run in: objects 1 to 6, and a trace of everything a script did to them.
using System.Numerics;
using System.Text;

namespace Civbb.ScriptCompiler.Tests;

public sealed partial class Scene
{
    sealed class Node { public Vector3 P; public Quaternion R = Quaternion.Identity; public Vector3 S = Vector3.One; public int Parent; public bool Active = true; }

    readonly Dictionary<int, Node> nodes = new();
    // the kinds of ADR 0291 each object has
    static readonly Dictionary<int, int> Kinds = new() { [2] = 0b101, [3] = 0b10, [4] = 0b11111000, [5] = 0b1100000000, [6] = 0b110000000000 };
    // the kind of each asset, as asset_kind numbers them: material, mesh, texture, clip
    static readonly Dictionary<int, int> AssetKinds = new() { [0x40000001] = 1, [0x40000002] = 2, [0x40000003] = 3, [0x40000004] = 4 };
    // by (object or material, property or name), what has been written
    readonly Dictionary<(int, int), float> numbers = new();
    readonly Dictionary<(int, int), Vector3> vectors = new();
    readonly Dictionary<(int, int), int> assets = new();
    readonly Dictionary<(int, int), string> texts = new();
    readonly Dictionary<(int, int), float> shapes = new();
    readonly Dictionary<(int, int), float> materialNumbers = new();
    readonly Dictionary<(int, int), object[]> materialVectors = new();
    readonly Dictionary<(int, int), int> materialAssets = new();
    readonly Dictionary<string, int> names = new(StringComparer.Ordinal);
    public readonly List<string> Trace = new();
    public readonly List<string> Logs = new();
    public byte[] Saved, Incoming; // what state handed over, what read_state gives
    int frame;
    uint random = 0x9E3779B9;

    public Scene()
    {
        for (int i = 1; i <= 6; i++)
            nodes[i] = new Node { P = new(i, 0.5f * i, -i), R = Quaternion.CreateFromYawPitchRoll(i * 0.3f, i * 0.1f, 0.2f), S = new(1f, i, 0.5f), Parent = i is 2 or 3 ? i - 1 : 0 };
    }

    public void NextFrame() => frame++;

    // An object beyond the six.
    public void Place(int h) => nodes[h] = new Node();

    // What a hand does, from outside the scripts.
    public void Hold(int h, int player, int hand)
    {
        numbers[(h, 23)] = player;
        numbers[(h, 24)] = hand;
    }

    static object[] V(Vector3 v) => new object[] { v.X, v.Y, v.Z };
    static object[] Q(Quaternion q) => new object[] { q.X, q.Y, q.Z, q.W };
    static object[] One(object x) => new[] { x };
    static readonly object[] None = Array.Empty<object>();
    static string Show(object x) => x is float f ? BitConverter.SingleToInt32Bits(f).ToString("X8") : x.ToString();

    Vector3 ToWorld(int h, Vector3 v, bool point)
    {
        for (; h != 0; h = nodes[h].Parent) v = Vector3.Transform(v * nodes[h].S, nodes[h].R) + (point ? nodes[h].P : Vector3.Zero);
        return v;
    }

    Vector3 ToLocal(int h, Vector3 v, bool point)
    {
        if (h == 0) return v;
        v = ToLocal(nodes[h].Parent, v, point);
        return Vector3.Transform(v - (point ? nodes[h].P : Vector3.Zero), Quaternion.Conjugate(nodes[h].R)) / nodes[h].S;
    }

    Quaternion Rotation(int h)
    {
        var q = Quaternion.Identity;
        for (; h != 0; h = nodes[h].Parent) q = nodes[h].R * q;
        return q;
    }

    public string Text(int h, int property) => texts.GetValueOrDefault((h, property), "");

    // The defaults of ADR 0291's table that are not 0.
    static float Number(int property) => property is 0 or 1 or 4 or 5 or 19 ? 1f : property == 10 ? 0.5f : 0f;

    // What goes to no object of the scene: assets, names and material values.
    object[] Other(string name, object[] a)
    {
        (int, int) Key() => ((int)a[0], (int)a[1]);
        switch (name)
        {
            case "asset_kind": return One(AssetKinds.GetValueOrDefault((int)a[0]));
            case "name_id":
                if (!names.TryGetValue((string)a[0], out var id)) names[(string)a[0]] = id = names.Count + 1;
                return One(id);
            case "material_number": return One(materialNumbers.GetValueOrDefault(Key()));
            case "material_vector": return materialVectors.GetValueOrDefault(Key()) ?? new object[] { 0f, 0f, 0f, 0f };
            case "material_asset": return One(materialAssets.GetValueOrDefault(Key()));
            case "set_material_number": materialNumbers[Key()] = (float)a[2]; return None;
            case "set_material_vector": materialVectors[Key()] = a[2..]; return None;
            case "set_material_asset": materialAssets[Key()] = (int)a[2]; return None;
            case "set_material_matrix": case "play_at": return None;
        }
        return null;
    }

    // What the components of an object hold.
    object[] Component(string name, object[] a)
    {
        int h = (int)a[0];
        int At() => (int)a[1];
        switch (name)
        {
            case "component": return One((Kinds.GetValueOrDefault(h) & At()) != 0 ? h : 0);
            case "get_number": return One(numbers.TryGetValue((h, At()), out var x) ? x : Number(At()));
            case "set_number": numbers[(h, At())] = (float)a[2]; return None;
            case "get_vector": return V(vectors.TryGetValue((h, At()), out var v) ? v : At() == 14 ? Vector3.One : Vector3.Zero);
            case "set_vector": vectors[(h, At())] = new((float)a[2], (float)a[3], (float)a[4]); return None;
            case "get_asset": return One(assets.GetValueOrDefault((h, At())));
            case "set_asset": assets[(h, At())] = (int)a[2]; return None;
            case "text_length": return One(Text(h, At()).Length);
            case "set_text": texts[(h, At())] = (string)a[2]; return None;
            case "blend_shape": return One(shapes.GetValueOrDefault((h, At())));
            case "set_blend_shape": shapes[(h, At())] = (float)a[2]; return None;
            case "play": case "stop": case "play_one_shot": case "render_probe": case "drop": return None;
        }
        return null;
    }

    // One import of api.txt; text arrives as a string.
    public object[] Call(string name, object[] a)
    {
        if (name is "log" or "play" or "drop" || new[] { "set_", "play_", "stop", "render_", "pulse", "send", "request_state" }.Any(name.StartsWith)) Trace.Add(name + " " + string.Join(" ", a.Select(Show)));
        if (name.StartsWith("math_"))
        {
            double x = (double)a[0], y = a.Length > 1 ? (double)a[1] : 0;
            return One(name[5..] switch
            {
                "sin" => Math.Sin(x), "cos" => Math.Cos(x), "tan" => Math.Tan(x), "asin" => Math.Asin(x), "acos" => Math.Acos(x),
                "atan" => Math.Atan(x), "atan2" => Math.Atan2(x, y), "exp" => Math.Exp(x), "log" => Math.Log(x), "log10" => Math.Log10(x),
                "pow" => Math.Pow(x, y), _ => throw new InvalidOperationException(name)
            });
        }
        switch (name)
        {
            case "log": Logs.Add((string)a[0]); return None;
            case "time_delta": return One(0.0111f + frame * 1e-5f);
            case "time_since_load": return One(frame * 0.0111f);
            case "random": random ^= random << 13; random ^= random >> 17; random ^= random << 5; return One(unchecked((int)random));
            case "key": return One(((int)a[0] + frame) % 8);
            case "button": return One((((string)a[0]).Length + frame) % 8);
            case "axis": return One(((string)a[0]).Length * 0.1f - frame * 0.01f);
        }
        if ((Other(name, a) ?? Player(name, a) ?? Component(name, a)) is { } known) return known;
        int h = (int)a[0];
        var n = nodes[h];
        Vector3 v() => new((float)a[1], (float)a[2], (float)a[3]);
        Quaternion q() => new((float)a[1], (float)a[2], (float)a[3], (float)a[4]);
        switch (name)
        {
            case "local_position": return V(n.P);
            case "local_rotation": return Q(n.R);
            case "local_scale": return V(n.S);
            case "position": return V(ToWorld(n.Parent, n.P, true));
            case "rotation": return Q(Rotation(h));
            case "set_local_position": n.P = v(); return None;
            case "set_local_rotation": n.R = q(); return None;
            case "set_local_scale": n.S = v(); return None;
            case "set_position": n.P = ToLocal(n.Parent, v(), true); return None;
            case "set_rotation": n.R = Quaternion.Conjugate(Rotation(n.Parent)) * q(); return None;
            case "point_to_world": return V(ToWorld(h, v(), true));
            case "point_to_local": return V(ToLocal(h, v(), true));
            case "vector_to_world": return V(ToWorld(h, v(), false));
            case "vector_to_local": return V(ToLocal(h, v(), false));
            case "parent": return One(n.Parent);
            case "active": return One(n.Active ? 1 : 0);
            case "set_active": n.Active = (int)a[1] != 0; return None;
            case "active_in_scene":
                for (; h != 0; h = nodes[h].Parent) if (!nodes[h].Active) return One(0);
                return One(1);
        }
        throw new InvalidOperationException("no import " + name);
    }

    // What happened, then every object as it is, floats as bits.
    public List<string> Dump()
    {
        var d = new List<string>(Trace);
        foreach (var (h, n) in nodes)
            d.Add($"object {h}: {string.Join(" ", V(n.P).Concat(Q(n.R)).Concat(V(n.S)).Select(Show))} {n.Active}");
        return d;
    }
}
