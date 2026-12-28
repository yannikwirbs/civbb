// The UnityEngine classes a script sees, written from the public documentation: only what is supported.
namespace UnityEngine
{
    // A number of the host's. A GameObject, its Transform and its components have the same one; 0 is null.
    public class Object
    {
        internal int handle;
        // In a module these compare the numbers.
        public static bool operator ==(Object a, Object b) => ReferenceEquals(a, b);
        public static bool operator !=(Object a, Object b) => !ReferenceEquals(a, b);
        public static implicit operator bool(Object o) => !ReferenceEquals(o, null);
        public override bool Equals(object o) => ReferenceEquals(this, o);
        public override int GetHashCode() => handle;
    }

    public class Component : Object
    {
        // In a module both compile to nothing.
        public GameObject gameObject => Host.Same<GameObject>(this);
        public Transform transform => Host.Same<Transform>(this);
        public T GetComponent<T>() => Host.Find<T>(this);
        public Component GetComponent(System.Type type) => Host.FindType(this, type);
    }

    public sealed class GameObject : Object
    {
        public GameObject gameObject => this;
        public Transform transform => Host.Same<Transform>(this);
        public T GetComponent<T>() => Host.Find<T>(this);
        public Component GetComponent(System.Type type) => Host.FindType(this, type);
        public bool activeSelf => Host.Active(this);
        public bool activeInHierarchy => Host.ActiveInScene(this);
        public void SetActive(bool value) => Host.SetActive(this, value);
    }

    public enum Space { World, Self }

    public sealed class Transform : Component
    {
        public Transform parent => Host.Parent(this);
        public Vector3 localPosition { get => Host.GetLocalPosition(this); set => Host.SetLocalPosition(this, value); }
        public Quaternion localRotation { get => Host.GetLocalRotation(this); set => Host.SetLocalRotation(this, value); }
        public Vector3 localScale { get => Host.GetLocalScale(this); set => Host.SetLocalScale(this, value); }
        public Vector3 position { get => Host.GetPosition(this); set => Host.SetPosition(this, value); }
        public Quaternion rotation { get => Host.GetRotation(this); set => Host.SetRotation(this, value); }
        public Vector3 localEulerAngles { set => Host.SetLocalRotation(this, Quaternion.Euler(value)); }
        public Vector3 forward
        {
            get => Host.GetRotation(this) * Vector3.forward;
            set => Host.SetRotation(this, Quaternion.LookRotation(value, Vector3.up));
        }
        public Vector3 up => Host.GetRotation(this) * Vector3.up;
        public Vector3 right => Host.GetRotation(this) * Vector3.right;
        // only for `foreach` over a Transform to bind: it is refused
        public System.Collections.IEnumerator GetEnumerator() => null;

        public Vector3 TransformPoint(Vector3 point) => Host.PointToWorld(this, point);
        public Vector3 InverseTransformPoint(Vector3 point) => Host.PointToLocal(this, point);
        public Vector3 TransformVector(Vector3 vector) => Host.VectorToWorld(this, vector);
        public Vector3 InverseTransformVector(Vector3 vector) => Host.VectorToLocal(this, vector);

        public void LookAt(Vector3 target)
        {
            Vector3 d = target - Host.GetPosition(this);
            if (d.sqrMagnitude > 0f) Host.SetRotation(this, Quaternion.LookRotation(d, Vector3.up));
        }

        public void Rotate(Vector3 axis, float angle) => Rotate(axis, angle, Space.Self);
        public void Rotate(Vector3 axis, float angle, Space relativeTo)
        {
            if (relativeTo == Space.Self) Host.SetLocalRotation(this, Host.GetLocalRotation(this) * Quaternion.AngleAxis(angle, axis));
            else Host.SetRotation(this, Quaternion.AngleAxis(angle, axis) * Host.GetRotation(this));
        }

        public Matrix4x4 worldToLocalMatrix => Matrix4x4.FromColumns(
            Host.VectorToLocal(this, Vector3.right), Host.VectorToLocal(this, Vector3.up),
            Host.VectorToLocal(this, Vector3.forward), Host.PointToLocal(this, Vector3.zero));
    }

    public static class Time
    {
        public static float deltaTime => Host.TimeDelta();
        public static float fixedDeltaTime => Host.TimeDelta(); // FixedUpdate runs once a frame (ADR 0308)
        public static float time => Host.TimeSinceLoad();
        public static float timeSinceLevelLoad => Host.TimeSinceLoad();
    }

    public static class Random
    {
        // 24 of the 32 bits: every step of a float in [0, 1].
        public static float value => (float)((uint)Host.Random() >> 8) / 16777215f;
        public static float Range(float min, float max) => min + (max - min) * value;
        public static int Range(int min, int max) =>
            max > min ? min + (int)((uint)Host.Random() % (uint)(max - min)) : min;
    }

    public enum KeyCode
    {
        None = 0, Backspace = 8, Tab = 9, Return = 13, Escape = 27, Space = 32,
        Quote = 39, Comma = 44, Minus, Period, Slash, Semicolon = 59, Equals = 61,
        LeftBracket = 91, Backslash, RightBracket, BackQuote = 96, Delete = 127,
        Alpha0 = 48, Alpha1, Alpha2, Alpha3, Alpha4, Alpha5, Alpha6, Alpha7, Alpha8, Alpha9,
        A = 97, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
        Keypad0 = 256, Keypad1, Keypad2, Keypad3, Keypad4, Keypad5, Keypad6, Keypad7, Keypad8, Keypad9,
        KeypadPeriod = 266, KeypadDivide, KeypadMultiply, KeypadMinus, KeypadPlus, KeypadEnter,
        UpArrow = 273, DownArrow, RightArrow, LeftArrow, Insert, Home, End, PageUp, PageDown,
        F1 = 282, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
        RightShift = 303, LeftShift, RightControl, LeftControl, RightAlt, LeftAlt, RightCommand = 309, LeftCommand,
        Mouse0 = 323, Mouse1, Mouse2,
        JoystickButton0 = 330, JoystickButton1, JoystickButton2, JoystickButton3, JoystickButton4, JoystickButton5,
        JoystickButton6, JoystickButton7, JoystickButton8, JoystickButton9, JoystickButton10, JoystickButton11,
        JoystickButton12, JoystickButton13, JoystickButton14, JoystickButton15
    }

    public static class Input
    {
        public static bool GetKey(KeyCode key) => (Host.Key((int)key) & 1) != 0;
        public static bool GetKeyDown(KeyCode key) => (Host.Key((int)key) & 2) != 0;
        public static bool GetKeyUp(KeyCode key) => (Host.Key((int)key) & 4) != 0;
        public static bool GetButton(string name) => (Host.Button(name) & 1) != 0;
        public static bool GetButtonDown(string name) => (Host.Button(name) & 2) != 0;
        public static bool GetButtonUp(string name) => (Host.Button(name) & 4) != 0;
        public static float GetAxis(string name) => Host.Axis(name);
        public static float GetAxisRaw(string name) => Host.Axis(name); // the host's axes aren't smoothed
        public static bool GetMouseButton(int button) => GetKey(KeyCode.Mouse0 + button);
        public static bool GetMouseButtonDown(int button) => GetKeyDown(KeyCode.Mouse0 + button);
        public static bool GetMouseButtonUp(int button) => GetKeyUp(KeyCode.Mouse0 + button);
    }

    public static class Debug
    {
        public static void Log(string message) => Host.Log(message);
        // The context is any object, not only an Object, so that a script can be it.
        public static void Log(object message, object context) => Log(message);
        public static void Log(object message) => Host.Log(message == null ? "Null" : message.ToString());
        public static void Log(long message) => Host.Log(message.ToString());
        public static void Log(ulong message) => Host.Log(message.ToString());
        public static void Log(bool message) => Host.Log(message.ToString());
        public static void Log(char message) => Host.Log(message.ToString());
        public static void Log(float message) => Host.Log(message.ToString());
        public static void LogWarning(string message) => Host.Log(message);
        public static void LogWarning(object message, object context) => LogWarning(message);
        public static void LogWarning(object message) => Host.Log(message == null ? "Null" : message.ToString());
        public static void LogWarning(long message) => Host.Log(message.ToString());
        public static void LogWarning(ulong message) => Host.Log(message.ToString());
        public static void LogWarning(bool message) => Host.Log(message.ToString());
        public static void LogWarning(char message) => Host.Log(message.ToString());
        public static void LogWarning(float message) => Host.Log(message.ToString());
        public static void LogError(string message) => Host.Log(message);
        public static void LogError(object message, object context) => LogError(message);
        public static void LogError(object message) => Host.Log(message == null ? "Null" : message.ToString());
        public static void LogError(long message) => Host.Log(message.ToString());
        public static void LogError(ulong message) => Host.Log(message.ToString());
        public static void LogError(bool message) => Host.Log(message.ToString());
        public static void LogError(char message) => Host.Log(message.ToString());
        public static void LogError(float message) => Host.Log(message.ToString());
    }
}
