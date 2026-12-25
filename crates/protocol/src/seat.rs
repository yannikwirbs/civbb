//! Seats (ADR 0213): the secret by which a client gets its player back after a lost connection, and who that player is to the
//! others.

use std::fmt;

/// What only a client and its node know: random, the same at every join of one client. Whoever shows it gets the player that
/// joined with it, so the node tells it to nobody.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SeatKey(pub [u8; 16]);

impl SeatKey {
    /// Who its player is on a node that knows no accounts. Nobody finds the key from it.
    pub fn identity(&self) -> Identity {
        let mut half = [0; 16];
        half.copy_from_slice(&blake3::hash(&self.0).as_bytes()[..16]);
        Identity(half)
    }
}

/// Without the bytes: whoever has them can use it.
impl fmt::Debug for SeatKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SeatKey(..)")
    }
}

/// Who a player is to the others, whatever number a node gives it: on a node of a hub its account, else
/// [`SeatKey::identity`], which lasts as long as the client runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Identity(pub [u8; 16]);
