// Synced fields of every type (ADR 0297): SyncTests moves them from one instance to the other.
using UdonSharp;
using UnityEngine;
using VRC.SDKBase;
using VRC.Udon.Common.Interfaces;

public enum Team : byte { None, Red, Blue }
public enum Rank { Low = -5, High = 70000 }

[UdonBehaviourSyncMode(BehaviourSyncMode.Manual)]
public class Synced : UdonSharpBehaviour
{
    [UdonSynced] bool flag;
    [UdonSynced] char letter = 'a';
    [UdonSynced] sbyte tiny;
    [UdonSynced] byte small;
    [UdonSynced] short low;
    [UdonSynced] ushort wide;
    [UdonSynced] uint count;
    [UdonSynced] long big;
    [UdonSynced] ulong huge;
    [UdonSynced] float ratio;
    [UdonSynced] Team team;
    [UdonSynced] Rank rank;
    [UdonSynced] Vector2 flat;
    [UdonSynced(UdonSyncMode.Linear)] Vector3 point;
    [UdonSynced] Vector4 four;
    [UdonSynced] Quaternion turn;
    [UdonSynced] Color tint;
    [UdonSynced] bool[] flags;
    [UdonSynced] char[] letters;
    [UdonSynced] short[] lows;
    [UdonSynced] ulong[] huges;
    [UdonSynced] float[] ratios;
    [UdonSynced] Team[] teams;
    [UdonSynced] string[] names;
    [UdonSynced] Vector3[] points;
    [UdonSynced] Color[] tints;
    [UdonSynced] string empty;
    [UdonSynced, FieldChangeCallback("Score")] public int score;
    [UdonSynced, FieldChangeCallback("Title")] public string title;
    [UdonSynced, FieldChangeCallback("Bits")] public int[] bits;
    public int step;

    public int Score { get { return score; } set { Debug.Log("score " + score + " to " + value); score = value; } }
    public string Title { get { return title; } set { Debug.Log("title " + title + " to " + value); title = value; } }
    public int[] Bits { get { return bits; } set { Debug.Log("bits set"); bits = value; } }

    public override void Interact()
    {
        step++;
        flag = step % 2 == 1;
        letter = (char)('A' + step);
        tiny = (sbyte)(-3 * step);
        small = (byte)(200 + step);
        low = (short)(-30000 - step);
        wide = (ushort)(60000 + step);
        count = 4000000000u + (uint)step;
        big = -5000000000L * step;
        huge = 0xFFFF000000000000UL + (ulong)step;
        ratio = step * 0.25f;
        team = Team.Blue;
        rank = step % 2 == 0 ? Rank.Low : Rank.High;
        flat = new Vector2(step, -step);
        point = new Vector3(1f, step, 3f);
        four = new Vector4(step, 2f, 3f, 4f);
        turn = new Quaternion(0.1f, 0.2f, 0.3f, step);
        tint = new Color(0.5f, step, 0f, 1f);
        flags = new bool[] { true, false, true };
        letters = new char[] { 'x', letter };
        lows = new short[] { low, 7 };
        huges = new ulong[] { huge };
        ratios = new float[step % 3];
        teams = new Team[] { Team.Red, team };
        names = new string[] { "Ada", null, "", "Caf\u00e9 " + step };
        points = new Vector3[] { point, point * 2f };
        tints = new Color[] { tint };
        empty = "";
        score = 10 + step;
        title = "round " + step;
        bits = new int[] { step, -step };
    }

    void Update()
    {
        RequestSerialization();
        SendCustomNetworkEvent(NetworkEventTarget.Others, "Ping");
    }

    public void Ping() { Debug.Log("ping " + step); }

    public override void OnPreSerialization() { Debug.Log("save " + Text()); }

    public override void OnDeserialization() { Debug.Log("load " + Text()); }

    string Text()
    {
        string s = $"{flag} {letter} {tiny} {small} {low} {wide} {count} {big} {huge} {ratio} {team} {rank}";
        s += $" {flat.x},{flat.y} {point.x},{point.y},{point.z} {four.x},{four.w} {turn.x},{turn.w} {tint.r},{tint.g},{tint.a}";
        s += " flags";
        if (flags != null) foreach (bool v in flags) s += " " + v;
        s += " letters";
        if (letters != null) foreach (char v in letters) s += " " + v;
        s += " lows";
        if (lows != null) foreach (short v in lows) s += " " + v;
        s += " huges";
        if (huges != null) foreach (ulong v in huges) s += " " + v;
        s += ratios == null ? " no ratios" : " ratios " + ratios.Length;
        s += " teams";
        if (teams != null) foreach (Team v in teams) s += " " + v;
        s += " names";
        if (names != null) foreach (string v in names) s += v == null ? " null" : " '" + v + "'";
        s += " points";
        if (points != null) foreach (Vector3 v in points) s += " " + v.y;
        s += " tints";
        if (tints != null) foreach (Color v in tints) s += " " + v.g;
        s += empty == null ? " null" : " '" + empty + "'";
        s += $" {score} {title}";
        if (bits != null) foreach (int v in bits) s += " " + v;
        return s;
    }
}
