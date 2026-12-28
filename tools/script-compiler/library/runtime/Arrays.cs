// Array.Copy between arrays of one type, over their bytes.
using static Civbb.Runtime.Intrinsics;

namespace Civbb.Runtime
{
    static class Arrays
    {
        // Both arrays by address, not null; `size` is one element's. False where the range does not fit: nothing is written then.
        public static bool Copy(int from, int fromAt, int to, int toAt, int count, int size)
        {
            if (count < 0 || fromAt < 0 || toAt < 0 || count > Load(from + 4) - fromAt || count > Load(to + 4) - toAt) return false;
            Intrinsics.Copy(to + 8 + toAt * size, from + 8 + fromAt * size, count * size);
            return true;
        }

        public static bool CopyFirst(int from, int to, int count, int size) => Copy(from, 0, to, 0, count, size);
    }
}
