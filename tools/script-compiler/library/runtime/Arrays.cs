// Array.Copy between arrays of one type and Array.IndexOf, over their bytes.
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

        // The place of a value of `size` bytes (1, 2 or 4), or -1. The word around an element always lies inside the array's object.
        public static int IndexOf(int array, int value, int start, int count, int size)
        {
            Need(Load(array + 4), start, count);
            int mask = size == 4 ? -1 : (1 << 8 * size) - 1;
            for (int i = start; i < start + count; i++)
            {
                int p = array + 8 + i * size;
                if ((Load(p & ~3) >> 8 * (p & 3) & mask) == (value & mask)) return i;
            }
            return -1;
        }

        public static int IndexOfText(string[] array, string value, int start, int count)
        {
            Need(array.Length, start, count);
            for (int i = start; i < start + count; i++)
                if (Strings.Equal(array[i], value)) return i;
            return -1;
        }

        static void Need(int length, int start, int count)
        {
            if (start < 0 || count < 0 || start > length || count > length - start) Trapper.At("Array.IndexOf: index out of range");
        }
    }
}
