//! Instances: opening and closing them, the links that invite to them, and what it takes to join one (ADR 0204).

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use civbb_protocol::{InstanceId, Token, hex};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::json;

use crate::{Account, Error, Hub, address, few, plain, read, refused};

/// Bytes of a node's certificate at most.
const CERTIFICATE: usize = 16 << 10;

/// An instance that the account may join.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Instance {
    /// Its id.
    #[serde(deserialize_with = "instance_id")]
    pub id: InstanceId,
    /// Who opened it, and alone can close it and invite to it.
    pub owner: Account,
    /// What the hub calls the node it is on.
    #[serde(deserialize_with = "line")]
    pub node: String,
}

/// What people pass on to invite to an instance: `https://hub.example.org/join#ABCD-EFGH-JKMN-PQRS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    hub: String,
    code: String,
}

/// All it takes to join an instance once, within [`civbb_protocol::token::LIFE`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Ticket {
    /// What the node lets the account in for.
    #[serde(deserialize_with = "token")]
    pub token: Token,
    /// Host and UDP port of the node.
    #[serde(deserialize_with = "node_address")]
    pub address: String,
    /// The node's certificate (DER): trust no other.
    #[serde(deserialize_with = "certificate")]
    pub certificate: Vec<u8>,
}

/// The id of an instance is its number in hex.
fn instance_id<'de, D: Deserializer<'de>>(from: D) -> Result<InstanceId, D::Error> {
    let id = hex::array(&String::deserialize(from)?).map(|id| InstanceId(u64::from_be_bytes(id)));
    id.ok_or_else(|| D::Error::custom("the id of an instance is none"))
}

fn line<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    Ok(plain(&String::deserialize(from)?))
}

fn token<'de, D: Deserializer<'de>>(from: D) -> Result<Token, D::Error> {
    let token = hex::array(&String::deserialize(from)?).map(Token);
    token.ok_or_else(|| D::Error::custom("the token is none"))
}

fn node_address<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    let address = String::deserialize(from)?;
    let good = address.rsplit_once(':').is_some_and(|(host, port)| {
        (1..=255).contains(&host.len())
            && (host.bytes()).all(|c| c.is_ascii_alphanumeric() || b".-_:[]".contains(&c))
            && port.parse::<u16>().is_ok_and(|port| port != 0)
    });
    match good {
        true => Ok(address),
        false => Err(D::Error::custom("the address of the node is none")),
    }
}

fn certificate<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
    let certificate = hex::decode(&String::deserialize(from)?).filter(|c| c.len() <= CERTIFICATE);
    certificate.ok_or_else(|| D::Error::custom("the certificate of the node is none"))
}

fn path(id: InstanceId) -> String {
    format!("/v1/instances/{}", hex::encode(&id.0.to_be_bytes()))
}

impl Link {
    /// The hub it is of, as [`Hub::new`] takes it: only an account there can use it.
    pub fn hub(&self) -> &str {
        &self.hub
    }

    fn new(hub: &str, code: &str) -> Option<Link> {
        let good = (1..=64).contains(&code.len()) && code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
        good.then(|| Link {
            hub: hub.into(),
            code: code.into(),
        })
    }
}

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/join#{}", self.hub, self.code)
    }
}

impl FromStr for Link {
    type Err = String;

    fn from_str(text: &str) -> Result<Link, String> {
        let parts = text.trim().split_once('#');
        let parts = parts.and_then(|(page, code)| Some((page.strip_suffix("/join")?, code)));
        let wrong = "not an invite link, as in https://hub.example.org/join#ABCD-EFGH-JKMN-PQRS";
        let (hub, code) = parts.ok_or(wrong)?;
        Link::new(&address(hub)?.0, code).ok_or_else(|| wrong.into())
    }
}

impl Hub {
    /// The instances that the account may join, oldest first: those it opened, and those it came to by a link.
    pub fn instances(&self) -> Result<Vec<Instance>, Error> {
        #[derive(Deserialize)]
        struct Instances {
            instances: Vec<Instance>,
        }
        let all: Instances = self.signed_in(|token| read(self.ask("GET", "/v1/instances", token)?))?;
        few(all.instances)
    }

    /// Opens an instance. After [`Error::Unreachable`] there may be one all the same: look at [`Hub::instances`] before trying again.
    pub fn open_instance(&self) -> Result<Instance, Error> {
        self.signed_in(|token| read(self.post("/v1/instances", Some(&json!({})), token)?))
    }

    /// Closes the account's own instance `id` for everybody in it. A guest leaves by leaving the node; the hub has no part in that.
    pub fn close_instance(&self, id: InstanceId) -> Result<(), Error> {
        self.signed_in(|token| self.ask("DELETE", &path(id), token).map(|_| ()))
    }

    /// A new link to the account's own instance `id` that lets in `uses` accounts, 1 to 100, for `life`, at most 7 days.
    pub fn link(&self, id: InstanceId, uses: u32, life: Duration) -> Result<Link, Error> {
        #[derive(Deserialize)]
        struct New {
            code: String,
        }
        let path = format!("{}/links", path(id));
        let new = json!({ "uses": uses, "expires_in": life.as_secs() });
        let New { code } = self.signed_in(|token| read(self.post(&path, Some(&new), token)?))?;
        Link::new(&self.base, &code).ok_or_else(|| Error::NoHub("the code of its link is none".into()))
    }

    /// Makes the account a guest of the instance that `link` leads to: until that is closed, it may join without the link.
    pub fn enter(&self, link: &Link) -> Result<Instance, Error> {
        // Another hub's code is none of this one's business.
        if link.hub != self.base {
            return Err(refused("link", Some(format!("it is one of {}", link.hub))));
        }
        let code = json!({ "code": link.code });
        self.signed_in(|token| read(self.post("/v1/guests", Some(&code), token)?))
    }

    /// What it takes to join the instance `id` now. It counts once: every further join, after a lost connection too, takes a new one.
    pub fn ticket(&self, id: InstanceId) -> Result<Ticket, Error> {
        let path = format!("{}/tokens", path(id));
        let ticket: Ticket = self.signed_in(|token| read(self.post(&path, None, token)?))?;
        match ticket.token.instance() == id {
            true => Ok(ticket),
            false => Err(Error::NoHub("its token is for another instance".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_read_as_it_was_shown() {
        for (text, hub) in [
            ("https://hub.example.org/join#ABCD-EFGH", "https://hub.example.org"),
            (
                " https://Hub.Example.org:443/join#ABCD-EFGH\r\n",
                "https://hub.example.org",
            ),
            ("http://127.0.0.1:7780/join#ABCD-EFGH", "http://127.0.0.1:7780"),
        ] {
            let link: Link = text.parse().unwrap();
            assert_eq!((link.hub(), link.code.as_str()), (hub, "ABCD-EFGH"), "{text}");
            assert_eq!(link.to_string().parse(), Ok(link));
        }
        for (text, why) in [
            ("", "not an invite link"),
            ("ABCD-EFGH", "not an invite link"),
            ("https://hub.example.org#ABCD", "not an invite link"),
            ("https://hub.example.org/join", "not an invite link"),
            ("https://hub.example.org/join#", "not an invite link"),
            ("https://hub.example.org/join#AB CD", "not an invite link"),
            ("https://hub.example.org/join#AB\u{202e}", "not an invite link"),
            ("https://hub.example.org/join?a#ABCD", "not an invite link"),
            ("http://hub.example.org/join#ABCD", "use https"),
            ("https://you@hub.example.org/join#ABCD", "only the address"),
        ] {
            let error = text.parse::<Link>().unwrap_err();
            assert!(error.contains(why), "{text}: {error}");
        }
    }
}
