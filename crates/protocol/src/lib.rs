//! Network messages between clients and nodes (design doc §12, ADR 0137): bounded canonical encoding, framing, versions.
//!
//! Every decoder here reads untrusted bytes: it returns an [`Error`], never panics, and never allocates more than
//! the bound of the field it reads. The wire format is specified in `docs/spec/protocol.md`.

pub mod frame;
pub mod grab;
pub mod hex;
pub mod message;
pub mod pose;
pub mod script;
pub mod seat;
pub mod thing;
pub mod token;
pub mod wire;

pub use message::{
    AvatarId, ClientControl, ClientDatagram, InstanceId, Message, PlayerId, Refusal, ServerControl, ServerDatagram,
};
pub use seat::{Identity, SeatKey};
pub use token::{AccountId, NodeId, Token};
pub use wire::Error;

/// The QUIC ALPN of the protocol; the version is negotiated in the hello, not here.
pub const ALPN: &[u8] = b"civbb";
/// The protocol version this build speaks. It rises with every change of the wire (ADR 0181): `tests/golden.rs` fails
/// until it does.
pub const VERSION: u16 = 11;
/// The oldest version a node of this build accepts. The codec reads only the newest one, so nobody else can take part; the
/// previous one follows when there are releases to bridge (design doc §19, ADR 0181).
pub const OLDEST: u16 = VERSION;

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
