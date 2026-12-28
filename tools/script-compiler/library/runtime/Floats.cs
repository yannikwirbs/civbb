// What C# computes and Wasm has no instruction for.
namespace Civbb.Runtime
{
    static class Floats
    {
        // float's own tests, under their names (src/Calls.cs finds them).
        public static bool IsNaN(float x) => x != x;
        public static bool IsPositiveInfinity(float x) => x > float.MaxValue;
        public static bool IsNegativeInfinity(float x) => x < -float.MaxValue;
        public static bool IsInfinity(float x) => IsPositiveInfinity(x) || IsNegativeInfinity(x);

        // fmod: exact, with the sign of x.
        public static float Rem(float x, float y)
        {
            double ax = x < 0f ? -x : x;
            double ay = y < 0f ? -y : y;
            if (ax - ax != 0.0 || ay != ay || ay == 0.0) return (x - x) / 0f + (y - y);
            if (ax < ay) return x;
            double t = ay;
            while (t <= ax * 0.5) t *= 2.0;
            while (true)
            {
                if (ax >= t) ax -= t;
                if (t == ay) break;
                t *= 0.5;
            }
            float r = (float)ax;
            return x < 0f ? -r : r;
        }
    }
}
