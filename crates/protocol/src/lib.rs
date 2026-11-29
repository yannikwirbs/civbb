//! Network messages between clients and nodes (design doc §12, ADR 0137): bounded canonical encoding, framing, versions.
//!
//! Every decoder here reads untrusted bytes: it returns an [`Error`], never panics, and never allocates more than
//! the bound of the field it reads. The wire format is specified in `docs/spec/protocol.md`.

pub mod frame;
pub mod message;
pub mod pose;
pub mod wire;

pub use message::{
    AvatarId, ClientControl, ClientDatagram, InstanceId, Message, PlayerId, Refusal, ServerControl, ServerDatagram,
};
pub use wire::Error;

/// The QUIC ALPN of the protocol; the version is negotiated in the hello, not here.
pub const ALPN: &[u8] = b"civbb";
/// The protocol version this build speaks.
pub const VERSION: u16 = 1;
/// The oldest version a node of this build accepts: the previous one once there is one (design doc §19).
pub const OLDEST: u16 = 1;

/// The version a node speaks with a client that says hello with `client`, or the refusal to send it.
pub fn negotiate(client: u16) -> Result<u16, Refusal> {
    if (OLDEST..=VERSION).contains(&client) {
        Ok(client)
    } else {
        Err(Refusal::Version {
            oldest: OLDEST,
            newest: VERSION,
        })
    }
}
