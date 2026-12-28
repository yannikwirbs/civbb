// What the runtime needs of Wasm itself; each of these is an instruction, not a function.
namespace Civbb.Runtime
{
    static class Intrinsics
    {
        public static extern int Load(int address);
        public static extern int Load16(int address);
        public static extern void Store(int address, int value);
        public static extern void Store16(int address, int value);
        public static extern void Copy(int to, int from, int bytes);
        public static extern void Fill(int to, int value, int bytes);
        public static extern int MemorySize();
        public static extern int Grow(int pages);
        public static extern void Trap();
        public static extern int Bits(float v); // the float's bits
        public static extern float Float(int bits);
        public static extern int Address(string s);
        public static extern string String(int address);
    }
}
