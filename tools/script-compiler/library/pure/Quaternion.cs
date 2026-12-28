// Quaternion, left-handed, Euler order z, x, y. Plain C# only (as all of library/pure: compiled into the module and, for the tests, by .NET).
namespace UnityEngine
{
    public struct Quaternion
    {
        public float x;
        public float y;
        public float z;
        public float w;
        public Quaternion(float x, float y, float z, float w) { this.x = x; this.y = y; this.z = z; this.w = w; }
        public override string ToString() { return "(" + x.ToString("F5") + ", " + y.ToString("F5") + ", " + z.ToString("F5") + ", " + w.ToString("F5") + ")"; }

        public static Quaternion identity { get { return new Quaternion(0f, 0f, 0f, 1f); } }

        public static Quaternion Inverse(Quaternion q) { return new Quaternion(-q.x, -q.y, -q.z, q.w); }

        public static Quaternion AngleAxis(float angle, Vector3 axis)
        {
            Vector3 n = axis.normalized;
            float half = angle * Mathf.Deg2Rad * 0.5f;
            float s = Mathf.Sin(half);
            return new Quaternion(n.x * s, n.y * s, n.z * s, Mathf.Cos(half));
        }

        public static Quaternion Euler(Vector3 e) { return Euler(e.x, e.y, e.z); }

        public static Quaternion Euler(float x, float y, float z)
        {
            Quaternion qx = AngleAxis(x, Vector3.right);
            Quaternion qy = AngleAxis(y, Vector3.up);
            Quaternion qz = AngleAxis(z, Vector3.forward);
            return qy * qx * qz;
        }

        public static Quaternion LookRotation(Vector3 forward, Vector3 upwards)
        {
            Vector3 f = forward.normalized;
            if (f.sqrMagnitude == 0f) return identity;
            Vector3 r = Vector3.Cross(upwards, f).normalized;
            if (r.sqrMagnitude == 0f) r = Vector3.Cross(Vector3.forward, f).normalized;
            if (r.sqrMagnitude == 0f) r = Vector3.right;
            Vector3 u = Vector3.Cross(f, r);
            float trace = r.x + u.y + f.z;
            if (trace > 0f)
            {
                float s = Mathf.Sqrt(trace + 1f) * 2f;
                return new Quaternion((u.z - f.y) / s, (f.x - r.z) / s, (r.y - u.x) / s, 0.25f * s);
            }
            if (r.x > u.y && r.x > f.z)
            {
                float s = Mathf.Sqrt(1f + r.x - u.y - f.z) * 2f;
                return new Quaternion(0.25f * s, (u.x + r.y) / s, (f.x + r.z) / s, (u.z - f.y) / s);
            }
            if (u.y > f.z)
            {
                float s = Mathf.Sqrt(1f + u.y - r.x - f.z) * 2f;
                return new Quaternion((u.x + r.y) / s, 0.25f * s, (f.y + u.z) / s, (f.x - r.z) / s);
            }
            float t = Mathf.Sqrt(1f + f.z - r.x - u.y) * 2f;
            return new Quaternion((f.x + r.z) / t, (f.y + u.z) / t, 0.25f * t, (r.y - u.x) / t);
        }

        public static Quaternion operator *(Quaternion a, Quaternion b)
        {
            return new Quaternion(
                a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
                a.w * b.y + a.y * b.w + a.z * b.x - a.x * b.z,
                a.w * b.z + a.z * b.w + a.x * b.y - a.y * b.x,
                a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z);
        }

        public static Vector3 operator *(Quaternion q, Vector3 v)
        {
            float x2 = q.x * 2f;
            float y2 = q.y * 2f;
            float z2 = q.z * 2f;
            float xx = q.x * x2;
            float yy = q.y * y2;
            float zz = q.z * z2;
            float xy = q.x * y2;
            float xz = q.x * z2;
            float yz = q.y * z2;
            float wx = q.w * x2;
            float wy = q.w * y2;
            float wz = q.w * z2;
            return new Vector3(
                (1f - (yy + zz)) * v.x + (xy - wz) * v.y + (xz + wy) * v.z,
                (xy + wz) * v.x + (1f - (xx + zz)) * v.y + (yz - wx) * v.z,
                (xz - wy) * v.x + (yz + wx) * v.y + (1f - (xx + yy)) * v.z);
        }
    }
}
