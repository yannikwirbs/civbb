//! What the keyboard, the mouse and the window's focus and size do in the viewer, from the window or from a driven run.

use winit::dpi::PhysicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

use super::{Drag, Viewer};
use crate::controls::{self as scripted, Controls};
use crate::keys::Keys;
use crate::menu::ExpressionMenu;
use crate::mirror::Mirror;
use crate::player::{Input, Player, RESIZE, View};
use crate::{safety, toys};

/// Radians the player turns per raw mouse count.
const LOOK_PER_COUNT: f32 = 0.0025;

/// One thing a keyboard, a mouse or the window did. winit's key events can't be made outside winit (ADR 0312).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Happened {
    /// A physical key went down (`true`) or up; repeats are not told.
    Key(KeyCode, bool),
    /// A mouse button went down (`true`) or up.
    Button(MouseButton, bool),
    /// Where the cursor is in the window, in pixels.
    Cursor([f64; 2]),
    /// Notches turned away from the player.
    Wheel(f32),
    /// Raw mouse counts, right and down.
    Motion([f64; 2]),
    /// The window got (`true`) or lost the focus.
    Focused(bool),
    /// The window has this size, in pixels; none while it is minimised.
    Resized([u32; 2]),
}

impl Happened {
    /// What `event` tells of, if anything here.
    pub fn of(event: &WindowEvent) -> Option<Self> {
        Some(match *event {
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state,
                        repeat: false,
                        ..
                    },
                ..
            } => Self::Key(code, state == ElementState::Pressed),
            WindowEvent::MouseInput { state, button, .. } => Self::Button(button, state == ElementState::Pressed),
            WindowEvent::CursorMoved { position, .. } => Self::Cursor([position.x, position.y]),
            WindowEvent::MouseWheel { delta, .. } => Self::Wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / 50.0,
            }),
            WindowEvent::Focused(focused) => Self::Focused(focused),
            WindowEvent::Resized(size) => Self::Resized(size.into()),
            _ => return None,
        })
    }
}

impl Viewer {
    /// Does what `happened` asks for.
    pub(crate) fn happens(&mut self, happened: Happened) {
        self.note(&happened);
        self.runtime.world.resource_mut::<Controls>().window(&happened);
        if let Some(mut keys) = self.runtime.world.get_resource_mut::<Keys>() {
            keys.window(&happened);
        }
        match happened {
            Happened::Button(MouseButton::Left, pressed) => {
                let mut menu = self.runtime.world.resource_mut::<ExpressionMenu>();
                if menu.radial.is_open() {
                    // Both may come in one frame.
                    menu.pointer.press |= pressed;
                    menu.pointer.release |= !pressed;
                    self.dragging = None;
                } else if self.runtime.world.resource::<Player>().view == View::Orbit {
                    self.dragging = pressed.then_some(Drag::Turn);
                } else if pressed {
                    self.capture(true);
                }
            }
            Happened::Button(MouseButton::Right, pressed) => {
                let orbit = self.runtime.world.resource::<Player>().view == View::Orbit;
                let mut menu = self.runtime.world.resource_mut::<ExpressionMenu>();
                menu.pointer.back |= pressed;
                let lift = pressed && orbit && !menu.radial.is_open();
                self.dragging = lift.then_some(Drag::Lift);
            }
            Happened::Button(..) => {}
            Happened::Key(code, pressed) => self.key(code, pressed),
            Happened::Focused(focused) => {
                self.runtime.world.resource_mut::<Input>().afk = !focused;
                if !focused {
                    self.held.clear();
                    self.pad.reset();
                    self.runtime.world.resource_mut::<Controls>().let_go(..);
                    self.capture(false);
                }
            }
            Happened::Cursor([to_x, to_y]) => {
                if let (Some(drag), Some((x, y))) = (self.dragging, self.cursor) {
                    self.camera.drag(drag, (to_x - x) as f32, (to_y - y) as f32);
                }
                self.cursor = Some((to_x, to_y));
                let mut menu = self.runtime.world.resource_mut::<ExpressionMenu>();
                menu.pointer.pos = [to_x as f32, to_y as f32];
                menu.stick = None;
            }
            Happened::Wheel(notches) => self.camera.zoom(notches),
            Happened::Resized(size) => self.resized(size),
            Happened::Motion([dx, dy]) => {
                if self.captured {
                    let look = &mut self.runtime.world.resource_mut::<Input>().look;
                    look[0] -= dx as f32 * LOOK_PER_COUNT;
                    look[1] -= dy as f32 * LOOK_PER_COUNT;
                    let mut controls = self.runtime.world.resource_mut::<scripted::Controls>();
                    controls.moved(dx as f32, -dy as f32);
                }
            }
        }
    }

    fn resized(&mut self, [width, height]: [u32; 2]) {
        if let Some(size) = &mut self.size {
            // A driven run draws every frame.
            if width == 0 || height == 0 {
                return;
            }
            *size = [width, height];
            if let Some(window) = &self.window {
                // Its answer resizes what is drawn.
                _ = window.request_inner_size(PhysicalSize::new(width, height));
                return;
            }
        }
        if let Some(render) = &mut self.render {
            render.resize(width, height);
        }
    }

    fn key(&mut self, code: KeyCode, pressed: bool) {
        if !pressed {
            self.held.remove(&code);
            return;
        }
        self.held.insert(code);
        match code {
            KeyCode::Space => self.runtime.world.resource_mut::<Input>().jump = true,
            KeyCode::KeyV => self.cycle_view(),
            KeyCode::Escape => {
                self.runtime.world.resource_mut::<ExpressionMenu>().pointer.back = true;
                self.capture(false);
            }
            KeyCode::Tab => self.runtime.world.resource_mut::<ExpressionMenu>().toggle = true,
            KeyCode::ArrowLeft => self.runtime.world.resource_mut::<ExpressionMenu>().shift(-1),
            KeyCode::ArrowRight => self.runtime.world.resource_mut::<ExpressionMenu>().shift(1),
            KeyCode::KeyM => {
                if let Some(mut mirror) = self.runtime.world.get_resource_mut::<Mirror>() {
                    mirror.toggle();
                }
            }
            KeyCode::KeyP => safety::panic_button(&mut self.runtime.world),
            KeyCode::KeyO => toys::effects::stop_effects(&mut self.runtime.world),
            KeyCode::KeyC => self.runtime.world.resource_mut::<Input>().crouch = true,
            KeyCode::KeyZ => self.runtime.world.resource_mut::<Input>().prone = true,
            KeyCode::KeyE => self.runtime.world.resource_mut::<Input>().interact = true,
            KeyCode::KeyQ => self.runtime.world.resource_mut::<Input>().take[0] = true,
            KeyCode::KeyR => self.runtime.world.resource_mut::<Input>().take[1] = true,
            KeyCode::KeyX => self.runtime.world.resource_mut::<Input>().pose = true,
            KeyCode::KeyF => self.runtime.world.resource_mut::<Input>().fly = true,
            KeyCode::Equal => self.runtime.world.resource_mut::<Input>().resize = Some(RESIZE),
            KeyCode::Minus => self.runtime.world.resource_mut::<Input>().resize = Some(1.0 / RESIZE),
            _ => {
                // Left or right Shift with F1 to F8: that hand's gesture 0 to 7.
                let f = [
                    KeyCode::F1,
                    KeyCode::F2,
                    KeyCode::F3,
                    KeyCode::F4,
                    KeyCode::F5,
                    KeyCode::F6,
                    KeyCode::F7,
                    KeyCode::F8,
                ];
                let hands = [KeyCode::ShiftLeft, KeyCode::ShiftRight].map(|k| self.held.contains(&k));
                if let Some(g) = f.iter().position(|&k| k == code) {
                    let gestures = &mut self.runtime.world.resource_mut::<Input>().gestures;
                    for (hand, _) in hands.iter().enumerate().filter(|(_, held)| **held) {
                        gestures[hand] = g as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use winit::dpi::PhysicalPosition;
    use winit::event::{DeviceId, TouchPhase};

    use super::*;

    #[test]
    fn the_window_tells_what_happened() {
        let device_id = DeviceId::dummy();
        let button = |state, button| WindowEvent::MouseInput {
            device_id,
            state,
            button,
        };
        let wheel = |delta| WindowEvent::MouseWheel {
            device_id,
            delta,
            phase: TouchPhase::Moved,
        };
        let cursor = WindowEvent::CursorMoved {
            device_id,
            position: PhysicalPosition::new(3.0, 4.5),
        };
        for (event, told) in [
            (
                button(ElementState::Pressed, MouseButton::Left),
                Some(Happened::Button(MouseButton::Left, true)),
            ),
            (
                button(ElementState::Released, MouseButton::Right),
                Some(Happened::Button(MouseButton::Right, false)),
            ),
            (cursor, Some(Happened::Cursor([3.0, 4.5]))),
            (wheel(MouseScrollDelta::LineDelta(0.0, 2.0)), Some(Happened::Wheel(2.0))),
            (
                wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 100.0))),
                Some(Happened::Wheel(2.0)),
            ),
            (WindowEvent::Focused(false), Some(Happened::Focused(false))),
            (
                WindowEvent::Resized(PhysicalSize::new(3, 4)),
                Some(Happened::Resized([3, 4])),
            ),
            (WindowEvent::CloseRequested, None),
        ] {
            assert_eq!(Happened::of(&event), told, "{event:?}");
        }
    }
}
