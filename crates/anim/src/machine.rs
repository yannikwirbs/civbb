//! Mecanim layer state machines: entry, any-state and exit transitions, exit time, interruption, triggers (ADR 0008).

use civbb_format::animator::{
    Condition, ConditionMode, InterruptionSource, State, StateIndex, StateMachine, Transition, TransitionDest,
};
use civbb_format::state::{Entry, EntryKind};

use crate::bind::Slot;
use crate::clip::BoundClip;
use crate::motion;

/// A state being played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playing {
    /// State.
    pub state: StateIndex,
    /// Normalised time, without the cycle offset; keeps growing past 1.
    pub time: f32,
    prev: f32,
}

/// A transition, by where it is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionRef {
    /// Any-state transition.
    Any(u32),
    /// Outgoing transition of a state.
    State(StateIndex, u32),
}

/// A running cross-fade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Active {
    /// Destination.
    pub to: Playing,
    /// 0 to 1.
    pub progress: f32,
    /// In seconds, or in the normalised time of the state being left.
    duration: f32,
    /// `duration` is in seconds.
    fixed: bool,
    /// The transition.
    pub which: TransitionRef,
}

/// Where a layer blends from.
#[derive(Clone, Debug, PartialEq)]
pub enum From {
    /// A playing state.
    State(Playing),
    /// The static pose captured when a transition was interrupted: slots and values before layer weighting.
    Snapshot(Vec<(Slot, f32)>),
}

/// One layer's state machine at run time.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerRun {
    /// Current state, or the snapshot an interrupting transition blends from.
    pub from: From,
    /// The state whose transitions count as the current state's (the source after an interruption).
    pub current: StateIndex,
    /// The state that exits when the running cross-fade ends: the one it left first, whatever interrupted it since.
    /// Without a cross-fade the current state. This is what Unity reports as a layer's current state.
    pub leaving: StateIndex,
    /// Cross-fade in progress.
    pub active: Option<Active>,
    /// What the layer blended from in the update a transition ended: Unity still evaluates it then (ADR 0185).
    pub(crate) past: Option<From>,
    /// A cross-fade ended in this update: the next transition waits for the next one, and an exit time reached in
    /// this one is missed (recorded, ADR 0185).
    settled: bool,
}

/// The states a fired transition exits, in order, and then enters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fired {
    /// An interrupted cross-fade's destination, then the source of a transition without a cross-fade.
    pub exited: [Option<StateIndex>; 2],
    /// The destination.
    pub entered: StateIndex,
}

/// What a layer needs to run: its state machine, the clips and the parameters.
pub struct Ctx<'a> {
    /// State machine.
    pub sm: &'a StateMachine,
    /// All clips.
    pub clips: &'a [BoundClip],
    /// State entries.
    pub decls: &'a [Entry],
}

impl Ctx<'_> {
    fn state(&self, s: StateIndex) -> &State {
        &self.sm.states[s as usize]
    }

    fn transition(&self, t: TransitionRef) -> &Transition {
        match t {
            TransitionRef::Any(i) => &self.sm.any_state_transitions[i as usize],
            TransitionRef::State(s, i) => &self.state(s).transitions[i as usize],
        }
    }

    fn length(&self, s: StateIndex, params: &[f32]) -> f32 {
        motion::length(self.state(s).motion.as_ref(), self.clips, params)
    }

    /// Normalised time a state moves per second. A negative speed plays the motion backwards while time runs on; only
    /// a negative speed parameter runs time backwards (recorded, ADR 0183).
    fn rate(&self, s: StateIndex, params: &[f32]) -> f32 {
        let st = self.state(s);
        st.speed.abs() * st.speed_param.map_or(1.0, |sp| params[sp as usize]) / self.length(s, params)
    }

    /// The part of a cross-fade of `duration` that passes in a second. One that is not in seconds follows the state
    /// being left as it plays now, and stands still with it (recorded, ADR 0183).
    fn fade_rate(&self, duration: f32, fixed: bool, leaving: StateIndex, params: &[f32]) -> f32 {
        if fixed {
            1.0 / duration
        } else {
            self.rate(leaving, params).abs() / duration
        }
    }

    fn enter(&self, s: StateIndex, offset: f32, params: &[f32]) -> Playing {
        let time = self.state(s).time_param.map_or(offset, |p| params[p as usize]);
        Playing {
            state: s,
            time,
            prev: time,
        }
    }

    fn advance(&self, p: &mut Playing, params: &[f32], dt: f32) {
        let s = self.state(p.state);
        p.prev = p.time;
        p.time = match s.time_param {
            Some(tp) => params[tp as usize],
            None => p.time + dt * self.rate(p.state, params),
        };
    }

    /// The first entry transition whose conditions hold, else the default state. Consumes its triggers.
    fn entry(&self, params: &mut [f32]) -> StateIndex {
        for t in &self.sm.entry_transitions {
            if let TransitionDest::State { state: s } = t.dest
                && t.conditions.iter().all(|c| holds(c, params))
            {
                self.consume(t, params);
                return s;
            }
        }
        self.sm.default_state
    }

    fn consume(&self, t: &Transition, params: &mut [f32]) {
        for c in &t.conditions {
            if self.decls[c.param as usize].kind == EntryKind::Trigger {
                params[c.param as usize] = 0.0;
            }
        }
    }
}

/// Whether some transition of `sm` can interrupt a cross-fade.
pub(crate) fn interrupts(sm: &StateMachine) -> bool {
    let mut all = sm.states.iter().flat_map(|s| &s.transitions);
    !sm.any_state_transitions.is_empty() || all.any(|t| t.interruption != InterruptionSource::None)
}

fn holds(c: &Condition, params: &[f32]) -> bool {
    let v = params[c.param as usize];
    match c.mode {
        ConditionMode::If => v != 0.0,
        ConditionMode::IfNot => v == 0.0,
        ConditionMode::Greater => v > c.threshold,
        ConditionMode::Less => v < c.threshold,
        ConditionMode::Equals => v == c.threshold,
        ConditionMode::NotEqual => v != c.threshold,
    }
}

/// Whether the exit time `e` was reached during the last advance of `p`: on the first frame that reaches it,
/// every cycle for `e < 1`, once otherwise; the time a state starts at does not count (exit time 0 fires at 1, #54). Whether the motion loops does not matter: Unity's normalised time keeps
/// counting past a non-looping clip's end, and an empty state's too (probed in the SDK host project).
fn exit_reached(p: &Playing, e: f32) -> bool {
    exit_point(p, e).is_some()
}

/// The normalised time at which the exit time `e` was reached during the last advance of `p`, if it was.
fn exit_point(p: &Playing, e: f32) -> Option<f32> {
    let (prev, cur) = (p.prev, p.time);
    // Unity takes a negative exit time for 0 (recorded, ADR 0183).
    let e = e.max(0.0);
    let mut point = if e < 1.0 { (prev - e).ceil().max(0.0) + e } else { e };
    if point <= prev {
        if e >= 1.0 {
            return None;
        }
        point += 1.0;
    }
    (point >= prev && point <= cur).then_some(point)
}

/// Which playing state a candidate transition reads its exit time from.
#[derive(Clone, Copy, PartialEq)]
enum Clock {
    From,
    To,
}

impl LayerRun {
    /// Starts the layer in its entry state.
    pub fn start(ctx: &Ctx, params: &mut [f32]) -> Self {
        let s = ctx.entry(params);
        LayerRun {
            from: From::State(ctx.enter(s, 0.0, params)),
            current: s,
            leaving: s,
            active: None,
            past: None,
            settled: false,
        }
    }

    /// Whether a transition could interrupt the running cross-fade.
    pub(crate) fn interruptible(&self, ctx: &Ctx) -> bool {
        self.active.as_ref().is_some_and(|a| {
            !ctx.sm.any_state_transitions.is_empty() || ctx.transition(a.which).interruption != InterruptionSource::None
        })
    }

    /// The state the layer is in or heading to.
    pub fn target(&self) -> StateIndex {
        self.active.map_or(self.current, |a| a.to.state)
    }

    /// Advances time and the cross-fade; a finished cross-fade makes its destination current and exits the state it
    /// came from, which is returned (recorded in Unity, ADR 0162).
    pub fn advance(&mut self, ctx: &Ctx, params: &[f32], dt: f32) -> Option<StateIndex> {
        self.past = None;
        self.settled = false;
        if let From::State(p) = &mut self.from {
            ctx.advance(p, params, dt);
        }
        let a = self.active.as_mut()?;
        ctx.advance(&mut a.to, params, dt);
        a.progress += dt * ctx.fade_rate(a.duration, a.fixed, self.leaving, params);
        if a.progress < 1.0 {
            return None;
        }
        let to = a.to;
        self.settled = true;
        self.past = Some(std::mem::replace(&mut self.from, From::State(to)));
        self.current = to.state;
        self.active = None;
        Some(std::mem::replace(&mut self.leaving, to.state))
    }

    /// The transition to take this frame, if any. Any-state transitions come first; during a cross-fade the
    /// interruption source adds the source's and/or destination's transitions.
    pub fn select(&self, ctx: &Ctx, params: &[f32]) -> Option<TransitionRef> {
        if self.settled {
            return None;
        }
        let any = (0..ctx.sm.any_state_transitions.len() as u32).map(|i| (TransitionRef::Any(i), Clock::From));
        let of = |s: StateIndex, clock| {
            (0..ctx.state(s).transitions.len() as u32).map(move |i| (TransitionRef::State(s, i), clock))
        };
        let Some(a) = &self.active else {
            return any
                .chain(of(self.current, Clock::From))
                .find(|&(t, c)| self.valid(ctx, params, t, c))
                .map(|(t, _)| t);
        };
        let tr = ctx.transition(a.which);
        let (src, dst) = (of(self.current, Clock::From), of(a.to.state, Clock::To));
        let queue: Vec<(TransitionRef, Clock)> = match tr.interruption {
            InterruptionSource::None => any.collect(),
            InterruptionSource::Source => any.chain(src).collect(),
            InterruptionSource::Destination => any.chain(dst).collect(),
            InterruptionSource::SourceThenDestination => any.chain(src).chain(dst).collect(),
            InterruptionSource::DestinationThenSource => any.chain(dst).chain(src).collect(),
        };
        for (t, clock) in queue {
            let valid = self.valid(ctx, params, t, clock);
            if t == a.which {
                // An any-state transition may interrupt itself; a state's only when unordered, and then it
                // restarts every frame its conditions hold (recorded in Unity, interruption_self_restart).
                if valid && (matches!(t, TransitionRef::Any(_)) || !tr.ordered_interruption) {
                    return Some(t);
                }
                if tr.ordered_interruption {
                    return None;
                }
            } else if valid {
                return Some(t);
            }
        }
        None
    }

    fn valid(&self, ctx: &Ctx, params: &[f32], t: TransitionRef, clock: Clock) -> bool {
        let tr = ctx.transition(t);
        if tr.conditions.is_empty() && !tr.has_exit_time {
            // Unity ignores transitions with neither.
            return false;
        }
        if matches!(t, TransitionRef::Any(_))
            && !tr.can_transition_to_self
            && tr.dest == (TransitionDest::State { state: self.target() })
        {
            return false;
        }
        if tr.has_exit_time {
            let playing = match (clock, &self.from, &self.active) {
                (Clock::To, _, Some(a)) => a.to,
                (Clock::From, From::State(p), _) => *p,
                (Clock::From, From::Snapshot(_), Some(a)) if matches!(t, TransitionRef::Any(_)) => a.to,
                _ => return false,
            };
            if !exit_reached(&playing, tr.exit_time) {
                return false;
            }
        }
        tr.conditions.iter().all(|c| holds(c, params))
    }

    /// Takes transition `t`. `snapshot` is the layer's current pose, required when a cross-fade is interrupted.
    /// Returns the exited and entered states.
    pub fn fire(
        &mut self,
        ctx: &Ctx,
        params: &mut [f32],
        t: TransitionRef,
        snapshot: Option<Vec<(Slot, f32)>>,
    ) -> Fired {
        let tr = ctx.transition(t);
        ctx.consume(tr, params);
        let dest = match tr.dest {
            TransitionDest::State { state: s } => s,
            TransitionDest::Exit => ctx.entry(params),
        };
        let mut exited = [None; 2];
        if let Some(old) = self.active.take() {
            exited[0] = Some(old.to.state);
            self.from = From::Snapshot(snapshot.unwrap_or_default());
            self.current = match t {
                TransitionRef::State(s, _) => s,
                TransitionRef::Any(_) => old.to.state,
            };
        }
        // A transition taken at its exit time starts there: the rest of the frame already counts (recorded, #54).
        let over = match (&self.from, t) {
            (From::State(p), TransitionRef::State(s, _)) if tr.has_exit_time && p.state == s => {
                match exit_point(p, tr.exit_time) {
                    Some(at) if ctx.state(s).time_param.is_none() => (p.time - at) / ctx.rate(s, params),
                    _ => 0.0,
                }
            }
            _ => 0.0,
        };
        let mut to = ctx.enter(dest, tr.offset, params);
        if over > 0.0 {
            ctx.advance(&mut to, params, over);
        }
        let progress = if tr.duration > 0.0 {
            over * ctx.fade_rate(tr.duration, tr.fixed_duration, self.leaving, params)
        } else {
            1.0
        };
        if progress < 1.0 {
            self.active = Some(Active {
                to,
                progress,
                duration: tr.duration,
                fixed: tr.fixed_duration,
                which: t,
            });
        } else {
            self.past = Some(std::mem::replace(&mut self.from, From::State(to)));
            self.current = dest;
            exited[1] = Some(std::mem::replace(&mut self.leaving, dest));
        }
        Fired { exited, entered: dest }
    }
}
