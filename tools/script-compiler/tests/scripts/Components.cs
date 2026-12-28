// The engine's components: found on an object or not, and every property read and written.
using UnityEngine;
using UnityEngine.Rendering;
using UnityEngine.UI;
using UdonSharp;

public class Components : UdonSharpBehaviour
{
    public MeshRenderer mesh;
    public MeshFilter filter;
    public SkinnedMeshRenderer skin;
    public BoxCollider box;
    public SphereCollider ball;
    public Rigidbody body;
    public AudioSource source;
    public ReflectionProbe probe;
    public Text label;
    public MeshRenderer[] meshes;
    public Collider[] colliders;
    public Renderer none;
    public Component anything;
    public GameObject two, three, four, five, six;
    int frame;

    void Start()
    {
        GameObject[] all = { gameObject, two, three, four, five, six };
        for (int i = 0; i < all.Length; i++) Look(all[i]);
        Debug.Log("by script " + (GetComponent<Renderer>() == null) + (GetComponent<Transform>() == transform));
        Debug.Log("by transform " + (two.transform.GetComponent<MeshRenderer>() != null) + (four.transform.GetComponent<Transform>() == four.transform));
        Collider found = four.GetComponent<Collider>();
        Debug.Log("by component " + (found.GetComponent<Rigidbody>() != null) + (mesh.GetComponent<MeshFilter>() == filter) + (found.GetComponent<AudioSource>() == null));
        Components me = GetComponent<Components>();
        Debug.Log("script " + (me == this));

        Debug.Log("defaults " + mesh.enabled + skin.enabled + box.enabled + box.isTrigger + body.isKinematic + source.loop);
        Debug.Log("defaults " + source.volume + " " + source.pitch + " " + ball.radius + " " + box.center + box.size + body.velocity + body.angularVelocity);
        Debug.Log("defaults " + (int)probe.mode + (int)probe.refreshMode + (int)probe.timeSlicingMode + (mesh.sharedMaterial == null) + (filter.sharedMesh == null) + (source.clip == null));
        Debug.Log("array " + meshes.Length + (meshes[1] == null) + (bool)meshes[0] + colliders[0].enabled + (none == null) + (anything != null));
        if (!none) Debug.Log("none");
        Debug.Log("object " + (mesh.gameObject == two) + (mesh.transform == two.transform) + mesh.transform.position + skin.gameObject.activeSelf);
    }

    void Look(GameObject g)
    {
        Renderer r = g.GetComponent<Renderer>();
        Collider c = g.GetComponent<Collider>();
        string s = "" + (g.GetComponent<MeshRenderer>() != null) + (g.GetComponent<SkinnedMeshRenderer>() != null) + (g.GetComponent<MeshFilter>() != null)
            + (g.GetComponent<BoxCollider>() != null) + (g.GetComponent<SphereCollider>() != null) + (g.GetComponent<CapsuleCollider>() != null)
            + (g.GetComponent<MeshCollider>() != null) + (g.GetComponent<Rigidbody>() != null) + (g.GetComponent<AudioSource>() != null)
            + (g.GetComponent<ReflectionProbe>() != null) + (g.GetComponent<Text>() != null);
        if (r) s += " renderer";
        if (c != null) s += " collider";
        if (r == null) s += " no renderer";
        Debug.Log(s);
    }

    void Update()
    {
        bool odd = frame % 2 == 1;
        mesh.enabled = !mesh.enabled;
        skin.enabled = odd;
        box.enabled ^= true;
        box.isTrigger = !box.isTrigger;
        ball.radius += 0.25f;
        ball.isTrigger = odd;
        body.isKinematic = !body.isKinematic;
        body.velocity += new Vector3(1f, 2f, 3f);
        body.angularVelocity = body.velocity * 0.5f;
        box.center = new Vector3(frame, 0f, 1f);
        box.size *= 2f;
        source.volume *= 0.5f;
        source.pitch += 0.125f;
        source.loop = odd;
        probe.mode = ReflectionProbeMode.Realtime;
        probe.refreshMode = ReflectionProbeRefreshMode.ViaScripting;
        probe.timeSlicingMode = ReflectionProbeTimeSlicingMode.NoTimeSlicing;
        probe.RenderProbe();
        skin.SetBlendShapeWeight(frame % 3, frame * 10f);
        for (int i = 0; i < meshes.Length; i++) if (meshes[i] != null) meshes[i].enabled = odd;
        foreach (Collider c in colliders) c.enabled = !c.enabled;
        Debug.Log("now " + mesh.enabled + skin.enabled + box.enabled + box.isTrigger + ball.isTrigger + body.isKinematic + source.loop);
        Debug.Log("now " + source.volume + " " + source.pitch + " " + ball.radius + " " + box.center + box.size + body.velocity + body.angularVelocity);
        Debug.Log("now " + (probe.mode == ReflectionProbeMode.Realtime) + (int)probe.refreshMode + (int)probe.timeSlicingMode
            + skin.GetBlendShapeWeight(0) + " " + skin.GetBlendShapeWeight(1) + " " + skin.GetBlendShapeWeight(7));
        frame++;
    }
}
