// The bytes of synced fields and what a script sends to the others (ADR 0297).
using static Civbb.Runtime.Intrinsics;

namespace Civbb.Runtime
{
    static class Sync
    {
        // A buffer nothing holds: the place in it, its end, whether something did not fit, 8 spare bytes for that, the bytes.
        const int Pos = 0, End = 4, Failed = 8, Spare = 12, Data = 20, Max = 8192;
        const int Roots = 32, RootCount = 12; // src/Memory.cs

        static int Buffer(int length)
        {
            int b = Heap.Scratch(Data + length);
            Store(b + Pos, 0);
            Store(b + End, length);
            Store(b + Failed, 0);
            return b;
        }

        public static int Writer() => Buffer(Max);

        // The host's bytes, at most Max of them.
        public static int Reader(int length)
        {
            int b = Buffer(length);
            UnityEngine.Host.ReadState(b + Data);
            return b;
        }

        public static void Fail(int b) => Store(b + Failed, 1);

        // Where the next n bytes are; when they do not fit, or something did not before, zeros that lead nowhere.
        public static int Next(int b, int n)
        {
            int p = Load(b + Pos);
            if (Load(b + Failed) != 0 || n > Load(b + End) - p)
            {
                Fail(b);
                Store(b + Spare, 0);
                Store(b + Spare + 4, 0);
                return b + Spare;
            }
            Store(b + Pos, p + n);
            return b + Data + p;
        }

        // The length of a string or an array, whose elements take at least `size` bytes: written, and how many to write.
        public static int PutCount(int b, int address, int size)
        {
            if (address == 0)
            {
                Store16(Next(b, 2), 0xFFFF);
                return 0;
            }
            int n = Load(address + 4);
            if (n >= 0xFFFF || n > (Load(b + End) - Load(b + Pos) - 2) / size)
            {
                Fail(b);
                return 0;
            }
            Store16(Next(b, 2), n);
            return n;
        }

        public static void PutText(int b, string s)
        {
            int a = Address(s);
            int n = PutCount(b, a, 2);
            if (n != 0) Copy(Next(b, n * 2), a + 8, n * 2);
        }

        // -1 for null; 0 when what is left cannot hold that many, so that nothing is allocated for them.
        public static int TakeCount(int b, int size)
        {
            int n = Load16(Next(b, 2));
            if (Load(b + Failed) != 0) return 0;
            if (n == 0xFFFF) return -1;
            if (n > (Load(b + End) - Load(b + Pos)) / size)
            {
                Fail(b);
                return 0;
            }
            return n;
        }

        public static string TakeText(int b, bool make)
        {
            int n = TakeCount(b, 2);
            if (n < 0) return null;
            int from = Next(b, n * 2);
            if (!make) return null;
            int p = Strings.New(n);
            Copy(p + 8, from, n * 2);
            return String(p);
        }

        // Whether all of it parsed, to the end; the next read starts over.
        public static bool Done(int b)
        {
            bool all = Load(b + Failed) == 0 && Load(b + Pos) == Load(b + End);
            Store(b + Pos, 0);
            return all;
        }

        public static void Give(int b, string tooLong)
        {
            if (Load(b + Failed) != 0) UnityEngine.Host.Log(tooLong);
            else UnityEngine.Host.State(b + Data, Load(b + Pos));
        }

        // The name of a network event, in units.
        public static string Name(int length)
        {
            int p = Strings.New(length);
            UnityEngine.Host.ReadState(p + 8);
            return String(p);
        }

        // The number of the script at that address: each has a root, the last root is the statics' object.
        static int Number(int script)
        {
            int n = Load(RootCount) - 1;
            for (int i = 0; i < n; i++)
                if (Load(Roots + i * 4) == script) return i;
            return -1;
        }

        public static void Request(int from) => UnityEngine.Host.RequestState(Number(from));

        public static void Send(int from, int target, string name) => UnityEngine.Host.Network(Number(from), target, name);
    }
}
