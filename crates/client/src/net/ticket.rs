//! What a hub gives to who may join an instance (ADR 0204): the node's address and certificate, and a token.

use std::net::ToSocketAddrs;
use std::path::Path;
use std::sync::Arc;

use civbb_hub_client::{Error, Hub, Ticket};
use civbb_protocol::InstanceId;

use super::link::{Connect, Denied, Place, Renew};

/// Where to connect with `ticket`. Looks the node's name up, which can block.
pub fn connect(ticket: Ticket) -> Result<Connect, String> {
    let found = (ticket.address.to_socket_addrs()).map_err(|e| format!("{:?}: {e}", ticket.address))?;
    // IPv4 first: a node listens on 0.0.0.0 by default.
    let addr = found
        .min_by_key(|a| a.is_ipv6())
        .ok_or("the node's name has no address")?;
    Ok(Connect {
        addr,
        certificate: ticket.certificate,
        place: Place::Token(ticket.token),
    })
}

/// Why the hub gives no ticket, for the player.
pub fn words(e: &Error) -> String {
    match e.is("not_found") {
        true => "the instance is closed, or not open to you any more".into(),
        false => e.to_string(),
    }
}

/// [`connect`] with a new ticket for `instance` from `hub`, each time it is called.
pub fn renewal(hub: Arc<Hub>, instance: InstanceId) -> Renew {
    Arc::new(move || {
        let ticket = hub.ticket(instance).map_err(|e| Denied {
            why: words(&e),
            passes: e.again().is_some(),
        })?;
        connect(ticket).map_err(|why| Denied { why, passes: true })
    })
}

/// [`connect`] with the hub's answer `json` (`Ticket` in `crates/hub/openapi.json`).
pub fn parse(json: &str) -> Result<Connect, String> {
    connect(serde_json::from_str(json).map_err(|e| e.to_string())?)
}

/// [`parse`] of the file `path`.
pub fn read(path: &Path) -> Result<Connect, String> {
    let json = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&json).map_err(|e| format!("{}: {e}", path.display()))
}
