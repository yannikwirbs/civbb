//! Join tokens (ADR 0204): what a hub signs so that a node lets one account into one instance once, checked by the node alone.

use std::fmt;
use std::time::Duration;

use ed25519_dalek::{Signature, Signer};
pub use ed25519_dalek::{SigningKey, VerifyingKey};

use crate::message::InstanceId;
use crate::wire::{Error, Reader, put_u64};

/// How long a token lasts at most: enough to connect, no more.
pub const LIFE: Duration = Duration::from_secs(60);
/// What the signature covers before the claims, so that it means nothing else the hub's key may sign.
const PURPOSE: &[u8] = b"civbb join token v1\n";
/// Bytes of the claims.
const CLAIMS: usize = 32 + 8 + 8 + 16 + 16 + 8;

/// An account at the hub, the same in every instance and session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AccountId(pub [u8; 16]);

/// A node: the BLAKE3 hash of its certificate (DER), which is also how clients know that they speak with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub [u8; 32]);

impl NodeId {
    /// The id of the node with this certificate.
    pub fn of(certificate: &[u8]) -> NodeId {
        NodeId(*blake3::hash(certificate).as_bytes())
    }
}

/// What a token says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Claims {
    /// The node it is for.
    pub node: NodeId,
    /// The start of the node it is for: a random number the node takes each time. It remembers used tokens only until it stops.
    pub run: u64,
    /// The instance it opens.
    pub instance: InstanceId,
    /// Who comes in with it.
    pub account: AccountId,
    /// Random: tells it from every other token, so that it counts once.
    pub id: [u8; 16],
    /// Until when it counts, on the node's own clock: microseconds since it started. At most [`LIFE`] ahead.
    pub expires: u64,
}

impl Claims {
    /// The token that says so, signed by the hub.
    pub fn sign(&self, hub: &SigningKey) -> Token {
        let mut bytes = Vec::with_capacity(Token::LEN);
        bytes.extend_from_slice(&self.node.0);
        put_u64(&mut bytes, self.run);
        put_u64(&mut bytes, self.instance.0);
        bytes.extend_from_slice(&self.account.0);
        bytes.extend_from_slice(&self.id);
        put_u64(&mut bytes, self.expires);
        let signature = hub.sign(&[PURPOSE, &bytes].concat());
        bytes.extend_from_slice(&signature.to_bytes());
        let mut token = [0; Token::LEN];
        token.copy_from_slice(&bytes);
        Token(token)
    }

    fn read(r: &mut Reader<'_>) -> Result<Claims, Error> {
        Ok(Claims {
            node: NodeId(r.array("token node")?),
            run: r.u64("token run")?,
            instance: InstanceId(r.u64("token instance")?),
            account: AccountId(r.array("token account")?),
            id: r.array("token id")?,
            expires: r.u64("token expiry")?,
        })
    }
}

/// A token as it travels: claims and signature, which only [`Token::verify`] opens.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Token(pub [u8; Token::LEN]);

impl Token {
    /// Bytes of a token.
    pub const LEN: usize = CLAIMS + Signature::BYTE_SIZE;

    /// The instance it says it is for, unchecked: for whoever got it from the hub itself.
    pub fn instance(&self) -> InstanceId {
        const AT: usize = 32 + 8;
        let mut bytes = [0; 8];
        bytes.copy_from_slice(&self.0[AT..AT + 8]);
        InstanceId(u64::from_le_bytes(bytes))
    }

    /// What it says, if `hub` signed it. Strict: signatures and keys that fit several messages are refused.
    pub fn verify(&self, hub: &VerifyingKey) -> Option<Claims> {
        let (claims, signature) = self.0.split_at(CLAIMS);
        let signature = Signature::from_slice(signature).ok()?;
        hub.verify_strict(&[PURPOSE, claims].concat(), &signature).ok()?;
        Claims::read(&mut Reader::new(claims)).ok()
    }
}

/// Without the bytes: whoever has them can use it.
impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_hubs_unaltered_token_opens() {
        let hub = SigningKey::from_bytes(&[7; 32]);
        let claims = Claims {
            node: NodeId::of(b"certificate"),
            run: 1,
            instance: InstanceId(2),
            account: AccountId([3; 16]),
            id: [4; 16],
            expires: 5,
        };
        let token = claims.sign(&hub);
        assert_eq!(token.verify(&hub.verifying_key()), Some(claims));
        assert_eq!(token.instance(), claims.instance);
        assert_eq!(
            token.verify(&SigningKey::from_bytes(&[8; 32]).verifying_key()),
            None,
            "another hub's"
        );
        for bit in 0..Token::LEN * 8 {
            let mut altered = token;
            altered.0[bit / 8] ^= 1 << (bit % 8);
            assert_eq!(altered.verify(&hub.verifying_key()), None, "bit {bit}");
        }
        // The same bytes signed for another purpose.
        let mut other = token;
        let signature = hub.sign(&[b"something else v1\n", &token.0[..CLAIMS]].concat());
        other.0[CLAIMS..].copy_from_slice(&signature.to_bytes());
        assert_eq!(other.verify(&hub.verifying_key()), None);
        assert!(!format!("{token:?}").contains('3'));
    }
}
