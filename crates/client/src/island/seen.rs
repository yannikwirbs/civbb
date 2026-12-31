//! What a scenario's log reads of an island and nothing else needs (ADR 0312).

use civbb_anim::{controller::Instance, eyes};

use super::Island;

impl Island {
    /// The running automatic eyes, unless the avatar has none, its animator took them over or it shows its user's.
    pub fn eyes(&self) -> Option<&eyes::State> {
        self.free_eyes().map(|_| &self.eyes)
    }

    /// Whether the avatar has eyes that could move by themselves.
    pub fn has_eyes(&self) -> bool {
        self.model.eyes.is_some()
    }

    /// The running animator; `None` for an avatar without a controller.
    pub fn animator(&self) -> Option<&Instance> {
        self.animator.as_ref()
    }
}
