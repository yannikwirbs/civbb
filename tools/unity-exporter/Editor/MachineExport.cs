// A layer's sub-state machines flattened into one list of states (#278, ADR 0211): entering a machine and leaving one through
// its exit become junctions, which find the state when a transition fires, as Unity's do.
using System;
using System.Collections.Generic;
using System.Linq;
using UnityEditor.Animations;
using UnityEngine;

namespace Civbb.Exporter
{
    sealed class MachineExport
    {
        /// Every state and the machine it is in: a machine's own states, then those of the machines in it.
        public readonly List<(AnimatorState state, AnimatorStateMachine owner)> States = new List<(AnimatorState, AnimatorStateMachine)>();
        /// Format `Junction`s, each after those it leads to; complete once every transition has its `Dest`.
        public readonly List<string> Junctions = new List<string>();
        /// State the layer starts in.
        public readonly int Default;
        /// Branches left out because they lead back to their own junction.
        public int Circles;
        /// Transitions and branches left out because they lead nowhere.
        public int Nowhere;

        readonly AnimatorStateMachine root;
        /// The machine each machine is in.
        readonly Dictionary<AnimatorStateMachine, AnimatorStateMachine> parents = new Dictionary<AnimatorStateMachine, AnimatorStateMachine>();
        readonly Dictionary<AnimatorState, int> index = new Dictionary<AnimatorState, int>();
        /// Each machine's entry and exit in `Junctions`; -1 while it is being written.
        readonly Dictionary<(AnimatorStateMachine, bool exit), int> written = new Dictionary<(AnimatorStateMachine, bool), int>();
        readonly Func<AnimatorTransitionBase, string> conditions;

        /// `conditions` writes a transition's conditions, null when it is to be left out.
        public MachineExport(AnimatorStateMachine root, Func<AnimatorTransitionBase, string> conditions)
        {
            (this.root, this.conditions) = (root, conditions);
            Gather(root);
            for (int i = 0; i < States.Count; i++)
            {
                index[States[i].state] = i;
            }
            Default = root.defaultState != null && index.TryGetValue(root.defaultState, out int d) ? d : 0;
        }

        public int Machines => parents.Count + 1;

        void Gather(AnimatorStateMachine m)
        {
            States.AddRange(m.states.Select(s => (s.state, m)));
            foreach (var sub in m.stateMachines)
            {
                parents[sub.stateMachine] = m;
                Gather(sub.stateMachine);
            }
        }

        /// What runs when `state` is entered, in Unity's order (recorded): the behaviours of the machines around it, the
        /// layer's first, then its own.
        public IEnumerable<StateMachineBehaviour> Behaviours(AnimatorState state, AnimatorStateMachine owner)
        {
            var around = new List<AnimatorStateMachine> { owner };
            while (parents.TryGetValue(around[0], out var parent))
            {
                around.Insert(0, parent);
            }
            return around.SelectMany(m => m.behaviours).Concat(state.behaviours);
        }

        /// Unmuted transitions, only the solo ones when any is solo, be that one muted.
        public static List<AnimatorTransitionBase> Live(AnimatorTransitionBase[] list)
        {
            bool solo = list.Any(t => t.solo);
            return list.Where(t => !t.mute && (t.solo || !solo)).ToList();
        }

        /// The format `TransitionDest` of `t`, a transition inside `machine`; null when it leads nowhere.
        public string Dest(AnimatorTransitionBase t, AnimatorStateMachine machine)
        {
            // The layer's exit runs its entry transitions, and so does a transition to the layer itself.
            if (t.isExit ? machine == root : t.destinationState == null && t.destinationStateMachine == root)
            {
                return "\"Exit\"";
            }
            return Way(t, machine);
        }

        string Way(AnimatorTransitionBase t, AnimatorStateMachine machine)
        {
            if (t.destinationState != null && !t.isExit)
            {
                if (index.TryGetValue(t.destinationState, out int i))
                {
                    return $"{{\"State\":{i}}}";
                }
                Nowhere++;
                return null;
            }
            // Leaving the layer enters it again.
            var m = t.isExit ? machine : t.destinationStateMachine;
            if (m == null || (m != root && !parents.ContainsKey(m)))
            {
                Nowhere++;
                return null;
            }
            int junction = Junction(m, t.isExit && m != root);
            return junction < 0 ? null : $"{{\"Junction\":{junction}}}";
        }

        /// The index of `m`'s entry or exit, or -1 inside itself. Its entry goes through its entry transitions, else to its
        /// default state; its exit through its parent's transitions from it, else to the layer's default state, or its parent's
        /// when there are none at all. Unity heeds Mute and Solo on the former only (recorded).
        int Junction(AnimatorStateMachine m, bool exit)
        {
            if (written.TryGetValue((m, exit), out int found))
            {
                Circles += found < 0 ? 1 : 0;
                return found;
            }
            written[(m, exit)] = -1;
            var machine = exit ? parents[m] : m;
            var branches = new List<string>();
            var ways = exit ? machine.GetStateMachineTransitions(m).ToList<AnimatorTransitionBase>() : Live(m.entryTransitions);
            foreach (var t in ways)
            {
                var dest = Way(t, machine);
                var all = dest == null ? null : conditions(t);
                if (all != null)
                {
                    branches.Add($"{{\"dest\":{dest},\"conditions\":[{all}]}}");
                }
            }
            // So does entering a machine without any state (recorded).
            bool own = !exit || ways.Count == 0;
            int state = own && machine.defaultState != null && index.TryGetValue(machine.defaultState, out int d) ? d : Default;
            Junctions.Add($"{{\"branches\":[{string.Join(",", branches)}],\"default_state\":{state}}}");
            return written[(m, exit)] = Junctions.Count - 1;
        }
    }
}
