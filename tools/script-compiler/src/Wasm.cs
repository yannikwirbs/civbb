// The Wasm binary format, as much of it as the compiler needs.
using System.Text;

namespace Civbb.ScriptCompiler;

sealed class Bytes
{
    public readonly MemoryStream S = new();
    public void Op(byte op) => S.WriteByte(op);
    public void U(ulong v) { do { byte b = (byte)(v & 0x7F); v >>= 7; if (v != 0) b |= 0x80; S.WriteByte(b); } while (v != 0); }
    public void Signed(long v)
    {
        while (true)
        {
            byte b = (byte)(v & 0x7F); v >>= 7;
            if (v == 0 && (b & 0x40) == 0 || v == -1 && (b & 0x40) != 0) { S.WriteByte(b); return; }
            S.WriteByte((byte)(b | 0x80));
        }
    }
    public void Raw(byte[] b) => S.Write(b, 0, b.Length);
    public void Vector(byte[] b) { U((ulong)b.Length); Raw(b); }
    public void Name(string n) => Vector(Encoding.UTF8.GetBytes(n));
}

static class Wasm
{
    public const string ImportModule = "civbb:world@0";
    public const int MaxPages = 256; // the host's cap of 16 MiB

    static string Types(byte[] p, byte[] r) => Convert.ToHexString(p) + ":" + Convert.ToHexString(r);

    public static byte[] Write(IReadOnlyList<Func> funcs, IReadOnlyList<(string name, Func f)> exports, byte[] data)
    {
        var imports = funcs.Where(f => f.Imported).ToList();
        var own = funcs.Where(f => !f.Imported).ToList();
        var index = new Dictionary<Func, int>();
        foreach (var f in imports.Concat(own)) index[f] = index.Count;

        var types = new List<(byte[] p, byte[] r)>();
        var typeIds = new Dictionary<string, int>();
        int Type(byte[] p, byte[] r)
        {
            if (!typeIds.TryGetValue(Types(p, r), out var id)) { id = types.Count; types.Add((p, r)); typeIds[Types(p, r)] = id; }
            return id;
        }
        foreach (var f in imports.Concat(own)) Type(f.Params, f.Results);
        var code = own.Select(f => Body(f, index, Type)).ToList(); // may add block types

        var o = new Bytes();
        o.Raw(new byte[] { 0, 0x61, 0x73, 0x6D, 1, 0, 0, 0 });
        void Section(byte id, Bytes body) { o.Op(id); o.Vector(body.S.ToArray()); }

        var s = new Bytes();
        s.U((ulong)types.Count);
        foreach (var (p, r) in types) { s.Op(0x60); s.Vector(p); s.Vector(r); }
        Section(1, s);
        s = new Bytes();
        s.U((ulong)imports.Count);
        foreach (var f in imports) { s.Name(ImportModule); s.Name(f.Name); s.Op(0); s.U((ulong)Type(f.Params, f.Results)); }
        Section(2, s);
        s = new Bytes();
        s.U((ulong)own.Count);
        foreach (var f in own) s.U((ulong)Type(f.Params, f.Results));
        Section(3, s);
        s = new Bytes();
        s.U(1); s.Op(1); s.U((ulong)(data.Length + 65535) / 65536); s.U(MaxPages);
        Section(5, s);
        s = new Bytes();
        s.U((ulong)exports.Count + 1);
        s.Name("memory"); s.Op(2); s.U(0);
        foreach (var (name, f) in exports) { s.Name(name); s.Op(0); s.U((ulong)index[f]); }
        Section(7, s);
        s = new Bytes();
        s.U((ulong)code.Count);
        foreach (var c in code) s.Vector(c);
        Section(10, s);
        s = new Bytes();
        s.U(1); s.U(0); s.Op(0x41); s.Signed(0); s.Op(0x0B); s.Vector(data);
        Section(11, s);
        return o.S.ToArray();
    }

    static byte[] Body(Func f, Dictionary<Func, int> index, Func<byte[], byte[], int> type)
    {
        var b = new Bytes();
        var runs = new List<(int n, byte t)>();
        foreach (var t in f.Locals)
            if (runs.Count > 0 && runs[^1].t == t) runs[^1] = (runs[^1].n + 1, t); else runs.Add((1, t));
        b.U((ulong)runs.Count);
        foreach (var (n, t) in runs) { b.U((ulong)n); b.Op(t); }
        var open = new List<Label>();
        foreach (var i in f.Code)
        {
            b.Op(i.Op);
            switch (i.Op)
            {
                case 0x02 or 0x03 or 0x04:
                    if (i.Results == null || i.Results.Length == 0) b.Op(0x40);
                    else if (i.Results.Length == 1) b.Op(i.Results[0]);
                    else b.Signed(type(Array.Empty<byte>(), i.Results));
                    open.Add(i.Label);
                    break;
                case 0x0B: open.RemoveAt(open.Count - 1); break;
                case 0x0C or 0x0D: b.U((ulong)(open.Count - 1 - open.LastIndexOf(i.Label))); break;
                case 0x10: b.U((ulong)index[i.Target]); break;
                case 0x20 or 0x21 or 0x22: b.U((ulong)i.A); break;
                case >= 0x28 and <= 0x3E: b.U(0); b.U((ulong)i.A); break;
                case 0x3F or 0x40: b.Op(0); break;
                case 0x41: b.Signed((int)i.A); break;
                case 0x42: b.Signed(i.A); break;
                case 0x43: b.Raw(BitConverter.GetBytes((uint)i.A)); break;
                case 0x44: b.Raw(BitConverter.GetBytes(i.A)); break;
                case 0xFC:
                    b.U((ulong)i.A);
                    if (i.A == 10) { b.Op(0); b.Op(0); } // memory.copy
                    if (i.A == 11) b.Op(0);              // memory.fill
                    break;
            }
        }
        b.Op(0x0B);
        return b.S.ToArray();
    }
}
