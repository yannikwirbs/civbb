//! What was pressed and when, over the picture and in the log (`view --show-keys`): for videos of tests by hand.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use bevy_ecs::prelude::*;
use civbb_ui::draw::Texture;
use gilrs::EventType;
use winit::event::{ElementState, KeyEvent, MouseScrollDelta, WindowEvent};
use winit::keyboard::PhysicalKey;

use crate::menu::{ExpressionMenu, Overlay};

/// Presses shown at once.
const SHOWN: usize = 10;
/// Turns of the wheel at most this many seconds apart are one press.
const WHEEL: f32 = 0.3;
/// Text height in pixels.
const SIZE: f32 = 18.0;

/// A key, mouse button, turn of the wheel or pad button, in seconds of the clock that is shown.
#[derive(Clone, Debug, PartialEq)]
struct Press {
    name: String,
    down: f32,
    /// `None` while it is held.
    up: Option<f32>,
}

/// The last presses, the newest first.
#[derive(Resource, Debug)]
pub struct Keys {
    start: Instant,
    presses: VecDeque<Press>,
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            presses: VecDeque::new(),
        }
    }
}

impl Keys {
    fn now(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }

    /// Keys, mouse buttons and the wheel; a window that loses the focus lets go of everything.
    pub fn window(&mut self, event: &WindowEvent) {
        let now = self.now();
        match event {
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
                let name = format!("{key:?}");
                let short = name.strip_prefix("Key").or(name.strip_prefix("Digit"));
                self.set(short.unwrap_or(&name), *state == ElementState::Pressed, now);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.set(&format!("Mouse {button:?}"), *state == ElementState::Pressed, now);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y > 0.0,
                    MouseScrollDelta::PixelDelta(p) => p.y > 0.0,
                };
                self.wheel(if up { "Wheel up" } else { "Wheel down" }, now);
            }
            WindowEvent::Focused(false) => self.let_go(now),
            _ => {}
        }
    }

    /// A gamepad's buttons.
    pub fn pad(&mut self, event: &EventType) {
        let now = self.now();
        match event {
            EventType::ButtonPressed(button, _) => self.set(&format!("Pad {button:?}"), true, now),
            EventType::ButtonReleased(button, _) => self.set(&format!("Pad {button:?}"), false, now),
            EventType::Disconnected => self.let_go(now),
            _ => {}
        }
    }

    fn set(&mut self, name: &str, pressed: bool, now: f32) {
        let held = self.presses.iter_mut().find(|p| p.up.is_none() && p.name == name);
        match (held, pressed) {
            (None, true) => {
                eprintln!("civbb-client: keys: {now:.2} s {name} down");
                self.push(name, now, None);
            }
            (Some(p), false) => {
                eprintln!("civbb-client: keys: {now:.2} s {name} up");
                p.up = Some(now);
            }
            _ => {}
        }
    }

    fn wheel(&mut self, name: &str, now: f32) {
        match self.presses.front_mut() {
            Some(Press {
                name: n, up: Some(up), ..
            }) if n == name && now - *up < WHEEL => *up = now,
            _ => {
                eprintln!("civbb-client: keys: {now:.2} s {name}");
                self.push(name, now, Some(now));
            }
        }
    }

    fn push(&mut self, name: &str, down: f32, up: Option<f32>) {
        self.presses.push_front(Press {
            name: name.to_owned(),
            down,
            up,
        });
        // What is held stays, however much is pressed meanwhile.
        if self.presses.len() > SHOWN
            && let Some(oldest) = self.presses.iter().rposition(|p| p.up.is_some())
        {
            self.presses.remove(oldest);
        }
    }

    fn let_go(&mut self, now: f32) {
        for p in self.presses.iter_mut().filter(|p| p.up.is_none()) {
            p.up = Some(now);
        }
    }
}

/// The system of `Extract` that draws the clock and the presses into the window's top left corner: name, when, for how long.
pub(crate) fn keys_system(keys: Res<Keys>, mut menu: ResMut<ExpressionMenu>, mut overlay: ResMut<Overlay>) {
    let Some(text) = menu.glyphs() else {
        return;
    };
    let now = keys.now();
    let line = SIZE * 1.4;
    let height = line * (keys.presses.len() + 1) as f32 + SIZE;
    let list = &mut overlay.list;
    let back = [0.0, 0.0, 0.0, 0.9];
    list.rect(
        [8.0, 8.0],
        [308.0, 8.0 + height],
        [0.0; 2],
        [0.0; 2],
        back,
        Texture::None,
    );
    let mut row = |i: usize, cells: [&str; 3], color: [f32; 4]| {
        let y = 8.0 + SIZE / 2.0 + line * (i as f32 + 0.5);
        for (cell, (x, width)) in cells.into_iter().zip([(18.0, 130.0), (150.0, 70.0), (225.0, 80.0)]) {
            text.line(list, cell, 0, [x, y], width, SIZE, color);
        }
    };
    row(0, ["Clock", &format!("{now:.2}"), ""], [1.0; 4]);
    for (i, p) in keys.presses.iter().enumerate() {
        let (long, color) = match p.up {
            Some(up) => (format!("{:.2} s", up - p.down), [0.8, 0.8, 0.8, 1.0]),
            None => ("held".to_owned(), [1.0, 0.7, 0.1, 1.0]),
        };
        row(i + 1, [&p.name, &format!("{:.2}", p.down), &long], color);
    }
    overlay.atlas = Some(Arc::clone(text.atlas()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(k: &Keys) -> Vec<(&str, f32, Option<f32>)> {
        (k.presses.iter()).map(|p| (p.name.as_str(), p.down, p.up)).collect()
    }

    #[test]
    fn a_press_is_held_until_it_is_let_go() {
        let mut k = Keys::default();
        k.set("W", true, 1.0);
        k.set("E", true, 2.0);
        k.set("E", false, 2.5);
        k.set("X", false, 2.6);
        assert_eq!(shown(&k), [("E", 2.0, Some(2.5)), ("W", 1.0, None)]);
        k.let_go(3.0);
        assert_eq!(shown(&k)[1], ("W", 1.0, Some(3.0)));
        k.set("W", true, 4.0);
        assert_eq!(shown(&k)[0], ("W", 4.0, None), "another press of its own");
    }

    #[test]
    fn the_newest_are_shown_and_what_is_held() {
        let mut k = Keys::default();
        k.set("W", true, 0.0);
        for i in 0..20 {
            k.set("E", true, i as f32);
            k.set("E", false, i as f32 + 0.1);
        }
        assert_eq!(k.presses.len(), SHOWN);
        assert_eq!(shown(&k)[0], ("E", 19.0, Some(19.1)));
        assert_eq!(shown(&k)[SHOWN - 1], ("W", 0.0, None));
    }

    #[test]
    fn one_turn_of_the_wheel_is_one_press() {
        let mut k = Keys::default();
        for (name, at) in [
            ("Wheel up", 1.0),
            ("Wheel up", 1.2),
            ("Wheel down", 1.3),
            ("Wheel down", 2.0),
        ] {
            k.wheel(name, at);
        }
        let expected = [
            ("Wheel down", 2.0, Some(2.0)),
            ("Wheel down", 1.3, Some(1.3)),
            ("Wheel up", 1.0, Some(1.2)),
        ];
        assert_eq!(shown(&k), expected);
    }
}
