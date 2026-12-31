//! A world's scripts on the wire (ADR 0298): who owns an object, what a script keeps in step and what it calls.

use crate::message::PlayerId;
use crate::thing::{read_list, write_list};
use crate::wire::{Error, Reader, put_blob, put_u16, put_varint};

/// Longest state of one script.
pub const MAX_STATE: usize = 8192;
/// Longest name of a call, in bytes.
pub const MAX_NAME: usize = 256;
/// Most owners in one message, which then fits a frame whatever the objects' numbers.
pub const MAX_OWNERS: usize = 2048;
/// Most states in one message, whose bytes together are at most [`MAX_STATES_BYTES`].
pub const MAX_STATES: usize = 256;
/// Most bytes of one message's states, each counted as [`State::cost`].
pub const MAX_STATES_BYTES: usize = 16_000;
/// In place of a player whom the receiver isn't told of (ADR 0245).
pub const SOMEBODY: PlayerId = PlayerId(u16::MAX);
/// What a client names instead of its module's hash when its scripts share nothing: it runs scripts, and takes no part
/// in which module the instance shares (ADR 0313).
pub const UNSHARED_MODULE: [u8; 32] = [0; 32];

/// A script in the world: numbers of the script module that all who share the world have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Script {
    /// The object it is on, by its index in the world's document.
    pub object: u32,
    /// Its number in the module (ADR 0297).
    pub script: u32,
}

impl Script {
    pub(crate) fn write(self, out: &mut Vec<u8>) {
        put_varint(out, self.object);
        put_varint(out, self.script);
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(Script {
            object: r.varint("object")?,
            script: r.varint("script")?,
        })
    }
}

/// What a script keeps in step: bytes that only its module understands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// Whose.
    pub of: Script,
    /// At most [`MAX_STATE`].
    pub bytes: Vec<u8>,
}

impl State {
    /// What it takes of a message and of a client's budget, at most: its bytes and three varints.
    pub fn cost(&self) -> usize {
        self.bytes.len() + 12
    }

    fn write(&self, out: &mut Vec<u8>) {
        self.of.write(out);
        put_blob(out, &self.bytes, MAX_STATE, "state");
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(State {
            of: Script::read(r)?,
            bytes: r.blob(MAX_STATE, "state")?.to_vec(),
        })
    }
}

/// Whose an object is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    /// The object, by its index in the world's document.
    pub object: u32,
    /// The player, or [`SOMEBODY`].
    pub player: PlayerId,
}

impl Owner {
    fn write(self, out: &mut Vec<u8>) {
        put_varint(out, self.object);
        put_u16(out, self.player.0);
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(Owner {
            object: r.varint("object")?,
            player: PlayerId(r.u16("player")?),
        })
    }
}

/// Whom a call is for. A client runs its own calls itself where they are for it too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum To {
    /// Everybody else who shares the world.
    Others,
    /// Whoever owns the script's object by the node's table, the caller too.
    Owner,
}

/// What a client asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The newest state of a script on an object that the client owns.
    State(State),
    /// An object is that player's from now on.
    Own(Owner),
    /// Call a script's method in others' worlds.
    Call {
        /// Whose.
        of: Script,
        /// Where.
        to: To,
        /// The method, at most [`MAX_NAME`] bytes.
        name: String,
    },
}

impl Request {
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        match self {
            Request::State(state) => {
                out.push(1);
                state.write(out);
            }
            Request::Own(owner) => {
                out.push(2);
                owner.write(out);
            }
            Request::Call { of, to, name } => {
                out.push(3);
                of.write(out);
                out.push(match to {
                    To::Others => 1,
                    To::Owner => 2,
                });
                put_blob(out, name.as_bytes(), MAX_NAME, "call");
            }
        }
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(match r.u8("script request")? {
            1 => Request::State(State::read(r)?),
            2 => Request::Own(Owner::read(r)?),
            3 => Request::Call {
                of: Script::read(r)?,
                to: match r.u8("call target")? {
                    1 => To::Others,
                    2 => To::Owner,
                    tag => {
                        return Err(Error::UnknownTag {
                            what: "call target",
                            tag,
                        });
                    }
                },
                name: r.str(MAX_NAME, "call")?.to_owned(),
            },
            tag => {
                return Err(Error::UnknownTag {
                    what: "script request",
                    tag,
                });
            }
        })
    }
}

/// Appends the owners.
pub(crate) fn write_owners(out: &mut Vec<u8>, owners: &[Owner]) {
    write_list(out, owners, MAX_OWNERS, "owners", |o, out| o.write(out));
}

/// Reads what [`write_owners`] wrote.
pub(crate) fn read_owners(r: &mut Reader<'_>) -> Result<Vec<Owner>, Error> {
    read_list(r, MAX_OWNERS, "owners", Owner::read)
}

/// Appends the states.
pub(crate) fn write_states(out: &mut Vec<u8>, states: &[State]) {
    let bytes: usize = states.iter().map(State::cost).sum();
    assert!(bytes <= MAX_STATES_BYTES, "states: {bytes} bytes over the limit");
    write_list(out, states, MAX_STATES, "states", State::write);
}

/// Reads what [`write_states`] wrote.
pub(crate) fn read_states(r: &mut Reader<'_>) -> Result<Vec<State>, Error> {
    let states = read_list(r, MAX_STATES, "states", State::read)?;
    let len = states.iter().map(State::cost).sum::<usize>();
    if len > MAX_STATES_BYTES {
        return Err(Error::TooLong {
            what: "states",
            len: len as u64,
            max: MAX_STATES_BYTES,
        });
    }
    Ok(states)
}
