// The players of the scene and who owns its objects (ADR 0295); the test changes the list between frames.
using System.Numerics;

namespace Civbb.ScriptCompiler.Tests;

public sealed partial class Scene
{
    // by number: what set_player_number may write, of the local player only
    readonly SortedDictionary<int, Dictionary<int, float>> players = new() { [1] = Speeds() };
    readonly Dictionary<int, int> owners = new();
    static readonly string[] PlayerNames = { "Ada", "Bo", "Caf\u00e9", "Dee" };

    static Dictionary<int, float> Speeds() => new() { [4] = 2f, [5] = 4f, [6] = 2f, [7] = 0f, [8] = 1f };

    public void Join(int number) => players.TryAdd(number, Speeds());
    public void Leave(int number) => players.Remove(number);

    public string PlayerName(int number) => players.ContainsKey(number) ? PlayerNames[(number - 1) % PlayerNames.Length] : "";

    // Player 1 is the local one; the lowest number is the master.
    int Master() => players.Count > 0 ? players.Keys.First() : 0;

    // A place of a player: the player, head, hands, origin and the bones are known.
    bool Known(int p, int place) => players.ContainsKey(p) && (place is >= 0 and <= 4 || place is >= 16 and < 71);

    object[] Player(string name, object[] a)
    {
        int X() => (int)a[0];
        switch (name)
        {
            case "player_count": return One(players.Count);
            case "player_at": return One(X() < 0 ? 0 : players.Keys.ElementAtOrDefault(X()));
            case "player_name_length": return One(PlayerName(X()).Length);
            case "player_number":
                {
                    int p = X(), what = (int)a[1];
                    if (!players.TryGetValue(p, out var set)) return One(0f);
                    if (set.TryGetValue(what, out var v)) return One(v);
                    return One(what switch { 0 => 1f, 1 => p == 1 ? 1f : 0f, 2 => p == Master() ? 1f : 0f, 3 => p % 2 == 0 ? 1f : 0f, _ => throw new InvalidOperationException("number " + what) });
                }
            case "set_player_number":
                {
                    int p = X(), what = (int)a[1];
                    float v = (float)a[2];
                    if (p == 1 && what is >= 4 and <= 8 && float.IsFinite(v) && players.TryGetValue(p, out var set)) set[what] = v;
                    return None;
                }
            case "player_point":
                return V(Known(X(), (int)a[1]) ? new Vector3(X(), 0.25f * (int)a[1], frame) : Vector3.Zero);
            case "player_turn":
                return Q(Known(X(), (int)a[1]) ? Quaternion.CreateFromYawPitchRoll(0.3f * X(), 0.1f * (int)a[1], 0f) : Quaternion.Identity);
            case "pulse": case "send": case "request_state": return None;
            case "owner": return One(owners.TryGetValue(X(), out var o) && players.ContainsKey(o) ? o : Master());
            case "set_owner": if (players.ContainsKey((int)a[1])) owners[X()] = (int)a[1]; return None;
        }
        return null;
    }
}
