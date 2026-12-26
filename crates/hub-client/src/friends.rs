//! Accounts and who is friends with whom (ADR 0201).

use civbb_protocol::{AccountId, hex};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::json;

use crate::{Error, Hub, few, read};

/// An account, as others see it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Account {
    /// Its id, by which nodes announce it too: the identity of a player on a node of a hub (ADR 0213).
    #[serde(deserialize_with = "account_id")]
    pub id: AccountId,
    /// 3 to 20 ASCII letters, digits and underscores.
    #[serde(deserialize_with = "name")]
    pub name: String,
}

/// How a friendship stands, seen from this account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Both agreed.
    Friends,
    /// This account asked and waits.
    Asked,
    /// The other one asked and waits for this one.
    Asking,
}

/// Somebody this account is friends with, or may become.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Friend {
    /// Who.
    pub account: Account,
    /// How it stands.
    pub state: State,
}

fn account_id<'de, D: Deserializer<'de>>(from: D) -> Result<AccountId, D::Error> {
    let id = hex::array(&String::deserialize(from)?).map(AccountId);
    id.ok_or_else(|| D::Error::custom("the id of an account is none"))
}

/// As the hub lets in no other, a name can neither look like another one nor turn the text around it.
fn name<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    let name = String::deserialize(from)?;
    let good = (3..=20).contains(&name.len()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    match good {
        true => Ok(name),
        false => Err(D::Error::custom("the name of an account is none")),
    }
}

fn path(id: AccountId) -> String {
    format!("/v1/friends/{}", hex::encode(&id.0))
}

impl Hub {
    /// Makes an account called `name` for this device, whose key has none yet, with an `invite` code, which that uses up. After
    /// [`Error::Unreachable`] it may exist all the same: [`Hub::account`] tells.
    pub fn register(&self, name: &str, invite: &str) -> Result<Account, Error> {
        let mut new = self.proof("civbb-hub new account v1", &[name, invite])?;
        (new["name"], new["invite"]) = (name.into(), invite.into());
        read(self.post("/v1/accounts", Some(&new), "")?)
    }

    /// The account of this device. Refused as `unknown_device` if it has none, or none any more.
    pub fn account(&self) -> Result<Account, Error> {
        self.signed_in(|token| read(self.ask("GET", "/v1/account", token)?))
    }

    /// Friends and open questions, by name.
    pub fn friends(&self) -> Result<Vec<Friend>, Error> {
        #[derive(Deserialize)]
        struct Friends {
            friends: Vec<Friend>,
        }
        let all: Friends = self.signed_in(|token| read(self.ask("GET", "/v1/friends", token)?))?;
        few(all.friends)
    }

    /// Asks the account called `name` to be friends. If it has asked this one, they are at once.
    pub fn ask_friend(&self, name: &str) -> Result<Friend, Error> {
        let name = json!({ "name": name });
        self.signed_in(|token| read(self.post("/v1/friends", Some(&name), token)?))
    }

    /// Accepts what the account `id` asked.
    pub fn accept_friend(&self, id: AccountId) -> Result<Friend, Error> {
        self.signed_in(|token| read(self.ask("PUT", &path(id), token)?))
    }

    /// Ends the friendship with the account `id`, refuses what it asked, or takes the own question back.
    pub fn remove_friend(&self, id: AccountId) -> Result<(), Error> {
        self.signed_in(|token| self.ask("DELETE", &path(id), token).map(|_| ()))
    }
}
