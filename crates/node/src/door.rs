//! Who comes in on a node of a hub (ADR 0204): checks each join token alone, without asking the hub, and takes it once.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use civbb_protocol::token::{LIFE, VerifyingKey};
use civbb_protocol::{AccountId, InstanceId, NodeId, Token};

use crate::Clock;

/// The door of a node that lets in only who has a token of its hub.
pub struct Door {
    /// The key the hub signs with.
    pub hub: VerifyingKey,
    /// The node, which tokens name.
    pub node: NodeId,
    /// This start of the node, which tokens name too: the used ones are remembered only until the node stops.
    pub run: u64,
    /// The clock that says when tokens expire.
    pub clock: Clock,
    /// The ids of used tokens, until they expire.
    used: Mutex<HashMap<[u8; 16], u64>>,
}

impl Door {
    /// The door of the node with this certificate, for one run of it.
    pub fn new(hub: VerifyingKey, certificate: &[u8], clock: Clock) -> Result<Door, getrandom::Error> {
        Ok(Door {
            hub,
            node: NodeId::of(certificate),
            run: getrandom::u64()?,
            clock,
            used: Mutex::default(),
        })
    }

    /// Whom a token lets in and where, if it counts here and now; from now on it is used, whatever becomes of the join.
    pub fn admit(&self, token: &Token) -> Option<(InstanceId, AccountId)> {
        let claims = token.verify(&self.hub)?;
        let now = self.clock.now();
        let left = claims.expires.checked_sub(now)?;
        if (claims.node, claims.run) != (self.node, self.run) || left == 0 || u128::from(left) > LIFE.as_micros() {
            return None;
        }
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        used.retain(|_, expires| *expires > now);
        (used.insert(claims.id, claims.expires).is_none()).then_some((claims.instance, claims.account))
    }
}
