//! Instances: opening and closing them, the links that invite to them, what it takes to join one (ADR 0204), and what their owners do
//! with those in them (ADR 0226).

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use civbb_protocol::{AccountId, InstanceId, Token, hex};
use serde::de::value::Error as NoKind;
use serde::de::{Error as _, IntoDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;

use crate::{Account, Error, Hub, address, few, is_code, plain, read, refused};

/// Bytes of a node's certificate at most.
const CERTIFICATE: usize = 16 << 10;
/// Ids that [`Hub::names`] takes at most.
pub const NAMES: usize = 100;

/// Who may join an instance, besides its owner and who came by a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Everybody with an account at the hub.
    Public,
    /// The owner's friends and theirs.
    FriendsPlus,
    /// The owner's friends.
    FriendsOnly,
    /// Nobody.
    InviteOnly,
}

/// What the account may do in an instance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Everything: it opened it.
    Owner,
    /// [`Hub::lock`], [`Hub::kick`], [`Hub::ban`], [`Hub::unban`], [`Hub::banned`] and [`Hub::moderators`] as in an own instance, and get in
    /// while it is locked. Against the owner or another moderator it is refused as `protected`.
    Moderator,
    /// Join it, or what a newer hub calls by a name that this library doesn't know.
    #[default]
    Visitor,
}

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
    /// Who else may join; `None` if a newer hub has a kind that this library doesn't know.
    #[serde(rename = "type", deserialize_with = "kind")]
    pub kind: Option<Kind>,
    /// Whether only its owner and moderators get in now.
    pub locked: bool,
    /// What the account may do there: which buttons to show. The hub checks each call all the same.
    #[serde(default, deserialize_with = "role")]
    pub role: Role,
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

fn kind<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Kind>, D::Error> {
    let name = String::deserialize(from)?;
    let known: Result<Kind, NoKind> = Kind::deserialize(name.into_deserializer());
    Ok(known.ok())
}

fn role<'de, D: Deserializer<'de>>(from: D) -> Result<Role, D::Error> {
    let name = String::deserialize(from)?;
    let known: Result<Role, NoKind> = Role::deserialize(name.into_deserializer());
    Ok(known.unwrap_or_default())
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

/// The path of `who` in the bans of an instance.
fn ban(id: InstanceId, who: AccountId) -> String {
    format!("{}/bans/{}", path(id), hex::encode(&who.0))
}

/// The path of `who` among those muted in an instance.
fn mute(id: InstanceId, who: AccountId) -> String {
    format!("{}/mutes/{}", path(id), hex::encode(&who.0))
}

/// The path of `who` among the moderators of an instance.
fn moderator(id: InstanceId, who: AccountId) -> String {
    format!("{}/moderators/{}", path(id), hex::encode(&who.0))
}

impl Link {
    /// The hub it is of, as [`Hub::new`] takes it: only an account there can use it.
    pub fn hub(&self) -> &str {
        &self.hub
    }

    fn new(hub: &str, code: &str) -> Option<Link> {
        is_code(code).then(|| Link {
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
    /// The instances that the account may join: first those it opened, then those it is a guest of, those of friends, and the others.
    pub fn instances(&self) -> Result<Vec<Instance>, Error> {
        #[derive(Deserialize)]
        struct Instances {
            instances: Vec<Instance>,
        }
        let all: Instances = self.signed_in(|token| read(self.ask("GET", "/v1/instances", token)?))?;
        few(all.instances)
    }

    /// Opens an instance for `kind`, which it stays. After [`Error::Unreachable`] there may be one all the same: look at [`Hub::instances`] before trying again.
    pub fn open_instance(&self, kind: Kind) -> Result<Instance, Error> {
        let new = json!({ "type": kind });
        self.signed_in(|token| read(self.post("/v1/instances", Some(&new), token)?))
    }

    /// Locks the instance `id`, so that only its owner and moderators get in, or unlocks it; for those. Who is inside stays.
    pub fn lock(&self, id: InstanceId, locked: bool) -> Result<Instance, Error> {
        let change = json!({ "locked": locked });
        self.signed_in(|token| read(self.send_json("PATCH", &path(id), &change, token)?))
    }

    /// Has `who` leave the instance `id` and stay out for five minutes, or until [`Hub::unban`]; for its owner and moderators.
    pub fn kick(&self, id: InstanceId, who: AccountId) -> Result<(), Error> {
        let path = format!("{}/players/{}", path(id), hex::encode(&who.0));
        self.signed_in(|token| self.ask("DELETE", &path, token).map(|_| ()))
    }

    /// Has `who` leave the instance `id` and stay out until [`Hub::unban`]; for its owner and moderators.
    pub fn ban(&self, id: InstanceId, who: AccountId) -> Result<(), Error> {
        self.signed_in(|token| self.ask("PUT", &ban(id, who), token).map(|_| ()))
    }

    /// Lets `who` back into the instance `id` after a ban or a kick; for its owner and moderators.
    pub fn unban(&self, id: InstanceId, who: AccountId) -> Result<(), Error> {
        self.signed_in(|token| self.ask("DELETE", &ban(id, who), token).map(|_| ()))
    }

    /// Who is banned from the instance `id`, by name, without those who are only kicked; for its owner and moderators.
    pub fn banned(&self, id: InstanceId) -> Result<Vec<Account>, Error> {
        #[derive(Deserialize)]
        struct Bans {
            accounts: Vec<Account>,
        }
        let path = format!("{}/bans", path(id));
        let all: Bans = self.signed_in(|token| read(self.ask("GET", &path, token)?))?;
        few(all.accounts)
    }

    /// Has nobody hear `who` in the instance `id`, there or later, until [`Hub::unmute`]; for its owner and moderators. The node drops the
    /// voice, and `who` is told.
    pub fn mute(&self, id: InstanceId, who: AccountId) -> Result<(), Error> {
        self.signed_in(|token| self.ask("PUT", &mute(id, who), token).map(|_| ()))
    }

    /// Ends a mute, whoever made it.
    pub fn unmute(&self, id: InstanceId, who: AccountId) -> Result<(), Error> {
        self.signed_in(|token| self.ask("DELETE", &mute(id, who), token).map(|_| ()))
    }

    /// Who is muted in the instance `id`, by name, inside or not.
    pub fn muted(&self, id: InstanceId) -> Result<Vec<Account>, Error> {
        #[derive(Deserialize)]
        struct Mutes {
            accounts: Vec<Account>,
        }
        let path = format!("{}/mutes", path(id));
        let all: Mutes = self.signed_in(|token| read(self.ask("GET", &path, token)?))?;
        few(all.accounts)
    }

    /// Who is in the instance `id`, by name, for its owner and moderators, also those whom a block keeps apart from them. Only roughly:
    /// somebody on it may have left a moment ago or not arrived.
    pub fn inside(&self, id: InstanceId) -> Result<Vec<Account>, Error> {
        #[derive(Deserialize)]
        struct Players {
            accounts: Vec<Account>,
        }
        let path = format!("{}/players", path(id));
        let all: Players = self.signed_in(|token| read(self.ask("GET", &path, token)?))?;
        few(all.accounts)
    }

    /// The accounts among `who`, at most [`NAMES`] ids (the hub refuses more), for players met in the instance `id`. Ids of no account
    /// are left out; no order.
    pub fn names(&self, id: InstanceId, who: &[AccountId]) -> Result<Vec<Account>, Error> {
        #[derive(Deserialize)]
        struct Names {
            accounts: Vec<Account>,
        }
        let path = format!("{}/names", path(id));
        let ids: Vec<_> = who.iter().map(|who| hex::encode(&who.0)).collect();
        let ask = json!({ "accounts": ids });
        let all: Names = self.signed_in(|token| read(self.post(&path, Some(&ask), token)?))?;
        let mut all = few(all.accounts)?;
        all.retain(|account| who.contains(&account.id));
        Ok(all)
    }

    /// Who moderates the instance `id`, by name.
    pub fn moderators(&self, id: InstanceId) -> Result<Vec<Account>, Error> {
        #[derive(Deserialize)]
        struct Moderators {
            accounts: Vec<Account>,
        }
        let path = format!("{}/moderators", path(id));
        let all: Moderators = self.signed_in(|token| read(self.ask("GET", &path, token)?))?;
        few(all.accounts)
    }

    /// Makes `who`, a friend, a moderator of the account's own instance `id`, who may join it whatever its kind; ends a ban. Ends with the
    /// friendship, a ban, or [`Hub::remove_moderator`]. `not_found` for everybody who is no friend.
    pub fn name_moderator(&self, id: InstanceId, who: AccountId) -> Result<(), Error> {
        self.signed_in(|token| self.ask("PUT", &moderator(id, who), token).map(|_| ()))
    }

    /// `who` moderates the account's own instance `id` no more, but stays inside.
    pub fn remove_moderator(&self, id: InstanceId, who: AccountId) -> Result<(), Error> {
        self.signed_in(|token| self.ask("DELETE", &moderator(id, who), token).map(|_| ()))
    }

    /// Makes the account a guest of the instance `id` no more: that is gone from its list, unless its kind lets it in anyway. Who is
    /// inside leaves by leaving the node; the hub has no part in that.
    pub fn leave(&self, id: InstanceId) -> Result<(), Error> {
        let path = format!("/v1/guests/{}", hex::encode(&id.0.to_be_bytes()));
        self.signed_in(|token| self.ask("DELETE", &path, token).map(|_| ()))
    }

    /// Closes the account's own instance `id` for everybody in it.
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
