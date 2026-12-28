// `is`, `as` and casts between scripts: a class and those derived from it have the numbers from `first` to `first + span`.
using static Civbb.Runtime.Intrinsics;

namespace Civbb.Runtime
{
    static class Classes
    {
        // The third word of an object's type entry is its class number (src/Memory.cs).
        public static bool Is(int address, int first, int span) => address != 0 && (uint)(Load(Load(address) + 8) - first) <= (uint)span;
    }
}
