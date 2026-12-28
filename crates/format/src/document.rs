//! The document root: parts shared by every kind of content, and the role saying which kind it is (ADR 0085).

use serde::{Deserialize, Serialize};

use crate::animator::{Animator, Clip};
use crate::audio::Audio;
use crate::avatar::Avatar;
use crate::constraint::Constraint;
use crate::dynamics::{Contacts, Dynamics};
use crate::hierarchy::Hierarchy;
use crate::item::Item;
use crate::material::{Material, Texture};
use crate::mesh::Mesh;
use crate::package::ContentKind;
use crate::state::StateTable;
use crate::world::World;

/// A complete document. Cross references are indices into the vectors here; `validate` checks them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    /// Display name.
    pub name: String,
    /// All transform nodes.
    pub hierarchy: Hierarchy,
    /// Meshes.
    pub meshes: Vec<Mesh>,
    /// Materials referenced by submeshes.
    pub materials: Vec<Material>,
    /// Textures referenced by materials; pixels live in blobs.
    pub textures: Vec<Texture>,
    /// Shared state: animator parameters, menu and network values (ADR 0088).
    pub state: StateTable,
    /// Animator controller; `None` plays the rest pose.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animator: Option<Animator>,
    /// Clips referenced by the animator.
    pub clips: Vec<Clip>,
    /// Bone dynamics.
    pub dynamics: Dynamics,
    /// Contacts.
    pub contacts: Contacts,
    /// Constraints in evaluation order.
    pub constraints: Vec<Constraint>,
    /// Audio sources and their clips; the bytes live in blobs.
    pub audio: Audio,
    /// What the document is.
    pub role: Role,
}

/// The kind of document and the parts only that kind has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[allow(clippy::large_enum_variant)] // One in a document.
pub enum Role {
    /// Worn by a user.
    Avatar(Avatar),
    /// Held by users (ADR 0217).
    Item(Item),
    /// Visited by users: its rules (ADR 0270).
    World(World),
}

impl Default for Role {
    fn default() -> Self {
        Role::Avatar(Avatar::default())
    }
}

impl Document {
    /// The avatar role, if this document is an avatar.
    pub fn avatar(&self) -> Option<&Avatar> {
        match &self.role {
            Role::Avatar(a) => Some(a),
            Role::Item(_) | Role::World(_) => None,
        }
    }

    /// The avatar role, mutably.
    pub fn avatar_mut(&mut self) -> Option<&mut Avatar> {
        match &mut self.role {
            Role::Avatar(a) => Some(a),
            Role::Item(_) | Role::World(_) => None,
        }
    }

    /// The item role, if this document is an item.
    pub fn item(&self) -> Option<&Item> {
        match &self.role {
            Role::Item(i) => Some(i),
            Role::Avatar(_) | Role::World(_) => None,
        }
    }

    /// The world role, if this document is a world.
    pub fn world(&self) -> Option<&World> {
        match &self.role {
            Role::World(w) => Some(w),
            Role::Avatar(_) | Role::Item(_) => None,
        }
    }

    /// The package content kind of this document's role.
    pub fn kind(&self) -> ContentKind {
        match self.role {
            Role::Avatar(_) => ContentKind::Avatar,
            Role::Item(_) => ContentKind::Item,
            Role::World(_) => ContentKind::World,
        }
    }
}
