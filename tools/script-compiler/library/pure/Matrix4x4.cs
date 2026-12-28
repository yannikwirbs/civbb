// Matrix4x4, only what a world-to-local matrix needs. Plain C# only (as all of library/pure: compiled into the module and, for the tests, by .NET).
namespace UnityEngine
{
    public struct Matrix4x4
    {
        public float m00; public float m01; public float m02; public float m03;
        public float m10; public float m11; public float m12; public float m13;
        public float m20; public float m21; public float m22; public float m23;
        public float m30; public float m31; public float m32; public float m33;

        public static Matrix4x4 identity
        {
            get
            {
                Matrix4x4 m = new Matrix4x4();
                m.m00 = 1f; m.m11 = 1f; m.m22 = 1f; m.m33 = 1f;
                return m;
            }
        }

        // From the images of the three axes and of the origin.
        public static Matrix4x4 FromColumns(Vector3 x, Vector3 y, Vector3 z, Vector3 t)
        {
            Matrix4x4 m = identity;
            m.m00 = x.x; m.m10 = x.y; m.m20 = x.z;
            m.m01 = y.x; m.m11 = y.y; m.m21 = y.z;
            m.m02 = z.x; m.m12 = z.y; m.m22 = z.z;
            m.m03 = t.x; m.m13 = t.y; m.m23 = t.z;
            return m;
        }
    }
}
