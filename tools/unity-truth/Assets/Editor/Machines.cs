//! Plays controllers with sub-state machines in Unity and exports them (#278, ADR 0211): each case of a text file becomes a
//! controller, whose current state, next state and cross-fade are recorded frame by frame. `crates/pipeline/tests/machines.rs`
//! imports the export and compares what our runtime does. A case is lines of words:
//!
//! - `case <name>`, then `<machine>: <states>` (`root` is the layer's own; a machine's first state is its default one),
//!   `<machine> in <machine>: <states>` and `default <machine> <state>`;
//! - `<from> > <to> [options] [if <conditions>]`: from a state, a machine, `any`, `any <machine>` or `entry <machine>`; to a state, a
//!   machine or `exit`; options `dur=0.2`, `exit=0.5`, `offset=0.1`, `int=<source>`, `unordered`, `self`, `mute`, `solo`;
//!   conditions `b0`, `-b0`, `t0`, `i0=1`, `i0!=1`, `f0>0.5`, `f0<0.5`;
//! - `play <dt>: <set> | <set>`: the parameters set before each frame, such as `b0 -b1 t0 i0=1`.
//!
//! A parameter's first letter is its type: bool, trigger, int or float.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using UnityEditor;
using UnityEditor.Animations;
using UnityEngine;
using UnityEngine.Animations;
using UnityEngine.Playables;

public static class Machines
{
    const string Folder = "Assets/Machines";

    /// Entry point: `-executeMethod Machines.Record -civbbCases <abs path>/machines.txt -civbbOut <abs path without extension>`
    /// writes `.glb` and `.json` there.
    public static void Record()
    {
        int exit = 1;
        try
        {
            var args = Environment.GetCommandLineArgs();
            string Arg(string n) => args[Array.IndexOf(args, n) + 1];
            AssetDatabase.DeleteAsset(Folder);
            AssetDatabase.CreateFolder("Assets", Path.GetFileName(Folder));
            var layers = new List<(string, string)>();
            var recorded = new List<string>();
            foreach (var text in Regex.Split(File.ReadAllText(Arg("-civbbCases")).Replace("\r", ""), @"^case ", RegexOptions.Multiline).Skip(1))
            {
                var lines = text.Split('\n').Select(l => l.Split('#')[0].Trim()).Where(l => l != "").ToList();
                var path = $"{Folder}/{lines[0]}.controller";
                var c = AnimatorController.CreateAnimatorControllerAtPath(path);
                Build(c, lines[0], lines.Skip(1).ToList());
                recorded.Add($"\"{lines[0]}\": {Play(c, lines[0], lines.Single(l => l.StartsWith("play ")))}");
                layers.Add((lines[0], path));
            }
            // The exporter's assembly is not referenced by default, so by reflection.
            var write = Type.GetType("Civbb.Exporter.Glb, Civbb.Exporter.Editor", true).GetMethod("Write");
            var (glb, report) = ((byte[], string))write.Invoke(null, new object[] { new GameObject("Machines"), layers });
            File.WriteAllBytes(Arg("-civbbOut") + ".glb", glb);
            File.WriteAllText(Arg("-civbbOut") + ".json",
                $"{{\n  \"unity\": \"{Application.unityVersion}\",\n  \"cases\": {{\n    {string.Join(",\n    ", recorded)}\n  }}\n}}\n");
            Debug.Log($"CIVBB recorded {layers.Count} machines: {report}");
            AssetDatabase.DeleteAsset(Folder);
            exit = 0;
        }
        catch (Exception e)
        {
            Debug.LogError($"CIVBB failed: {e}");
        }
        EditorApplication.Exit(exit);
    }

    static float N(string s) => float.Parse(s, CultureInfo.InvariantCulture);
    static string[] Words(string s) => s.Split(new[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);

    /// The machine of `c`'s first layer from a case's lines. Parameters carry the case's name, so one export can hold all cases.
    static void Build(AnimatorController c, string name, List<string> lines)
    {
        foreach (var p in lines.SelectMany(l => Regex.Matches(l, @"\b[btif]\d\b").Cast<Match>()).Select(m => m.Value).Distinct().OrderBy(p => p, StringComparer.Ordinal))
        {
            c.AddParameter($"{name}/{p}", p[0] == 'b' ? AnimatorControllerParameterType.Bool : p[0] == 't' ? AnimatorControllerParameterType.Trigger
                : p[0] == 'i' ? AnimatorControllerParameterType.Int : AnimatorControllerParameterType.Float);
        }
        var root = c.layers[0].stateMachine;
        var machines = new Dictionary<string, AnimatorStateMachine> { ["root"] = root };
        var parents = new Dictionary<string, AnimatorStateMachine>();
        var states = new Dictionary<string, AnimatorState>();
        foreach (var line in lines.Where(l => !l.StartsWith("play ")))
        {
            var transition = Regex.Match(line, @"^(.+?) > (\S+)(.*?)(?: if (.*))?$");
            var words = Words(line);
            if (transition.Success)
            {
                var from = Words(transition.Groups[1].Value);
                var to = transition.Groups[2].Value;
                var state = states.TryGetValue(to, out var s) ? s : null;
                var machine = machines.TryGetValue(to, out var m) ? m : null;
                if (state == null && machine == null && to != "exit") throw new ArgumentException($"{name}: no {to}");
                var on = from.Length > 1 ? machines[from[1]] : root;
                AnimatorTransitionBase t;
                if (from[0] == "any" && to == "exit") (t = on.AddAnyStateTransition(root)).destinationStateMachine = null;
                else if (from[0] == "any") t = state != null ? on.AddAnyStateTransition(state) : on.AddAnyStateTransition(machine);
                else if (from[0] == "entry") t = state != null ? on.AddEntryTransition(state) : on.AddEntryTransition(machine);
                else if (machines.TryGetValue(from[0], out var source))
                    t = to == "exit" ? parents[from[0]].AddStateMachineExitTransition(source)
                        : state != null ? parents[from[0]].AddStateMachineTransition(source, state) : parents[from[0]].AddStateMachineTransition(source, machine);
                else t = to == "exit" ? states[from[0]].AddExitTransition() : state != null ? states[from[0]].AddTransition(state) : states[from[0]].AddTransition(machine);
                t.isExit |= to == "exit";
                Options(t, Words(transition.Groups[3].Value));
                foreach (var condition in Words(transition.Groups[4].Value))
                {
                    var k = Regex.Match(condition, @"^(-?)([btif]\d)(!=|=|>|<)?(.*)$");
                    var mode = k.Groups[3].Value;
                    t.AddCondition(mode == "=" ? AnimatorConditionMode.Equals : mode == "!=" ? AnimatorConditionMode.NotEqual
                        : mode == ">" ? AnimatorConditionMode.Greater : mode == "<" ? AnimatorConditionMode.Less
                        : k.Groups[1].Value == "-" ? AnimatorConditionMode.IfNot : AnimatorConditionMode.If,
                        mode == "" ? 0 : N(k.Groups[4].Value), $"{name}/{k.Groups[2].Value}");
                }
            }
            else if (words[0] == "default")
            {
                machines[words[1]].defaultState = states[words[2]];
            }
            else
            {
                var head = Words(line.Split(':')[0]);
                if (head.Length == 3)
                {
                    parents[head[0]] = machines[head[2]];
                    machines[head[0]] = machines[head[2]].AddStateMachine(head[0]);
                }
                foreach (var s in Words(line.Split(':')[1]))
                {
                    states[s] = machines[head[0]].AddState(s);
                }
            }
        }
    }

    static void Options(AnimatorTransitionBase t, string[] options)
    {
        string Option(string key) => options.FirstOrDefault(o => o.StartsWith(key + "="))?.Substring(key.Length + 1);
        (t.mute, t.solo) = (options.Contains("mute"), options.Contains("solo"));
        if (t is AnimatorStateTransition s)
        {
            (s.hasExitTime, s.exitTime) = (Option("exit") != null, N(Option("exit") ?? "0"));
            (s.hasFixedDuration, s.duration, s.offset) = (true, N(Option("dur") ?? "0"), N(Option("offset") ?? "0"));
            s.interruptionSource = (TransitionInterruptionSource)Enum.Parse(typeof(TransitionInterruptionSource), Option("int") ?? "None");
            (s.orderedInterruption, s.canTransitionToSelf) = (!options.Contains("unordered"), options.Contains("self"));
        }
    }

    /// Per frame `[current state, next state or null, progress of the cross-fade, the triggers still set]`.
    static string Play(AnimatorController c, string name, string play)
    {
        var names = new Dictionary<int, string>();
        void Names(AnimatorStateMachine m)
        {
            foreach (var s in m.states) names[Animator.StringToHash(s.state.name)] = s.state.name;
            foreach (var s in m.stateMachines) Names(s.stateMachine);
        }
        Names(c.layers[0].stateMachine);
        string Name(int hash) => names.TryGetValue(hash, out var n) ? $"\"{n}\"" : $"\"?{hash}\"";
        var root = new GameObject("Root");
        var graph = PlayableGraph.Create();
        var playable = AnimatorControllerPlayable.Create(graph, c);
        AnimationPlayableOutput.Create(graph, "o", root.AddComponent<Animator>()).SetSourcePlayable(playable);
        float dt = N(Words(play.Split(':')[0])[1]);
        var frames = new List<string>();
        foreach (var set in play.Substring(play.IndexOf(':') + 1).Split('|'))
        {
            foreach (var word in Words(set))
            {
                var k = Regex.Match(word, @"^(-?)([btif]\d)(?:=(.*))?$");
                var (p, on) = ($"{name}/{k.Groups[2].Value}", k.Groups[1].Value != "-");
                switch (k.Groups[2].Value[0])
                {
                    case 'b': playable.SetBool(p, on); break;
                    case 't': if (on) playable.SetTrigger(p); else playable.ResetTrigger(p); break;
                    case 'i': playable.SetInteger(p, (int)N(k.Groups[3].Value)); break;
                    default: playable.SetFloat(p, N(k.Groups[3].Value)); break;
                }
            }
            graph.Evaluate(dt);
            bool fading = playable.IsInTransition(0);
            var triggers = c.parameters.Where(p => p.type == AnimatorControllerParameterType.Trigger && playable.GetBool(p.name))
                .Select(p => $"\"{p.name.Substring(name.Length + 1)}\"");
            frames.Add($"[{Name(playable.GetCurrentAnimatorStateInfo(0).shortNameHash)}, " +
                (fading ? Name(playable.GetNextAnimatorStateInfo(0).shortNameHash) : "null") + ", " +
                (fading ? playable.GetAnimatorTransitionInfo(0).normalizedTime : 0).ToString("R", CultureInfo.InvariantCulture) +
                $", [{string.Join(", ", triggers)}]]");
        }
        graph.Destroy();
        UnityEngine.Object.DestroyImmediate(root);
        return $"[{string.Join(", ", frames)}]";
    }
}
