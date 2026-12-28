// The intermediate form: each function is a list of Wasm-like instructions over virtual locals, with labels and calls by reference.
namespace Civbb.ScriptCompiler;

static class V { public const byte I32 = 0x7F, I64 = 0x7E, F32 = 0x7D, F64 = 0x7C; }

// A branch target; its depth is found when the bytes are written.
sealed class Label { }

// Op is the Wasm opcode (0xFC: A is the second byte). A: constant bits, local, memory offset.
sealed class Insn
{
    public byte Op;
    public long A;
    public Func Target;
    public Label Label;
    public byte[] Results; // the block type of block, loop and if
}

sealed class Func
{
    public string Name;
    public byte[] Params, Results;
    public bool Imported;
    public readonly List<byte> Locals = new(); // without the parameters
    public List<Insn> Code = new();

    public int Local(byte type) { Locals.Add(type); return Params.Length + Locals.Count - 1; }

    public Insn Op(byte op, long a = 0) { var i = new Insn { Op = op, A = a }; Code.Add(i); return i; }
    public void I32(int v) => Op(0x41, v);
    public void I64(long v) => Op(0x42, v);
    public void F32(float v) => Op(0x43, (uint)BitConverter.SingleToInt32Bits(v));
    public void F64(double v) => Op(0x44, BitConverter.DoubleToInt64Bits(v));
    public void Zero(byte t) { if (t == V.I32) I32(0); else if (t == V.I64) I64(0); else if (t == V.F32) F32(0); else F64(0); }
    public void Get(int l) => Op(0x20, l);
    public void Set(int l) => Op(0x21, l);
    public void Tee(int l) => Op(0x22, l);
    public void Call(Func f) => Op(0x10).Target = f;
    public void Load(byte op, int offset) => Op(op, offset);
    public void Load32(int offset = 0) => Op(0x28, offset);
    public void Store32(int offset = 0) => Op(0x36, offset);
}
