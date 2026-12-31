//! Says on the screen that a moment was marked while a desk session is recorded (ADR 0322).

use std::sync::Arc;

use bevy_ecs::prelude::*;
use civbb_core::schedule::Dt;
use civbb_ui::draw::Texture;

use super::desk::mark;
use crate::menu::{ExpressionMenu, Overlay};

/// For how many seconds.
const SHOWN: f32 = 2.0;
/// Text height in pixels.
const SIZE: f32 = 18.0;

/// The marks set so far.
#[derive(Resource, Debug, Default)]
pub struct Marks {
    set: usize,
    /// Seconds the last one is still shown.
    left: f32,
}

impl Marks {
    /// One more.
    pub fn add(&mut self) {
        self.set += 1;
        self.left = SHOWN;
    }
}

/// The system of `Extract` that draws the last mark's name at the top, right of what `--show-keys` draws.
pub(crate) fn label_system(
    mut marks: ResMut<Marks>,
    dt: Res<Dt>,
    mut menu: ResMut<ExpressionMenu>,
    mut overlay: ResMut<Overlay>,
) {
    if marks.left <= 0.0 {
        return;
    }
    marks.left -= dt.0;
    let Some(text) = menu.glyphs() else {
        return;
    };
    let list = &mut overlay.list;
    let back = [0.7, 0.1, 0.1, 0.9];
    list.rect([330.0, 8.0], [450.0, 44.0], [0.0; 2], [0.0; 2], back, Texture::None);
    text.line(list, &mark(marks.set), 0, [345.0, 26.0], 100.0, SIZE, [1.0; 4]);
    overlay.atlas = Some(Arc::clone(text.atlas()));
}
