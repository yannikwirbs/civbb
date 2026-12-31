//! Mecanim layer state machines: entry, any-state and exit transitions, exit time, interruption, triggers (ADR 0008).

use civbb_format::animator::{
    Condition, ConditionMode, InterruptionSource, State, StateIndex, StateMachine, Transition, TransitionDest,
};
use civbb_format::state::{Entry, EntryIndex, EntryKind};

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
    /// It started in the last update, so nothing could interrupt it yet.
    fresh: bool,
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
    /// The state the layer is in, during a cross-fade the one it leaves: its transitions are the source's, and it exits when
    /// the fade ends, whatever interrupted that since (recorded, ADR 0211). What Unity reports as a layer's current state.
    pub current: StateIndex,
    /// Cross-fade in progress.
    pub active: Option<Active>,
    /// What the layer blended from in the update a transition ended, and the state it left: Unity still evaluates it then
    /// (ADR 0185).
    pub(crate) past: Option<(From, StateIndex)>,
}

/// A transition to take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Taken {
    which: TransitionRef,
    /// Seconds since its exit time.
    over: f32,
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

    /// The state `t` leads to now, through the entry transitions and junctions on its way. All conditions passed are
    /// tested first, then their triggers consumed (recorded, ADR 0211).
    fn follow(&self, t: &Transition, params: &mut [f32]) -> StateIndex {
        let mut used: Vec<EntryIndex> = Vec::new();
        let mut take = |conditions: &[Condition]| {
            let params = conditions.iter().map(|c| c.param);
            used.extend(params.filter(|&p| self.decls[p as usize].kind == EntryKind::Trigger));
        };
        take(&t.conditions);
        let met = |conditions: &[Condition]| conditions.iter().all(|c| holds(c, params));
        let mut dest = t.dest;
        // Ends: entry transitions don't lead to the exit, and a junction only to earlier ones.
        let state = loop {
            let (next, default) = match dest {
                TransitionDest::State { state } => break state,
                TransitionDest::Exit => {
                    let mut entries = self
                        .sm
                        .entry_transitions
                        .iter()
                        .filter(|t| t.dest != TransitionDest::Exit);
                    let next = entries.find(|t| met(&t.conditions)).map(|t| (t.dest, &t.conditions));
                    (next, self.sm.default_state)
                }
                TransitionDest::Junction { junction } => {
                    let j = &self.sm.junctions[junction as usize];
                    let next = j.branches.iter().find(|b| met(&b.conditions));
                    (next.map(|b| (b.dest, &b.conditions)), j.default_state)
                }
            };
            let Some((next, conditions)) = next else { break default };
            take(conditions);
            dest = next;
        };
        for p in used {
            params[p as usize] = 0.0;
        }
        state
    }
}

/// Whether some transition of `sm` can interrupt a cross-fade.
pub(crate) fn interrupts(sm: &StateMachine) -> bool {
    let mut all = (sm.states.iter().flat_map(|s| &s.transitions)).chain(&sm.any_state_transitions);
    all.any(|t| t.interruption != InterruptionSource::None)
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

/// The normalised time at which the exit time `e` was reached during the last advance of `p`, if it was: on the first
/// frame that reaches it, every cycle for `e <= 1`, once above (recorded, ADR 0318); the time a state starts at does not
/// count (exit time 0 fires at 1, #54). Whether the motion loops does not matter: Unity's normalised time keeps counting
/// past a non-looping clip's end, and an empty state's too (probed in the SDK host project).
fn exit_point(p: &Playing, e: f32) -> Option<f32> {
    let (prev, cur) = (p.prev, p.time);
    // Unity takes a negative exit time for 0 (recorded, ADR 0183).
    let e = e.max(0.0);
    let mut point = if e <= 1.0 { (prev - e).ceil().max(0.0) + e } else { e };
    if point <= prev {
        if e > 1.0 {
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
    /// Starts the layer in its default state; Unity asks the entry transitions only after an exit (recorded, ADR 0211).
    pub fn start(ctx: &Ctx, params: &[f32]) -> Self {
        let s = ctx.sm.default_state;
        LayerRun {
            from: From::State(ctx.enter(s, 0.0, params)),
            current: s,
            active: None,
            past: None,
        }
    }

    /// Whether a transition could interrupt the running cross-fade.
    pub(crate) fn interruptible(&self, ctx: &Ctx) -> bool {
        (self.active.as_ref()).is_some_and(|a| ctx.transition(a.which).interruption != InterruptionSource::None)
    }

    /// The state the layer is in or heading to.
    pub fn target(&self) -> StateIndex {
        self.active.map_or(self.current, |a| a.to.state)
    }

    /// Advances time and the cross-fade.
    pub fn advance(&mut self, ctx: &Ctx, params: &[f32], dt: f32) {
        self.past = None;
        if let From::State(p) = &mut self.from {
            ctx.advance(p, params, dt);
        }
        if let Some(a) = &mut self.active {
            a.progress += dt * ctx.fade_rate(a.duration, a.fixed, self.current, params);
        }
    }

    /// Advances a cross-fade's destination, whose exit times so are met an update late (recorded, ADR 0211), and ends a cross-fade that has run its time and that no transition interrupted in this last update either (recorded, ADR
    /// 0211): its destination becomes current, and the state it came from, which is returned, exits (ADR 0162). Its
    /// own transitions wait for the next update, and an exit time reached in this one is missed (recorded, ADR 0185).
    pub fn settle(&mut self, ctx: &Ctx, params: &[f32], dt: f32) -> Option<StateIndex> {
        let a = self.active.as_mut()?;
        ctx.advance(&mut a.to, params, dt);
        a.fresh = false;
        let to = self.active.as_ref().filter(|a| a.progress >= 1.0)?.to;
        self.active = None;
        self.past = Some((std::mem::replace(&mut self.from, From::State(to)), self.current));
        Some(std::mem::replace(&mut self.current, to.state))
    }

    /// The transition to take this frame, if any. Any-state transitions come first. During a cross-fade only one with an
    /// interruption source lets others in: any-state transitions, then the source's and/or destination's.
    pub fn select(&mut self, ctx: &Ctx, params: &[f32]) -> Option<Taken> {
        let any = (0..ctx.sm.any_state_transitions.len() as u32).map(|i| (TransitionRef::Any(i), Clock::From));
        let of = |s: StateIndex, clock| {
            (0..ctx.state(s).transitions.len() as u32).map(move |i| (TransitionRef::State(s, i), clock))
        };
        let Some(a) = &self.active else {
            return any.chain(of(self.current, Clock::From)).find_map(|(t, clock)| {
                let tr = ctx.transition(t);
                // Asked only here: a cross-fade can be interrupted by one to a state it already blends (recorded).
                let same = tr.dest == (TransitionDest::State { state: self.current });
                let over = self
                    .reached(ctx, params, t, clock)
                    .filter(|_| !same || tr.can_transition_to_self)?;
                tr.conditions
                    .iter()
                    .all(|c| holds(c, params))
                    .then_some(Taken { which: t, over })
            });
        };
        let tr = ctx.transition(a.which);
        let (src, dst) = (of(self.current, Clock::From), of(a.to.state, Clock::To));
        let queue: Vec<(TransitionRef, Clock)> = match tr.interruption {
            InterruptionSource::None => return None,
            InterruptionSource::Source => any.chain(src).collect(),
            InterruptionSource::Destination => any.chain(dst).collect(),
            InterruptionSource::SourceThenDestination => any.chain(src).chain(dst).collect(),
            // An ordered one that is not the source's own, but an earlier destination's, leaves the source out (recorded).
            InterruptionSource::DestinationThenSource
                if tr.ordered_interruption && matches!(a.which, TransitionRef::State(s, _) if s != self.current) =>
            {
                any.chain(dst).collect()
            }
            InterruptionSource::DestinationThenSource => any.chain(dst).chain(src).collect(),
        };
        let mut extra = 0.0;
        for (t, clock) in queue {
            // An ordered one shuts out those after it. An unordered one restarts every frame its conditions hold (recorded
            // in Unity, interruption_self_restart).
            if t == a.which && clock == Clock::From && tr.ordered_interruption {
                break;
            }
            let over = self.reached(ctx, params, t, clock);
            let met = ctx.transition(t).conditions.iter().all(|c| holds(c, params));
            if let (Some(over), true) = (over, met) {
                return Some(Taken { which: t, over });
            }
            extra = over.unwrap_or(0.0);
        }
        // When the last one asked reached its exit time, but not its conditions, the running one gets its overshoot (recorded).
        let more = extra * ctx.fade_rate(a.duration, a.fixed, self.current, params);
        if let Some(a) = &mut self.active {
            a.progress += more;
        }
        None
    }

    /// Whether the exit time of `t`, if it has one, was reached in this update, and how many seconds ago.
    fn reached(&self, ctx: &Ctx, params: &[f32], t: TransitionRef, clock: Clock) -> Option<f32> {
        let tr = ctx.transition(t);
        if !tr.has_exit_time {
            // Unity ignores transitions with neither an exit time nor conditions.
            return (!tr.conditions.is_empty()).then_some(0.0);
        }
        let playing = match (clock, &self.from, &self.active) {
            (Clock::To, _, Some(a)) => a.to,
            (Clock::From, From::State(p), _) => *p,
            // An interruption stopped the source's time.
            _ => return None,
        };
        // A destination just entered has reached the time it starts at (recorded, ADR 0211).
        let started = clock == Clock::To && self.active.as_ref().is_some_and(|a| a.fresh);
        let at = match exit_point(&playing, tr.exit_time) {
            None if started && playing.prev == tr.exit_time.max(0.0) => playing.prev,
            at => at?,
        };
        // A transition taken at its exit time starts there: the rest of the frame already counts (recorded, #54).
        let driven = ctx.state(playing.state).time_param.is_some();
        Some(if driven {
            0.0
        } else {
            (playing.time - at) / ctx.rate(playing.state, params)
        })
    }

    /// Takes a transition. `snapshot` is the layer's current pose, required when a cross-fade is interrupted. Returns the
    /// exited and entered states.
    pub fn fire(
        &mut self,
        ctx: &Ctx,
        params: &mut [f32],
        Taken { which: t, over }: Taken,
        snapshot: Option<Vec<(Slot, f32)>>,
    ) -> Fired {
        let tr = ctx.transition(t);
        let dest = ctx.follow(tr, params);
        let mut exited = [None; 2];
        if let Some(old) = self.active.take() {
            exited[0] = Some(old.to.state);
            self.from = From::Snapshot(snapshot.unwrap_or_default());
        }
        let mut to = ctx.enter(dest, tr.offset, params);
        if over > 0.0 {
            ctx.advance(&mut to, params, over);
        }
        let progress = if tr.duration > 0.0 {
            over * ctx.fade_rate(tr.duration, tr.fixed_duration, self.current, params)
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
                fresh: true,
            });
        } else {
            self.past = Some((std::mem::replace(&mut self.from, From::State(to)), self.current));
            exited[1] = Some(std::mem::replace(&mut self.current, dest));
        }
        Fired { exited, entered: dest }
    }
}
