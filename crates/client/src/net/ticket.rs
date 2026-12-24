//! What a hub answers to who may join an instance (ADR 0204): the node's address and certificate, and a token.

use std::net::ToSocketAddrs;
use std::path::Path;

use civbb_protocol::{Token, hex};
use serde::Deserialize;

use super::link::{Connect, Place};

/// The fields of the hub's answer that joining takes (`Ticket` in `crates/hub/openapi.json`).
#[derive(Deserialize)]
struct Ticket {
    token: String,
    address: String,
    certificate: String,
}

/// Where to connect with the hub's answer `json`. Looks the node's name up, which can block.
pub fn parse(json: &str) -> Result<Connect, String> {
    let ticket: Ticket = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let token = hex::array(&ticket.token).ok_or("the token is none")?;
    let certificate = hex::decode(&ticket.certificate).ok_or("the certificate is not hex")?;
    let found = (ticket.address.to_socket_addrs()).map_err(|e| format!("{:?}: {e}", ticket.address))?;
    // IPv4 first: a node listens on 0.0.0.0 by default.
    let addr = found
        .min_by_key(|a| a.is_ipv6())
        .ok_or("the node's name has no address")?;
    Ok(Connect {
        addr,
        certificate,
        place: Place::Token(Token(token)),
    })
}

/// [`parse`] of the file `path`.
pub fn read(path: &Path) -> Result<Connect, String> {
    let json = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&json).map_err(|e| format!("{}: {e}", path.display()))
}
