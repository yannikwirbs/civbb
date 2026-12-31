//! The viewer's side of recording a desk session (ADR 0322): what it tells the [`Recorder`].

use super::{Happened, Viewer};
use crate::player::Player;
use crate::recording::desk::{MARK, Recorder};
use crate::recording::label::Marks;
use crate::sounds::AvatarSounds;
use crate::start::screen::Screen;

impl Viewer {
    /// Writes all that happens from now on to `recorder`. What it doesn't write must not move the player: no gamepad.
    pub(super) fn record(&mut self, recorder: Recorder) {
        self.pads = None;
        self.runtime.add_marks();
        self.recorder = Some(recorder);
    }

    /// Notes what `happened`, before the viewer does it.
    pub(super) fn note(&mut self, happened: &Happened) {
        let Some(recorder) = &mut self.recorder else {
            return;
        };
        let world = &mut self.runtime.world;
        // Names, links and keys are typed there. It has the keyboard for itself already; nothing may change that unseen.
        if world.get_resource::<Screen>().is_some_and(|s| s.start.shows()) {
            return;
        }
        match happened {
            // It turns nobody.
            Happened::Motion(_) if !self.captured => return,
            Happened::Key(MARK, true) => world.resource_mut::<Marks>().add(),
            _ => {}
        }
        recorder.happened(happened);
    }

    /// Notes that a frame of `dt` seconds is about to be made.
    pub(super) fn note_frame(&mut self, dt: f32) {
        let Some(recorder) = &mut self.recorder else {
            return;
        };
        let window = self.window.as_ref().map(|w| w.inner_size().into());
        let window: [u32; 2] = window.or(self.size).unwrap_or_default();
        let world = &self.runtime.world;
        let sounds = world.get_resource::<AvatarSounds>().map(|s| s.volume);
        if let Err(e) = recorder.frame(dt, world.resource::<Player>(), window.map(|s| s.max(1)), sounds) {
            self.error.get_or_insert(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use winit::event::MouseButton;
    use winit::keyboard::KeyCode;

    use super::*;
    use crate::recording::desk::{Pinned, Start};
    use crate::settings::Turn;
    use crate::view::Config;

    fn place() -> Config {
        Config {
            packages: Vec::new(),
            copies: 1,
            frames: None,
            warmup: 0,
            world: None,
            mirror: None,
            trackers: None,
            walk: None,
            turning: Default::default(),
            steer: Default::default(),
            vignette: 0.0,
            seated: false,
            one_handed: None,
            msaa: 1,
            keys: false,
            connect: None,
            talk: crate::voice::Talk::Off,
            sounds: None,
            find: None,
            people: None,
            items: None,
            kept: None,
        }
    }

    #[test]
    fn what_is_typed_is_not_in_the_file() {
        let dir = std::env::temp_dir().join(format!("civbb-typed-{}", std::process::id()));
        let screen = Screen::new(&dir.join("data"), |_| place()).expect("a start screen");
        let start = Start {
            avatars: vec![Pinned::generated("lean")],
            key: None,
            copies: 1,
            lod: 0,
            world: None,
            mirror: None,
            turning: Turn::Smooth,
            vignette: 0.0,
            settings: None,
        };
        let recorder = Recorder::new(&dir, start).expect("a file");
        let path = recorder.path().to_owned();
        let mut viewer = Viewer::starting(screen);
        viewer.record(recorder);
        let typed = [KeyCode::KeyJ, KeyCode::KeyU, KeyCode::Digit7];
        for code in typed {
            viewer.happens(Happened::Key(code, true));
            viewer.happens(Happened::Key(code, false));
        }
        let screen = &mut viewer.runtime.world.resource_mut::<Screen>().start;
        assert!(screen.shows());
        screen.write("ju7");
        viewer.happens(Happened::Button(MouseButton::Left, true));
        viewer.note_frame(0.01);
        // Without the screen in front they are the player's.
        viewer.runtime.world.remove_resource::<Screen>();
        viewer.happens(Happened::Key(KeyCode::KeyW, true));
        viewer.note_frame(0.01);
        drop(viewer);
        let text = std::fs::read_to_string(path).expect("the recording");
        for secret in ["KeyJ", "KeyU", "Digit7", "ju7", "button"] {
            assert!(!text.contains(secret), "{text}");
        }
        assert!(text.contains("KeyW"), "{text}");
        std::fs::remove_dir_all(dir).expect("removed");
    }
}
