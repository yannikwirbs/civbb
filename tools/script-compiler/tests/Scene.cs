// The small scene both sides of a comparison run in: objects 1 to 6, and a trace of everything a script did to them.
using System.Numerics;
using System.Text;

namespace Civbb.ScriptCompiler.Tests;

public sealed class Scene
{
    sealed class Node { public Vector3 P; public Quaternion R = Quaternion.Identity; public Vector3 S = Vector3.One; public int Parent; public bool Active = true; }

    readonly Dictionary<int, Node> nodes = new();
    public readonly List<string> Trace = new();
    public readonly List<string> Logs = new();
    int frame;
    uint random = 0x9E3779B9;

    public Scene()
    {
        for (int i = 1; i <= 6; i++)
            nodes[i] = new Node { P = new(i, 0.5f * i, -i), R = Quaternion.CreateFromYawPitchRoll(i * 0.3f, i * 0.1f, 0.2f), S = new(1f, i, 0.5f), Parent = i is 2 or 3 ? i - 1 : 0 };
    }

    public void NextFrame() => frame++;

    static object[] V(Vector3 v) => new object[] { v.X, v.Y, v.Z };
    static object[] Q(Quaternion q) => new object[] { q.X, q.Y, q.Z, q.W };
    static object[] One(object x) => new[] { x };
    static readonly object[] None = Array.Empty<object>();
    static string Text(object x) => x is float f ? BitConverter.SingleToInt32Bits(f).ToString("X8") : x.ToString();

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

    // One import of api.txt; text arrives as a string.
    public object[] Call(string name, object[] a)
    {
        if (name.StartsWith("set_") || name == "log") Trace.Add(name + " " + string.Join(" ", a.Select(Text)));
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
            d.Add($"object {h}: {string.Join(" ", V(n.P).Concat(Q(n.R)).Concat(V(n.S)).Select(Text))} {n.Active}");
        return d;
    }
}
