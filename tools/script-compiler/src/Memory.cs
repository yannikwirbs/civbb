// The static data of a module: the runtime's words, the roots, type entries and string literals.
namespace Civbb.ScriptCompiler;

// Layout: [0,8) zero (so a null string reads as empty), 8 the string type, 12 number of roots, 16 heap top,
// 20 start of the heap in use, 24 bytes live after the last collection, 28 start of the heap, 32 the roots, then a
// byte for each of them: whether its Start has been called.
// A type entry is {element size (0: not an array), object size, class number (scripts from 1, below 0 strings, arrays and boxes, else 0), n, n offsets of addresses}; an object begins with its
// entry's address, an array or string has its length in the second word.
sealed class Memory
{
    public const int StringType = 8, RootCount = 12, Top = 16, From = 20, HeapBase = 28, Roots = 32;
    public const int StringKind = -1;

    readonly List<byte> data = new(new byte[Roots]);
    readonly Dictionary<string, int> entries = new();
    readonly Dictionary<string, int> strings = new(StringComparer.Ordinal);
    readonly int stringType;
    public readonly int Count; // of the roots

    public Memory(int roots)
    {
        Count = roots;
        data.AddRange(new byte[roots * 4 + (roots + 3) / 4 * 4]);
        Put(RootCount, roots);
        stringType = TypeEntry(2, 0, StringKind, Array.Empty<int>());
        Put(StringType, stringType);
    }

    void Put(int at, int v)
    {
        for (int i = 0; i < 4; i++) data[at + i] = (byte)(v >> (8 * i));
    }

    void Add(int v) { data.AddRange(new byte[4]); Put(data.Count - 4, v); }

    // A word of the runtime's own, zero at first.
    public int Word()
    {
        int at = data.Count;
        Add(0);
        return at;
    }

    public int TypeEntry(int element, int size, int number, IReadOnlyCollection<int> refs)
    {
        var key = element + " " + size + " " + number + " " + string.Join(",", refs);
        if (entries.TryGetValue(key, out var at)) return at;
        at = data.Count;
        Add(element); Add(size); Add(number); Add(refs.Count);
        foreach (var r in refs) Add(r);
        return entries[key] = at;
    }

    // The address of a literal. It is never moved: it lies below the heap.
    public int String(string s)
    {
        if (strings.TryGetValue(s, out var at)) return at;
        at = data.Count;
        Add(stringType); Add(s.Length);
        foreach (var c in s) { data.Add((byte)c); data.Add((byte)(c >> 8)); }
        while (data.Count % 4 != 0) data.Add(0);
        return strings[s] = at;
    }

    public byte[] Finish()
    {
        while (data.Count % 16 != 0) data.Add(0);
        Put(HeapBase, data.Count);
        Put(Top, data.Count);
        Put(From, data.Count);
        return data.ToArray();
    }
}
