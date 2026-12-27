//! The view effects that are on for who sees through this client (ADR 0253), as the extract step takes them.

use bevy_ecs::prelude::Resource;
use civbb_render::Look;

/// What is done to the view of the scene, under the UI. Without it, or with a default one, nothing.
#[derive(Resource, Clone, Copy, Default)]
pub struct Effects(pub Look);
