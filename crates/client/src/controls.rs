//! What the player presses, as a world's scripts ask for it: Unity's key numbers, button and axis names (ADR 0283).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeBounds;

use bevy_ecs::prelude::*;
use civbb_script_host::Input;
use gilrs::{Button, EventType};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

use crate::gamepad::DEAD_ZONE;

/// The bits of a key's or button's state as the scripts read them.
const HELD: u8 = 1;
const DOWN: u8 = 2;
const UP: u8 = 4;
/// Not the scripts': the last frame sent told them the key is held.
const SEEN: u8 = 8;

/// Unity's `JoystickButton0`: the codes from here on are pads' and controllers'.
pub const PAD: i32 = 330;
const LEFT_BUMPER: i32 = PAD + 4;
const LEFT_STICK: i32 = PAD + 8;
const LEFT_TRIGGER: i32 = PAD + 14;

/// The buttons by name, each with the key codes that are it.
const BUTTONS: [(&str, &[i32]); 6] = [
    ("Fire1", &[306, 323, LEFT_TRIGGER + 1]),
    ("Fire2", &[308, 324, LEFT_TRIGGER]),
    ("Fire3", &[304, 325]),
    ("Jump", &[32, PAD]),
    ("Submit", &[13, 32, PAD]),
    ("Cancel", &[27, PAD + 1]),
];

/// The axes of each VR controller (left, right): stick x and y, trigger, grip.
const HANDS: [[&str; 4]; 2] = [
    [
        "Oculus_CrossPlatform_PrimaryThumbstickHorizontal",
        "Oculus_CrossPlatform_PrimaryThumbstickVertical",
        "Oculus_CrossPlatform_PrimaryIndexTrigger",
        "Oculus_CrossPlatform_PrimaryHandTrigger",
    ],
    [
        "Oculus_CrossPlatform_SecondaryThumbstickHorizontal",
        "Oculus_CrossPlatform_SecondaryThumbstickVertical",
        "Oculus_CrossPlatform_SecondaryIndexTrigger",
        "Oculus_CrossPlatform_SecondaryHandTrigger",
    ],
];

/// What `Mouse X` and `Mouse Y` are per raw count, and `Mouse ScrollWheel` per notch.
const PER_COUNT: f32 = 0.05;
const PER_NOTCH: f32 = 0.1;

/// What the player presses and moves, gathered between the frames the scripts get.
#[derive(Resource, Default)]
pub struct Controls {
    /// What is physically pressed.
    down: BTreeSet<i32>,
    /// What the scripts get: [`HELD`], [`DOWN`], [`UP`]; edges gather until a frame is sent.
    keys: BTreeMap<i32, u8>,
    /// What the VR controllers pressed at the last look, so they only tell of changes.
    vr: BTreeSet<i32>,
    /// Mouse counts right and up and wheel notches since the last frame sent.
    mouse: [f32; 3],
    /// The last values, by name.
    axes: BTreeMap<&'static str, f32>,
}

impl Controls {
    /// The key or button `code` is pressed or not; only a change does anything.
    pub fn set(&mut self, code: i32, pressed: bool) {
        if pressed {
            if self.down.insert(code) {
                *self.keys.entry(code).or_default() |= HELD | DOWN;
            }
        } else if self.down.remove(&code)
            && let Some(state) = self.keys.get_mut(&code)
            && *state & HELD != 0
        {
            *state = (*state & !HELD) | UP;
        }
    }

    /// Whether the key or button `code` is pressed now.
    pub fn pressed(&self, code: i32) -> bool {
        self.down.contains(&code)
    }

    /// The mouse moved by raw counts, `y` upwards.
    pub fn moved(&mut self, x: f32, y: f32) {
        self.mouse[0] += x;
        self.mouse[1] += y;
    }

    /// The wheel turned by `notches`.
    pub fn wheel(&mut self, notches: f32) {
        self.mouse[2] += notches;
    }

    /// The `Horizontal` and `Vertical` axes.
    pub fn walk(&mut self, right: f32, forward: f32) {
        self.axes.insert("Horizontal", right.clamp(-1.0, 1.0));
        self.axes.insert("Vertical", forward.clamp(-1.0, 1.0));
    }

    /// The VR controllers at this frame: their buttons and axes, the left stick also as [`Controls::walk`].
    pub fn headset(&mut self, poses: &civbb_xr::Poses) {
        self.level(PAD, poses.jump);
        for hand in 0..2 {
            let [x, y] = poses.sticks[hand];
            let [x, y] = if x.hypot(y) < DEAD_ZONE { [0.0; 2] } else { [x, y] };
            let (trigger, squeeze) = poses.fingers[hand].map_or((0.0, 0.0), |f| (f.trigger, f.squeeze));
            let h = hand as i32;
            self.level(LEFT_STICK + h, poses.clicks[hand]);
            self.level(LEFT_BUMPER + h, squeeze >= 0.5);
            self.level(LEFT_TRIGGER + h, trigger >= 0.5);
            for (name, value) in HANDS[hand].into_iter().zip([x, y, trigger, squeeze]) {
                self.axes.insert(name, value);
            }
            if hand == 0 {
                self.walk(x, y);
            }
        }
    }

    /// A controller's button: unchanged, it leaves a pad's button of the same number alone.
    fn level(&mut self, code: i32, pressed: bool) {
        let changed = if pressed {
            self.vr.insert(code)
        } else {
            self.vr.remove(&code)
        };
        if changed {
            self.set(code, pressed);
        }
    }

    /// The window's keys, mouse buttons and wheel.
    pub fn window(&mut self, event: &WindowEvent) {
        match *event {
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(key),
                        state,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(code) = code(key) {
                    self.set(code, state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let code = match button {
                    MouseButton::Left => 323,
                    MouseButton::Right => 324,
                    MouseButton::Middle => 325,
                    _ => return,
                };
                self.set(code, state == ElementState::Pressed);
            }
            WindowEvent::MouseWheel { delta, .. } => self.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / 50.0,
            }),
            _ => {}
        }
    }

    /// A gamepad's buttons; one that is gone lets them go.
    pub fn pad(&mut self, event: &EventType) {
        let (button, pressed) = match *event {
            EventType::ButtonPressed(button, _) => (button, true),
            EventType::ButtonReleased(button, _) => (button, false),
            EventType::Disconnected => return self.let_go(PAD..),
            _ => return,
        };
        if let Some(code) = pad_code(button) {
            self.set(code, pressed);
        }
    }

    /// Releases what is pressed among `codes`, its release unseen (a lost focus, a gone pad).
    pub fn let_go(&mut self, codes: impl RangeBounds<i32>) {
        let held: Vec<i32> = self.down.range(codes).copied().collect();
        for code in held {
            self.set(code, false);
        }
    }

    /// The input is a menu's: the scripts see no new press, and one release of what they held.
    pub fn withhold(&mut self) {
        self.keys.retain(|_, state| {
            *state = if *state & SEEN != 0 { SEEN | UP } else { 0 };
            *state != 0
        });
        self.mouse = [0.0; 3];
        self.axes.values_mut().for_each(|v| *v = 0.0);
    }

    /// Forgets what gathered while nothing could get it.
    pub fn clear(&mut self) {
        self.keys.clear();
        self.mouse = [0.0; 3];
    }

    /// The input of a frame that is sent: the edges gathered for it are spent.
    pub fn take(&mut self) -> Input {
        let keys = (self.keys.iter())
            .map(|(&code, &state)| (code, state & !SEEN))
            .filter(|&(_, state)| state != 0)
            .collect();
        let mut buttons = BTreeMap::new();
        for (name, codes) in BUTTONS {
            let states = || codes.iter().filter_map(|c| self.keys.get(c)).map(|s| s & !SEEN);
            let held = states().any(|s| s & HELD != 0);
            let down = states().any(|s| s & DOWN != 0) && states().all(|s| s & (HELD | DOWN) != HELD);
            let up = !held && states().any(|s| s & UP != 0);
            let state = (u8::from(held) * HELD) | (u8::from(down) * DOWN) | (u8::from(up) * UP);
            if state != 0 {
                buttons.insert(name.to_owned(), state);
            }
        }
        let [x, y, wheel] = std::mem::take(&mut self.mouse);
        let mouse = [
            ("Mouse X", x * PER_COUNT),
            ("Mouse Y", y * PER_COUNT),
            ("Mouse ScrollWheel", wheel * PER_NOTCH),
        ];
        let axes = (self.axes.iter().map(|(&name, &value)| (name, value)))
            .chain(mouse)
            .map(|(name, value)| (name.to_owned(), value))
            .collect();
        self.keys.retain(|_, state| {
            *state = if *state & HELD != 0 { HELD | SEEN } else { 0 };
            *state != 0
        });
        Input { keys, buttons, axes }
    }
}

/// Unity's `KeyCode` of a key, by where it is on the keyboard.
pub fn code(key: KeyCode) -> Option<i32> {
    use KeyCode as K;
    const LETTERS: [KeyCode; 26] = [
        K::KeyA,
        K::KeyB,
        K::KeyC,
        K::KeyD,
        K::KeyE,
        K::KeyF,
        K::KeyG,
        K::KeyH,
        K::KeyI,
        K::KeyJ,
        K::KeyK,
        K::KeyL,
        K::KeyM,
        K::KeyN,
        K::KeyO,
        K::KeyP,
        K::KeyQ,
        K::KeyR,
        K::KeyS,
        K::KeyT,
        K::KeyU,
        K::KeyV,
        K::KeyW,
        K::KeyX,
        K::KeyY,
        K::KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        K::Digit0,
        K::Digit1,
        K::Digit2,
        K::Digit3,
        K::Digit4,
        K::Digit5,
        K::Digit6,
        K::Digit7,
        K::Digit8,
        K::Digit9,
    ];
    const KEYPAD: [KeyCode; 10] = [
        K::Numpad0,
        K::Numpad1,
        K::Numpad2,
        K::Numpad3,
        K::Numpad4,
        K::Numpad5,
        K::Numpad6,
        K::Numpad7,
        K::Numpad8,
        K::Numpad9,
    ];
    const FUNCTIONS: [KeyCode; 12] = [
        K::F1,
        K::F2,
        K::F3,
        K::F4,
        K::F5,
        K::F6,
        K::F7,
        K::F8,
        K::F9,
        K::F10,
        K::F11,
        K::F12,
    ];
    let rows: [(&[KeyCode], i32); 4] = [(&LETTERS, 97), (&DIGITS, 48), (&KEYPAD, 256), (&FUNCTIONS, 282)];
    for (row, first) in rows {
        if let Some(i) = row.iter().position(|&k| k == key) {
            return Some(first + i as i32);
        }
    }
    Some(match key {
        K::Backspace => 8,
        K::Tab => 9,
        K::Enter => 13,
        K::Escape => 27,
        K::Space => 32,
        K::Quote => 39,
        K::Comma => 44,
        K::Minus => 45,
        K::Period => 46,
        K::Slash => 47,
        K::Semicolon => 59,
        K::Equal => 61,
        K::BracketLeft => 91,
        K::Backslash => 92,
        K::BracketRight => 93,
        K::Backquote => 96,
        K::Delete => 127,
        K::NumpadDecimal => 266,
        K::NumpadDivide => 267,
        K::NumpadMultiply => 268,
        K::NumpadSubtract => 269,
        K::NumpadAdd => 270,
        K::NumpadEnter => 271,
        K::ArrowUp => 273,
        K::ArrowDown => 274,
        K::ArrowRight => 275,
        K::ArrowLeft => 276,
        K::Insert => 277,
        K::Home => 278,
        K::End => 279,
        K::PageUp => 280,
        K::PageDown => 281,
        K::ShiftRight => 303,
        K::ShiftLeft => 304,
        K::ControlRight => 305,
        K::ControlLeft => 306,
        K::AltRight => 307,
        K::AltLeft => 308,
        K::SuperRight => 309,
        K::SuperLeft => 310,
        _ => return None,
    })
}

/// Unity's joystick button number of a gamepad's button.
fn pad_code(button: Button) -> Option<i32> {
    let n = match button {
        Button::South => 0,
        Button::East => 1,
        Button::West => 2,
        Button::North => 3,
        Button::LeftTrigger => 4,
        Button::RightTrigger => 5,
        Button::Select => 6,
        Button::Start => 7,
        Button::LeftThumb => 8,
        Button::RightThumb => 9,
        Button::LeftTrigger2 => 14,
        Button::RightTrigger2 => 15,
        _ => return None,
    };
    Some(PAD + n)
}

#[cfg(test)]
mod tests {
    use civbb_xr::{Fingers, Poses};

    use super::*;

    fn key(input: &Input, code: i32) -> u8 {
        input.keys.get(&code).copied().unwrap_or(0)
    }

    fn button(input: &Input, name: &str) -> u8 {
        input.buttons.get(name).copied().unwrap_or(0)
    }

    #[test]
    fn keys_and_pads_have_unitys_numbers() {
        let keys = [
            (KeyCode::KeyA, 97),
            (KeyCode::KeyZ, 122),
            (KeyCode::Digit9, 57),
            (KeyCode::Numpad0, 256),
            (KeyCode::F12, 293),
            (KeyCode::ArrowLeft, 276),
            (KeyCode::ShiftLeft, 304),
            (KeyCode::NumpadEnter, 271),
        ];
        for (k, n) in keys {
            assert_eq!(code(k), Some(n), "{k:?}");
        }
        assert_eq!(code(KeyCode::CapsLock), None);
        assert_eq!(pad_code(Button::South), Some(330));
        assert_eq!(pad_code(Button::RightThumb), Some(339));
        assert_eq!(pad_code(Button::LeftTrigger2), Some(344));
        assert_eq!(pad_code(Button::RightTrigger2), Some(345));
        assert_eq!(pad_code(Button::DPadUp), None);
    }

    #[test]
    fn each_button_is_its_codes() {
        for (name, codes) in BUTTONS {
            for &code in codes {
                let mut controls = Controls::default();
                controls.set(code, true);
                assert_eq!(button(&controls.take(), name), HELD | DOWN, "{name} by {code}");
            }
        }
        let mut controls = Controls::default();
        controls.set(323, true);
        assert_eq!(button(&controls.take(), "Fire1"), HELD | DOWN);
        // A second code of a held button is no new press, and one of two released no release.
        controls.set(306, true);
        assert_eq!(button(&controls.take(), "Fire1"), HELD);
        controls.set(323, false);
        assert_eq!(button(&controls.take(), "Fire1"), HELD);
        controls.set(306, false);
        assert_eq!(button(&controls.take(), "Fire1"), UP);
        assert_eq!(button(&controls.take(), "Fire1"), 0);
    }

    #[test]
    fn edges_last_until_a_frame_is_sent() {
        let mut controls = Controls::default();
        controls.set(101, true);
        controls.set(101, true);
        controls.set(101, false);
        assert_eq!(key(&controls.take(), 101), DOWN | UP);
        assert_eq!(key(&controls.take(), 101), 0);
        controls.set(101, true);
        assert_eq!(key(&controls.take(), 101), HELD | DOWN);
        assert_eq!(key(&controls.take(), 101), HELD);
        controls.let_go(..PAD);
        assert_eq!(key(&controls.take(), 101), UP);
    }

    #[test]
    fn what_is_withheld_is_no_press() {
        let mut controls = Controls::default();
        controls.set(101, true);
        controls.take();
        controls.set(102, true);
        // A tap the menu took whole: not even its release is the scripts'.
        controls.set(103, true);
        controls.set(103, false);
        controls.moved(3.0, 4.0);
        controls.walk(1.0, 1.0);
        controls.withhold();
        controls.withhold();
        let input = controls.take();
        assert_eq!([101, 102, 103].map(|c| key(&input, c)), [UP, 0, 0]);
        assert!(input.axes.values().all(|&v| v == 0.0), "{:?}", input.axes);
        // Still held: nothing until it is pressed again.
        controls.set(101, true);
        controls.set(102, true);
        assert!(controls.take().keys.is_empty());
        controls.set(102, false);
        assert!(controls.take().keys.is_empty());
        controls.set(102, true);
        assert_eq!(key(&controls.take(), 102), HELD | DOWN);
    }

    #[test]
    fn the_mouse_and_the_controllers_have_axes() {
        let mut controls = Controls::default();
        controls.moved(10.0, 4.0);
        controls.moved(10.0, 0.0);
        controls.wheel(-2.0);
        let axes = controls.take().axes;
        assert_eq!(
            ["Mouse X", "Mouse Y", "Mouse ScrollWheel"].map(|n| axes[n]),
            [1.0, 0.2, -0.2]
        );
        assert_eq!(controls.take().axes["Mouse X"], 0.0);

        let fingers = |trigger, squeeze| {
            Some(Fingers {
                trigger,
                squeeze,
                ..Fingers::default()
            })
        };
        let mut poses = Poses {
            sticks: [[0.5, -0.5], [0.1, 0.0]],
            fingers: [fingers(0.2, 0.7), fingers(0.9, 0.4)],
            clicks: [false, true],
            jump: true,
            ..Poses::default()
        };
        controls.headset(&poses);
        let input = controls.take();
        let codes: Vec<i32> = input.keys.keys().copied().collect();
        assert_eq!(codes, [330, 334, 339, 345]);
        assert_eq!(["Horizontal", "Vertical"].map(|n| input.axes[n]), [0.5, -0.5]);
        assert_eq!(HANDS[0].map(|n| input.axes[n]), [0.5, -0.5, 0.2, 0.7]);
        assert_eq!(HANDS[1].map(|n| input.axes[n]), [0.0, 0.0, 0.9, 0.4]);
        // A pad's button of a number no controller presses stays.
        controls.set(344, true);
        (poses.jump, poses.clicks) = (false, [false; 2]);
        controls.headset(&poses);
        let input = controls.take();
        assert_eq!(
            [330, 339, 344, 345].map(|c| key(&input, c)),
            [UP, UP, HELD | DOWN, HELD]
        );
    }
}
