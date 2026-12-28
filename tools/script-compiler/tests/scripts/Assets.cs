// Materials, meshes, textures and clips: held, swapped, compared, given values by name and played.
using UnityEngine;
using UdonSharp;

public struct Held { public Material material; public AudioClip clip; }

public class Assets : UdonSharpBehaviour
{
    public Material red, blue, none;
    public Material[] materials;
    public Mesh ball, cube;
    public Texture2D picture;
    public Texture[] pictures;
    public AudioClip click, bang;
    public Object anything, scenery;
    public MeshRenderer renderer;
    public MeshFilter filter;
    public AudioSource source;
    public Held held;
    static Material kept;
    int frame;

    void Start()
    {
        kept = blue;
        Debug.Log("same " + (red == blue) + (red != blue) + (red == materials[0]) + (materials[1] == null) + (none == null) + (bool)red + (ball != cube));
        Debug.Log("held " + (held.material == blue) + (held.clip == null) + (kept == materials[2]) + (anything != null) + (scenery != null));
        object o = red;
        object p = picture;
        object q = none;
        Debug.Log("object " + o + " " + p + " " + (q == null));
        Debug.Log(o);
        Material unset = materials[2];
        Debug.Log("unset " + unset.GetColor("_Nothing") + unset.GetFloat("_Nothing") + unset.GetInt("_Nothing") + unset.GetInteger(99)
            + (Vector3)unset.GetVector("_Nothing") + (unset.GetTexture("_Nothing") == null));
        Debug.Log("ids " + Shader.PropertyToID("_Color") + " " + Shader.PropertyToID("_Glow") + " " + Shader.PropertyToID("_Color"));
    }

    void Update()
    {
        Material m = frame % 2 == 0 ? red : blue;
        renderer.sharedMaterial = m;
        filter.sharedMesh = frame % 2 == 0 ? ball : cube;
        source.clip = frame % 3 == 0 ? null : click;
        Debug.Log("swapped " + (renderer.sharedMaterial == m) + (renderer.sharedMaterial == red) + (filter.sharedMesh == cube) + (source.clip == click) + (source.clip == null));

        int color = Shader.PropertyToID("_Color");
        Color c = new Color(0.5f, 0.25f, frame, 1f);
        m.SetColor("_Color", c);
        renderer.sharedMaterial.SetColor("_Color", c * 0.5f);
        Debug.Log("color " + m.GetColor(color) + m.GetColor("_Color"));
        m.SetColor(color, Color.Lerp(c, Color.white, 0.5f));
        m.SetFloat("_Glow", frame * 0.5f);
        m.SetFloat(color + 40, 2.5f);
        m.SetInt("_Count", frame + 3);
        m.SetInteger("_Other", -frame);
        m.SetVector("_Where", new Vector3(1f, 2f, frame));
        Vector4 v = m.GetVector("_Where");
        m.SetVector(Shader.PropertyToID("_Tint"), c);
        Vector4 tint = m.GetVector("_Tint");
        Vector3 back = tint;
        Color again = tint;
        Debug.Log("values " + m.GetFloat("_Glow") + " " + m.GetFloat(color + 40) + " " + m.GetInt("_Count") + " " + m.GetInteger("_Other")
            + " " + v.x + v.y + v.z + v.w + " " + back + again);
        m.SetTexture("_MainTex", picture);
        m.SetTexture(Shader.PropertyToID("_Detail"), pictures[frame % 2]);
        Debug.Log("textures " + (m.GetTexture("_MainTex") == pictures[0]) + (m.GetTexture("_Detail") == pictures[0]));
        m.SetTexture("_MainTex", null);
        Debug.Log("cleared " + (m.GetTexture("_MainTex") == null));
        Matrix4x4 matrix = new Matrix4x4();
        matrix.m00 = 1f; matrix.m10 = 2f; matrix.m20 = 3f; matrix.m30 = 4f;
        matrix.m01 = 5f; matrix.m11 = 6f; matrix.m21 = 7f; matrix.m31 = 8f;
        matrix.m02 = 9f; matrix.m12 = 10f; matrix.m22 = 11f; matrix.m32 = 12f;
        matrix.m03 = 13f; matrix.m13 = 14f; matrix.m23 = 15f; matrix.m33 = frame;
        m.SetMatrix("_Matrix", matrix);
        m.SetMatrix(color + 50, matrix);

        source.Play();
        source.PlayOneShot(bang);
        source.PlayOneShot(click, 0.25f);
        source.PlayOneShot(null);
        AudioSource.PlayClipAtPoint(bang, new Vector3(1f, 2f, 3f));
        AudioSource.PlayClipAtPoint(click, Vector3.one, 0.5f);
        AudioSource.PlayClipAtPoint(null, Vector3.zero);
        source.Stop();
        frame++;
    }
}
