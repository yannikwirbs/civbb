//! Controller input (ADRs 0124 to 0126): the action set with a grip and an aim pose, a stick, trigger, grip and thumb
//! touch per hand, jump, stick click (ADR 0131), use, talk (ADR 0170), menu (ADR 0130) and calibrate buttons, its
//! suggested bindings for the common controllers, body trackers by role (ADR 0128), hand joints (ADR 0129), eye gaze
//! and face weights (ADR 0132), and each frame's head, hand, joint, tracker and gaze poses in the session's space with
//! the controls' state; a vibration output per hand (ADR 0133).

use crate::face::{Face, Trackers as FaceTrackers};
use crate::{Result, xr};

/// Hands in [`Poses`] order.
const HANDS: [&str; 2] = ["/user/hand/left", "/user/hand/right"];

/// XR_HTCX_vive_tracker_interaction's roles under `/user/vive_tracker_htcx/role/`, in [`Poses::trackers`] order:
/// waist, chest, feet, elbows, knees (left before right).
pub const TRACKERS: [&str; 8] = [
    "waist",
    "chest",
    "left_foot",
    "right_foot",
    "left_elbow",
    "right_elbow",
    "left_knee",
    "right_knee",
];

/// One interaction profile's controls under `.../input/`; `None` where it has none.
struct Profile {
    path: &'static str,
    /// Each hand's thumbstick or trackpad.
    stick: Option<&'static str>,
    /// Each stick's click (left, right; ADR 0131): the left one runs, the one hand's opens the menu one-handed.
    click: [Option<&'static str>; 2],
    /// The right hand's jump button.
    jump: Option<&'static str>,
    /// The right hand's use button: sit down or stand up (ADR 0126).
    interact: Option<&'static str>,
    /// Each hand's talk button (ADR 0170).
    talk: [Option<&'static str>; 2],
    /// The right trackpad's click where no button is free (the Vive wand): its upper part talks, the rest is the use
    /// button ([`Pad`]).
    pad: Option<&'static str>,
    /// The left hand's button that asks for calibration: the menu button, B on the Index (its menu button is
    /// the system's), Y on Touch (ADR 0143).
    calibrate: &'static str,
    /// The button that opens the expression menu and goes back in it (ADR 0130): its hand (0 left, 1 right) and
    /// input; `None` where no button is free (the Vive wand, Touch): a short press of the calibrate button, which
    /// then calibrates when held (ADR 0135, ADR 0143).
    menu: Option<(usize, &'static str)>,
    /// Each hand's trigger: its pull, and whether the index finger touches it.
    trigger: Option<&'static str>,
    trigger_touch: Option<&'static str>,
    /// Each hand's grip, the middle, ring and little fingers' (a button reads 0 or 1).
    squeeze: Option<&'static str>,
    /// Where the thumb rests, per hand (left, right): touching any of them curls it.
    thumb: [&'static [&'static str]; 2],
}

const PROFILES: [Profile; 4] = [
    Profile {
        path: "/interaction_profiles/khr/simple_controller",
        stick: None,
        click: [None, None],
        jump: None,
        interact: Some("select/click"),
        talk: [Some("select/click"), None],
        pad: None,
        calibrate: "menu/click",
        menu: Some((1, "menu/click")),
        trigger: None,
        trigger_touch: None,
        squeeze: None,
        thumb: [&[], &[]],
    },
    Profile {
        path: "/interaction_profiles/oculus/touch_controller",
        stick: Some("thumbstick"),
        click: [Some("thumbstick/click"), Some("thumbstick/click")],
        jump: Some("a/click"),
        interact: Some("b/click"),
        talk: [Some("x/click"), None],
        pad: None,
        // The left menu button opens SteamVR's dashboard on Quest (ALVR, Link): Y is shared instead (ADR 0143).
        calibrate: "y/click",
        menu: None,
        trigger: Some("trigger/value"),
        trigger_touch: Some("trigger/touch"),
        squeeze: Some("squeeze/value"),
        thumb: [
            &["x/touch", "y/touch", "thumbstick/touch", "thumbrest/touch"],
            &["a/touch", "b/touch", "thumbstick/touch", "thumbrest/touch"],
        ],
    },
    Profile {
        path: "/interaction_profiles/htc/vive_controller",
        stick: Some("trackpad"),
        click: [Some("trackpad/click"), None],
        jump: Some("menu/click"),
        interact: None,
        talk: [None, None],
        pad: Some("trackpad/click"),
        calibrate: "menu/click",
        menu: None,
        trigger: Some("trigger/value"),
        trigger_touch: None,
        squeeze: Some("squeeze/click"),
        thumb: [&["trackpad/touch"], &["trackpad/touch"]],
    },
    Profile {
        path: "/interaction_profiles/valve/index_controller",
        stick: Some("thumbstick"),
        click: [Some("thumbstick/click"), Some("thumbstick/click")],
        jump: Some("a/click"),
        interact: Some("b/click"),
        // The trackpads have no click, but the runtime makes a button of their force.
        talk: [Some("trackpad/force"), Some("trackpad/force")],
        pad: None,
        calibrate: "b/click",
        menu: Some((0, "a/click")),
        trigger: Some("trigger/value"),
        trigger_touch: Some("trigger/touch"),
        squeeze: Some("squeeze/value"),
        thumb: [
            &["a/touch", "b/touch", "thumbstick/touch", "trackpad/touch"],
            &["a/touch", "b/touch", "thumbstick/touch", "trackpad/touch"],
        ],
    },
];

/// How long the shared button (ADR 0135) is held to calibrate rather than open the menu, in nanoseconds.
const HOLD: i64 = 1_000_000_000;

/// The shared button's presses (ADR 0135): a short one on release, a hold once it lasts [`HOLD`].
#[derive(Clone, Copy, Debug, Default)]
struct Hold {
    /// When the button went down, while it is down.
    down: Option<i64>,
    /// This press was a hold.
    held: bool,
}

impl Hold {
    /// The button is `down` at `now` (nanoseconds): whether a short press ended, and whether a hold was reached.
    fn update(&mut self, down: bool, now: i64) -> (bool, bool) {
        match (down, self.down) {
            (true, None) => {
                *self = Hold {
                    down: Some(now),
                    held: false,
                };
                (false, false)
            }
            (true, Some(since)) => {
                let reached = !self.held && now - since >= HOLD;
                self.held |= reached;
                (false, reached)
            }
            (false, Some(_)) => {
                self.down = None;
                (!self.held, false)
            }
            (false, None) => (false, false),
        }
    }
}

/// The shared trackpad's click (ADR 0170): where the thumb is as it goes down decides what it is until it comes up.
#[derive(Clone, Copy, Debug, Default)]
struct Pad {
    down: bool,
    /// This click began in the upper part.
    talk: bool,
}

/// How far up the trackpad its upper part begins, -1 to 1.
const UPPER: f32 = 0.3;

impl Pad {
    /// The trackpad is clicked (`down`) with the thumb at height `y`: whether to talk, and whether use was pressed.
    fn update(&mut self, down: bool, y: f32) -> (bool, bool) {
        let pressed = down && !self.down;
        if pressed {
            self.talk = y >= UPPER;
        }
        self.down = down;
        (down && self.talk, pressed && !self.talk)
    }
}

/// One hand's finger controls; the gesture they make is the client's (ADR 0126).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fingers {
    /// The trigger's pull, 0 to 1.
    pub trigger: f32,
    /// The index finger touches the trigger (controllers without the sensor report only the pull).
    pub trigger_touch: bool,
    /// The grip, 0 to 1: the middle, ring and little fingers.
    pub squeeze: f32,
    /// The thumb rests on a button, stick, trackpad or thumb rest.
    pub thumb: bool,
}

/// One hand's 26 joints as XR_EXT_hand_tracking orders them (`xr::HandJoint`: palm, wrist, then thumb metacarpal to
/// tip and each finger's metacarpal to tip); each joint looks along its bone towards the fingertip (-Z), +Y out of the
/// back of the hand.
pub type Joints = [xr::Posef; xr::HAND_JOINT_COUNT];

/// One frame's tracked poses in the session's space and the controls' state; a pose is `None` where the runtime has
/// no valid position and orientation (tracking lost, or the controller is off).
#[derive(Clone, Copy, Debug, Default)]
pub struct Poses {
    /// The headset: the point between the eyes, looking along -Z.
    pub head: Option<xr::Posef>,
    /// Where each hand holds its controller (left, right), the IK's hand device.
    pub grips: [Option<xr::Posef>; 2],
    /// Where each controller points (left, right), for pointers.
    pub aims: [Option<xr::Posef>; 2],
    /// Each hand's stick (left, right), x right and y up, -1 to 1; centred on controllers without one.
    pub sticks: [[f32; 2]; 2],
    /// Each hand's fingers (left, right); `None` on controllers without a trigger or grip.
    pub fingers: [Option<Fingers>; 2],
    /// Each hand's joints (left, right); `None` without XR_EXT_hand_tracking, while the runtime tracks no hand, or
    /// while any joint lacks a valid position and orientation.
    pub hands: [Option<Joints>; 2],
    /// Each body tracker by role ([`TRACKERS`] order); all `None` without XR_HTCX_vive_tracker_interaction.
    pub trackers: [Option<xr::Posef>; 8],
    /// Where the eyes look (XR_EXT_eye_gaze_interaction): from between them along -Z; `None` without the extension
    /// or eye tracking.
    pub gaze: Option<xr::Posef>,
    /// The face's expression weights; `None` without a face tracker or while it reports none.
    pub face: Option<Face>,
    /// The jump button went down since the last frame.
    pub jump: bool,
    /// Each stick (left, right) was clicked since the last frame.
    pub clicks: [bool; 2],
    /// The use button went down since the last frame.
    pub interact: bool,
    /// A talk button is held (ADR 0170).
    pub talk: bool,
    /// The calibrate button went down since the last frame.
    pub calibrate: bool,
    /// The menu button went down since the last frame.
    pub menu: bool,
}

/// One vibration of a controller (ADR 0133).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pulse {
    /// How long it lasts; 0 is the runtime's shortest.
    pub seconds: f32,
    /// Its frequency in hertz; 0 leaves it to the runtime.
    pub frequency: f32,
    /// Its strength, 0 to 1.
    pub amplitude: f32,
}

/// The action set and the spaces its poses are located from.
pub(crate) struct Input {
    // Spaces before their actions and the set.
    grip_spaces: [xr::Space; 2],
    aim_spaces: [xr::Space; 2],
    /// One per [`TRACKERS`] role; empty without the extension.
    tracker_spaces: Vec<xr::Space>,
    /// Left and right; `None` without XR_EXT_hand_tracking.
    hand_trackers: Option<[xr::HandTracker; 2]>,
    /// `None` without XR_EXT_eye_gaze_interaction.
    gaze_space: Option<xr::Space>,
    face: Option<FaceTrackers>,
    head: xr::Space,
    space: xr::Space,
    hands: [xr::Path; 2],
    stick: xr::Action<xr::Vector2f>,
    trigger: xr::Action<f32>,
    trigger_touch: xr::Action<bool>,
    squeeze: xr::Action<f32>,
    thumb: xr::Action<bool>,
    jump: xr::Action<bool>,
    click: xr::Action<bool>,
    interact: xr::Action<bool>,
    talk: xr::Action<bool>,
    /// The click that talks or uses by where the thumb is (ADR 0170), and its state.
    pad: xr::Action<bool>,
    halves: Pad,
    calibrate: xr::Action<bool>,
    menu: xr::Action<bool>,
    /// The calibrate button of a profile without a menu button (ADR 0135), and its presses.
    shared: xr::Action<bool>,
    hold: Hold,
    haptic: xr::Action<xr::Haptic>,
    _grip: xr::Action<xr::Posef>,
    _aim: xr::Action<xr::Posef>,
    _tracker: Option<xr::Action<xr::Posef>>,
    _gaze: Option<xr::Action<xr::Posef>>,
    set: xr::ActionSet,
}

impl Input {
    /// Creates the actions, suggests their bindings and attaches them to `session` (once per session, before any
    /// sync); poses are located in `space`. `trackers`: XR_HTCX_vive_tracker_interaction is enabled; `hands`:
    /// XR_EXT_hand_tracking is and the system tracks hands. Eye gaze and face trackers where their extensions are
    /// enabled.
    pub(crate) fn new(
        instance: &xr::Instance,
        session: &xr::Session<xr::Vulkan>,
        trackers: bool,
        hands_tracked: bool,
        space: xr::Space,
    ) -> Result<Self> {
        let set = instance.create_action_set("player", "Player", 0)?;
        let hands = HANDS.map(|h| instance.string_to_path(h));
        let hands = [hands[0]?, hands[1]?];
        let grip = set.create_action::<xr::Posef>("grip", "Hand grip", &hands)?;
        let aim = set.create_action::<xr::Posef>("aim", "Hand aim", &hands)?;
        let stick = set.create_action::<xr::Vector2f>("stick", "Move and turn", &hands)?;
        let trigger = set.create_action::<f32>("trigger", "Trigger", &hands)?;
        let trigger_touch = set.create_action::<bool>("trigger_touch", "Index finger on the trigger", &hands)?;
        let squeeze = set.create_action::<f32>("squeeze", "Grip", &hands)?;
        let thumb = set.create_action::<bool>("thumb", "Thumb down", &hands)?;
        let jump = set.create_action::<bool>("jump", "Jump", &[])?;
        let click = set.create_action::<bool>("click", "Stick click", &hands)?;
        let interact = set.create_action::<bool>("interact", "Sit or stand up", &[])?;
        let talk = set.create_action::<bool>("talk", "Talk; mute or unmute an open microphone", &[])?;
        let pad = set.create_action::<bool>("pad", "Upper part: talk; elsewhere: sit or stand up", &[])?;
        let calibrate = set.create_action::<bool>("calibrate", "Calibrate", &[])?;
        let menu = set.create_action::<bool>("menu", "Expression menu", &[])?;
        let shared = set.create_action::<bool>("shared", "Expression menu; hold to calibrate", &[])?;
        let haptic = set.create_action::<xr::Haptic>("haptic", "Vibration", &hands)?;
        for profile in PROFILES {
            let path = |p: &str| instance.string_to_path(p);
            let [left, right] = HANDS;
            let mut bindings = Vec::new();
            for (hand, thumbs) in HANDS.into_iter().zip(profile.thumb) {
                bindings.push(xr::Binding::new(&grip, path(&format!("{hand}/input/grip/pose"))?));
                bindings.push(xr::Binding::new(&aim, path(&format!("{hand}/input/aim/pose"))?));
                bindings.push(xr::Binding::new(&haptic, path(&format!("{hand}/output/haptic"))?));
                if let Some(s) = profile.stick {
                    bindings.push(xr::Binding::new(&stick, path(&format!("{hand}/input/{s}"))?));
                }
                if let Some(t) = profile.trigger {
                    bindings.push(xr::Binding::new(&trigger, path(&format!("{hand}/input/{t}"))?));
                }
                if let Some(t) = profile.trigger_touch {
                    bindings.push(xr::Binding::new(&trigger_touch, path(&format!("{hand}/input/{t}"))?));
                }
                if let Some(s) = profile.squeeze {
                    bindings.push(xr::Binding::new(&squeeze, path(&format!("{hand}/input/{s}"))?));
                }
                for t in thumbs {
                    bindings.push(xr::Binding::new(&thumb, path(&format!("{hand}/input/{t}"))?));
                }
            }
            for (action, inputs) in [(&click, profile.click), (&talk, profile.talk)] {
                for (hand, input) in HANDS.into_iter().zip(inputs) {
                    if let Some(i) = input {
                        bindings.push(xr::Binding::new(action, path(&format!("{hand}/input/{i}"))?));
                    }
                }
            }
            if let Some(j) = profile.jump {
                bindings.push(xr::Binding::new(&jump, path(&format!("{right}/input/{j}"))?));
            }
            if let Some(i) = profile.interact {
                bindings.push(xr::Binding::new(&interact, path(&format!("{right}/input/{i}"))?));
            }
            if let Some(p) = profile.pad {
                bindings.push(xr::Binding::new(&pad, path(&format!("{right}/input/{p}"))?));
            }
            let c = path(&format!("{left}/input/{}", profile.calibrate))?;
            match profile.menu {
                Some((hand, m)) => {
                    bindings.push(xr::Binding::new(&calibrate, c));
                    bindings.push(xr::Binding::new(&menu, path(&format!("{}/input/{m}", HANDS[hand]))?));
                }
                None => bindings.push(xr::Binding::new(&shared, c)),
            }
            instance.suggest_interaction_profile_bindings(path(profile.path)?, &bindings)?;
        }
        // Body trackers: one pose action, a role per subaction path, bound to each role's grip pose.
        let roles = (TRACKERS.iter())
            .map(|r| instance.string_to_path(&format!("/user/vive_tracker_htcx/role/{r}")))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let tracker = if trackers {
            let action = set.create_action::<xr::Posef>("tracker", "Body tracker", &roles)?;
            let bindings = (TRACKERS.iter())
                .map(|r| {
                    let p = instance.string_to_path(&format!("/user/vive_tracker_htcx/role/{r}/input/grip/pose"))?;
                    Ok(xr::Binding::new(&action, p))
                })
                .collect::<Result<Vec<_>>>()?;
            let profile = instance.string_to_path("/interaction_profiles/htc/vive_tracker_htcx")?;
            instance.suggest_interaction_profile_bindings(profile, &bindings)?;
            Some(action)
        } else {
            None
        };
        // Eye gaze: one pose action on the eye gaze profile.
        let gaze = if instance.exts().ext_eye_gaze_interaction.is_some() {
            let action = set.create_action::<xr::Posef>("gaze", "Eye gaze", &[])?;
            let p = instance.string_to_path("/user/eyes_ext/input/gaze_ext/pose")?;
            let profile = instance.string_to_path("/interaction_profiles/ext/eye_gaze_interaction")?;
            instance.suggest_interaction_profile_bindings(profile, &[xr::Binding::new(&action, p)])?;
            Some(action)
        } else {
            None
        };
        session.attach_action_sets(&[&set])?;
        let spaces = |action: &xr::Action<xr::Posef>| -> Result<[xr::Space; 2]> {
            let [l, r] = hands.map(|h| action.create_space(session, h, xr::Posef::IDENTITY));
            Ok([l?, r?])
        };
        Ok(Self {
            grip_spaces: spaces(&grip)?,
            aim_spaces: spaces(&aim)?,
            tracker_spaces: match &tracker {
                Some(t) => (roles.iter())
                    .map(|&r| t.create_space(session, r, xr::Posef::IDENTITY))
                    .collect::<std::result::Result<_, _>>()?,
                None => Vec::new(),
            },
            hand_trackers: if hands_tracked {
                Some([
                    session.create_hand_tracker(xr::Hand::LEFT)?,
                    session.create_hand_tracker(xr::Hand::RIGHT)?,
                ])
            } else {
                None
            },
            gaze_space: match &gaze {
                Some(g) => Some(g.create_space(session, xr::Path::NULL, xr::Posef::IDENTITY)?),
                None => None,
            },
            face: FaceTrackers::new(instance, session),
            head: session.create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY)?,
            space,
            hands,
            stick,
            trigger,
            trigger_touch,
            squeeze,
            thumb,
            jump,
            click,
            interact,
            talk,
            pad,
            halves: Pad::default(),
            calibrate,
            menu,
            shared,
            hold: Hold::default(),
            haptic,
            _grip: grip,
            _aim: aim,
            _tracker: tracker,
            _gaze: gaze,
            set,
        })
    }

    /// Syncs the actions, locates the head, hands, trackers and gaze and reads the face at `time`.
    pub(crate) fn poses(&mut self, session: &xr::Session<xr::Vulkan>, time: xr::Time) -> Result<Poses> {
        session.sync_actions(&[xr::ActiveActionSet::new(&self.set)])?;
        let shared = self.shared.state(session, xr::Path::NULL)?;
        let (short, held) = (self.hold).update(shared.is_active && shared.current_state, time.as_nanos());
        let locate = |space: &xr::Space| -> Result<Option<xr::Posef>> {
            let at = space.locate(&self.space, time)?;
            let valid = xr::SpaceLocationFlags::ORIENTATION_VALID | xr::SpaceLocationFlags::POSITION_VALID;
            Ok(at.location_flags.contains(valid).then_some(at.pose))
        };
        let pressed = |action: &xr::Action<bool>, hand: xr::Path| -> Result<bool> {
            let s = action.state(session, hand)?;
            Ok(s.changed_since_last_sync && s.current_state)
        };
        let stick = |hand: xr::Path| -> Result<[f32; 2]> {
            let s = self.stick.state(session, hand)?;
            Ok(if s.is_active {
                [s.current_state.x, s.current_state.y]
            } else {
                [0.0; 2]
            })
        };
        // Inactive actions read 0 and false.
        let mut sticks = [stick(self.hands[0])?, stick(self.hands[1])?];
        let pad = self.pad.state(session, xr::Path::NULL)?.current_state;
        let (pad_talks, pad_uses) = self.halves.update(pad, sticks[1][1]);
        if pad_talks {
            // The thumb rests there only to talk: it does not turn the player.
            sticks[1][0] = 0.0;
        }
        let fingers = |hand: xr::Path| -> Result<Option<Fingers>> {
            let (trigger, squeeze) = (self.trigger.state(session, hand)?, self.squeeze.state(session, hand)?);
            Ok((trigger.is_active || squeeze.is_active).then_some(Fingers {
                trigger: trigger.current_state,
                trigger_touch: self.trigger_touch.state(session, hand)?.current_state,
                squeeze: squeeze.current_state,
                thumb: self.thumb.state(session, hand)?.current_state,
            }))
        };
        let valid = xr::SpaceLocationFlags::ORIENTATION_VALID | xr::SpaceLocationFlags::POSITION_VALID;
        let joints = |tracker: &xr::HandTracker| -> Result<Option<Joints>> {
            let Some(at) = self.space.locate_hand_joints(tracker, time)? else {
                return Ok(None);
            };
            Ok((at.iter().all(|j| j.location_flags.contains(valid))).then(|| at.map(|j| j.pose)))
        };
        let hands = match &self.hand_trackers {
            Some([l, r]) => [joints(l)?, joints(r)?],
            None => [None; 2],
        };
        let mut trackers = [None; TRACKERS.len()];
        for (t, space) in trackers.iter_mut().zip(&self.tracker_spaces) {
            *t = locate(space)?;
        }
        Ok(Poses {
            head: locate(&self.head)?,
            grips: [locate(&self.grip_spaces[0])?, locate(&self.grip_spaces[1])?],
            aims: [locate(&self.aim_spaces[0])?, locate(&self.aim_spaces[1])?],
            sticks,
            fingers: [fingers(self.hands[0])?, fingers(self.hands[1])?],
            hands,
            trackers,
            gaze: self.gaze_space.as_ref().map(locate).transpose()?.flatten(),
            face: self.face.as_ref().map(|f| f.face(time)).transpose()?.flatten(),
            jump: pressed(&self.jump, xr::Path::NULL)?,
            clicks: [
                pressed(&self.click, self.hands[0])?,
                pressed(&self.click, self.hands[1])?,
            ],
            interact: pressed(&self.interact, xr::Path::NULL)? || pad_uses,
            talk: self.talk.state(session, xr::Path::NULL)?.current_state || pad_talks,
            calibrate: pressed(&self.calibrate, xr::Path::NULL)? || held,
            menu: pressed(&self.menu, xr::Path::NULL)? || short,
        })
    }

    /// Vibrates `hand`'s controller (0 left, 1 right), replacing a vibration still running there.
    pub(crate) fn pulse(&self, session: &xr::Session<xr::Vulkan>, hand: usize, pulse: Pulse) -> Result<()> {
        let nanos = (pulse.seconds * 1e9) as i64;
        let vibration = xr::HapticVibration::new()
            // XR_MIN_HAPTIC_DURATION: the runtime's shortest.
            .duration(xr::Duration::from_nanos(if nanos > 0 { nanos } else { -1 }))
            .frequency(pulse.frequency)
            .amplitude(pulse.amplitude.clamp(0.0, 1.0));
        Ok(self.haptic.apply_feedback(session, self.hands[hand], &vibration)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A press shorter than the hold opens the menu when it ends; a longer one calibrates once, at the hold, and
    /// its release does nothing.
    #[test]
    fn the_shared_button_tells_a_press_from_a_hold() {
        let ms = 1_000_000;
        let mut h = Hold::default();
        assert_eq!(h.update(false, 0), (false, false));
        assert_eq!(h.update(true, 10 * ms), (false, false));
        assert_eq!(h.update(true, 900 * ms), (false, false));
        assert_eq!(h.update(false, 950 * ms), (true, false));
        assert_eq!(h.update(true, 2000 * ms), (false, false));
        assert_eq!(h.update(true, 2999 * ms), (false, false));
        assert_eq!(h.update(true, 3000 * ms), (false, true));
        assert_eq!(h.update(true, 4000 * ms), (false, false));
        assert_eq!(h.update(false, 4100 * ms), (false, false));
        assert_eq!(h.update(true, 5000 * ms), (false, false));
        assert_eq!(h.update(false, 5100 * ms), (true, false));
    }

    /// A click that begins in the pad's upper part talks until it ends, wherever the thumb slides; one that begins
    /// elsewhere is one press of the use button and never talks.
    #[test]
    fn the_shared_trackpad_talks_above_and_uses_below() {
        let mut p = Pad::default();
        assert_eq!(p.update(false, 0.9), (false, false));
        assert_eq!(p.update(true, 0.8), (true, false));
        assert_eq!(p.update(true, -0.5), (true, false));
        assert_eq!(p.update(false, -0.5), (false, false));
        assert_eq!(p.update(true, 0.0), (false, true));
        assert_eq!(p.update(true, 0.9), (false, false));
        assert_eq!(p.update(false, 0.9), (false, false));
        assert_eq!(p.update(true, 0.9), (true, false));
    }

    /// Every controller can talk, no button has two jobs, and the buttons a Quest keeps for the system are left alone
    /// (ADR 0143).
    #[test]
    fn every_profile_talks_on_a_button_of_its_own() {
        for p in PROFILES {
            assert!(p.pad.is_some() || p.talk.iter().any(Option::is_some), "{}", p.path);
            let mut buttons = vec![(0, p.calibrate)];
            buttons.extend(p.menu);
            buttons.extend([p.jump, p.interact, p.pad].into_iter().flatten().map(|b| (1, b)));
            for hands in [p.click, p.talk] {
                buttons.extend((0..).zip(hands).filter_map(|(h, b)| Some((h, b?))));
            }
            if p.path.contains("touch") {
                assert!(
                    buttons
                        .iter()
                        .all(|(_, b)| !matches!(*b, "menu/click" | "system/click"))
                );
            }
            let n = buttons.len();
            buttons.sort_unstable();
            buttons.dedup();
            assert_eq!(buttons.len(), n, "{}: {buttons:?}", p.path);
        }
    }
}
