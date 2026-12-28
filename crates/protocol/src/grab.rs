//! Hands on avatars' bones on the wire (ADR 0266): which bone a hand holds, and what a client asks for.

use crate::message::PlayerId;
use crate::thing::{Hand, flag};
use crate::wire::{Error, Reader, put_u16};

/// The bone that a hand holds: one hand holds one, and a chain is held by one hand. The numbers are the avatar package's; whether it has
/// such a chain is for the clients to know, who have the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hold {
    /// Whose avatar, the holder's own included.
    pub on: PlayerId,
    /// The chain, by its place in the avatar's `dynamics.chains`.
    pub chain: u16,
    /// The bone, by its place among the chain's particles, from its root at 0.
    pub bone: u16,
}

impl Hold {
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        put_u16(out, self.on.0);
        put_u16(out, self.chain);
        put_u16(out, self.bone);
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(Hold {
            on: PlayerId(r.u16("player")?),
            chain: r.u16("chain")?,
            bone: r.u16("bone")?,
        })
    }
}

/// What a client asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Hold a bone, in place of what the hand holds.
    Grab {
        /// The client's hand.
        hand: Hand,
        /// What.
        hold: Hold,
    },
    /// Let go of what the hand holds.
    LetGo {
        /// The client's hand.
        hand: Hand,
        /// Leave the chain in the shape it has.
        pose: bool,
    },
    /// End another's hold on the client's own avatar.
    ShakeOff {
        /// Whose hand.
        by: PlayerId,
        /// Which.
        hand: Hand,
    },
}

impl Request {
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        match self {
            Request::Grab { hand, hold } => {
                out.push(1);
                hand.write(out);
                hold.write(out);
            }
            Request::LetGo { hand, pose } => {
                out.push(2);
                hand.write(out);
                out.push(u8::from(*pose));
            }
            Request::ShakeOff { by, hand } => {
                out.push(3);
                put_u16(out, by.0);
                hand.write(out);
            }
        }
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(match r.u8("grab request")? {
            1 => Request::Grab {
                hand: Hand::read(r)?,
                hold: Hold::read(r)?,
            },
            2 => Request::LetGo {
                hand: Hand::read(r)?,
                pose: flag(r, "pose")?,
            },
            3 => Request::ShakeOff {
                by: PlayerId(r.u16("player")?),
                hand: Hand::read(r)?,
            },
            tag => {
                return Err(Error::UnknownTag {
                    what: "grab request",
                    tag,
                });
            }
        })
    }
}
