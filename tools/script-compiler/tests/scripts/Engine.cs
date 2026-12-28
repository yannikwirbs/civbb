// The engine's part: transforms, time, random numbers and input.
using UnityEngine;
using UdonSharp;

public class Engine : UdonSharpBehaviour
{
    public Transform child;
    [Range(0f, 10f), Tooltip("m/s")] public float speed = 2f;
    public Color tint = new Color(1f, 0.5f, 0.25f, 1f);

    void Update()
    {
        Transform t = transform;
        t.Rotate(Vector3.up, 90f * Time.deltaTime);
        t.Rotate(new Vector3(1f, 2f, 3f), speed, Space.World);
        t.position += t.forward * speed * Time.deltaTime;
        child.localPosition = Vector3.Lerp(child.localPosition, Vector3.zero, 0.25f);
        child.rotation = Quaternion.Inverse(t.rotation) * child.rotation;
        child.LookAt(t.position);
        child.localEulerAngles = new Vector3(10f, 20f, Time.time * 30f);
        t.localScale = t.TransformPoint(Vector3.one) + t.InverseTransformPoint(child.position) + t.TransformVector(t.right) - t.InverseTransformVector(t.up);
        Matrix4x4 m = t.worldToLocalMatrix;
        child.localScale = new Vector3(m.m00, m.m12, m.m23);
        child.forward = new Vector3(Random.value, Random.Range(-1f, 1f), 1f);
        Debug.Log("random " + Random.Range(-5, 5) + " " + Random.Range(3, 3) + " " + Random.Range(5, 1));
        Debug.Log("keys " + Input.GetKey(KeyCode.W) + Input.GetKeyDown(KeyCode.Space) + Input.GetKeyUp(KeyCode.LeftShift) + Input.GetButton("Jump") + Input.GetButtonDown("Fire1") + Input.GetButtonUp("x"));
        Debug.Log("more " + Input.GetKey(KeyCode.F12) + Input.GetKeyDown(KeyCode.JoystickButton15) + Input.GetMouseButton(0) + Input.GetMouseButtonDown(1) + Input.GetMouseButtonUp(2) + (Input.GetAxisRaw("Vertical") == Input.GetAxis("Vertical")));
        Debug.Log($"{KeyCode.F1} {KeyCode.LeftCommand} {KeyCode.Delete} {KeyCode.PageDown} {KeyCode.BackQuote} {KeyCode.KeypadEnter}");
        t.position = new Vector3(Input.GetAxis("Horizontal"), Mathf.Sin(Time.timeSinceLevelLoad) * tint.g, Mathf.Repeat(Time.time * 100f, 2f));
        if (child.parent == t) child.gameObject.SetActive(Time.time < 0.03f);
    }
}
