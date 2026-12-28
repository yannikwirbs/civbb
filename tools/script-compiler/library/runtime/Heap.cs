// The allocator and the copying collector. The fixed addresses are those of src/Memory.cs.
using static Civbb.Runtime.Intrinsics;

namespace Civbb.Runtime
{
    static class Heap
    {
        const int Top = 16, From = 20, Live = 24, HeapBase = 28, Roots = 32, RootCount = 12;
        const int Max = 0x1000000, Threshold = 0x40000;

        static int Raw(int size)
        {
            int p = Load(Top);
            if ((uint)size > (uint)(Max - p)) Trapper.At("out of memory");
            int end = p + size;
            int have = MemorySize() << 16;
            if (end > have && Grow((end - have + 65535) >> 16) == -1) Trapper.At("out of memory");
            Store(Top, end);
            return p;
        }

        public static int Object(int type, int size)
        {
            int p = Raw(size);
            Fill(p, 0, size);
            Store(p, type);
            return p;
        }

        public static int Array(int type, int element, int length)
        {
            if ((uint)length > (uint)(Max / element)) Trapper.At("array too large");
            int p = Object(type, (8 + length * element + 3) & ~3);
            Store(p + 4, length);
            return p;
        }

        // Bytes that nothing holds: gone at the next collection.
        public static int Scratch(int size) => Raw((size + 3) & ~3);

        // Only between calls: then no address is on the stack or in a local, and the roots are all there is. update is
        // never called from inside itself (the host does not re-enter a module), so this holds.
        public static void Collect()
        {
            int from = Load(From), top = Load(Top);
            int limit = Load(Live) * 2;
            if (limit < Threshold) limit = Threshold;
            if (top - from < limit) return;
            // below what is in use if all of it would fit there, else above it
            int to = (uint)(Load(HeapBase) + (top - from)) <= (uint)from ? Load(HeapBase) : top;
            Store(Top, to);
            int roots = Load(RootCount);
            for (int i = 0; i < roots; i++) Forward(Roots + i * 4, from, top);
            int scan = to;
            while (scan < Load(Top)) scan = Scan(scan, from, top);
            Store(From, to);
            Store(Live, Load(Top) - to);
        }

        static int Size(int p, int type)
        {
            int element = Load(type);
            return element == 0 ? Load(type + 4) : (8 + Load(p + 4) * element + 3) & ~3;
        }

        // The address in the word `slot` follows its object into the new half.
        static void Forward(int slot, int from, int top)
        {
            int p = Load(slot);
            if (p < from || p >= top) return; // null, a literal, or already new
            int header = Load(p);
            if ((header & 1) != 0) { Store(slot, header & ~1); return; }
            int size = Size(p, header);
            int q = Raw(size);
            Copy(q, p, size);
            Store(p, q | 1);
            Store(slot, q);
        }

        static int Scan(int p, int from, int top)
        {
            int type = Load(p);
            int element = Load(type), refs = Load(type + 12);
            if (refs != 0)
            {
                int n = element == 0 ? 1 : Load(p + 4);
                int first = element == 0 ? p : p + 8;
                for (int i = 0; i < n; i++)
                    for (int k = 0; k < refs; k++)
                        Forward(first + i * element + Load(type + 16 + k * 4), from, top);
            }
            return p + Size(p, type);
        }
    }

    static class Trapper
    {
        // Says where, then ends the actor.
        public static void At(string what)
        {
            UnityEngine.Host.Log(what);
            Trap();
        }
    }
}
