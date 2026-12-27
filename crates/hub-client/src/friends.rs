//! Accounts, who is friends with whom (ADR 0201), and which friends are online and where (ADR 0228).

use civbb_protocol::{AccountId, hex};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::json;

use crate::{Error, Hub, Instance, few, read};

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

/// Whether a friend is online, as the hub knew it a minute or two ago.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Presence {
    /// In an instance: this one, or one that this account may not join. If it is locked, only its owner and moderators get in now.
    Online(Option<Instance>),
    /// In none, or hiding.
    Offline,
    /// The hub does not say: the server where the friend may be does not answer it.
    Unknown,
}

/// Somebody this account is friends with, or may become.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "Entry")]
pub struct Friend {
    /// Who.
    pub account: Account,
    /// How it stands.
    pub state: State,
    /// Whether they are online: known only of friends, and only in the list ([`Hub::friends`]).
    pub presence: Presence,
}

/// A [`Friend`] as the hub writes it.
#[derive(Deserialize)]
struct Entry {
    account: Account,
    state: State,
    #[serde(default)]
    presence: Word,
    instance: Option<Instance>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Word {
    Online,
    Offline,
    /// Or not said, or a word from a newer hub.
    #[default]
    #[serde(other)]
    Unknown,
}

impl From<Entry> for Friend {
    fn from(from: Entry) -> Friend {
        Friend {
            account: from.account,
            state: from.state,
            presence: match from.presence {
                Word::Online => Presence::Online(from.instance),
                Word::Offline => Presence::Offline,
                Word::Unknown => Presence::Unknown,
            },
        }
    }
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

/// What [`Account`] leaves out, as others don't see it.
#[derive(Deserialize)]
struct Own {
    hidden: bool,
}

/// What [`Hub::register`] takes, for somebody else.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct InviteCode {
    /// As `ABCD-EFGH-JKMN-PQRS`.
    #[serde(deserialize_with = "code")]
    pub code: String,
    /// Seconds in which it counts.
    pub expires_in: u64,
}

fn code<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    let code = String::deserialize(from)?;
    match crate::is_code(&code) {
        true => Ok(code),
        false => Err(D::Error::custom("the invite code is none")),
    }
}

fn block_path(id: AccountId) -> String {
    format!("/v1/blocks/{}", hex::encode(&id.0))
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

    /// Whether the account hides from its friends: they see it as offline, wherever it is.
    pub fn hidden(&self) -> Result<bool, Error> {
        let own: Own = self.signed_in(|token| read(self.ask("GET", "/v1/account", token)?))?;
        Ok(own.hidden)
    }

    /// Hides the account from its friends, or shows it again. Instances that it opened to them or to everybody are still listed with its
    /// name, and who is in the same instance sees it there.
    pub fn hide(&self, hidden: bool) -> Result<(), Error> {
        let change = json!({ "hidden": hidden });
        self.signed_in(|token| self.send_json("PATCH", "/v1/account", &change, token).map(|_| ()))
    }

    /// A code with which somebody else can make an account. The hub gives an account a few in 30 days.
    pub fn invite(&self) -> Result<InviteCode, Error> {
        self.signed_in(|token| read(self.post("/v1/invite-codes", None, token)?))
    }

    /// Friends, whether they are online and where, and open questions, by name. Cheap for the hub, but it learns nothing new more often
    /// than once a minute, except of friends who just got a ticket.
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

    /// Blocks the account `id` (ADR 0245): nothing is between the two any more, neither sees nor hears the other, and neither joins an
    /// instance of the other. It is not told.
    pub fn block(&self, id: AccountId) -> Result<(), Error> {
        self.signed_in(|token| self.ask("PUT", &block_path(id), token).map(|_| ()))
    }

    /// Lifts the block of the account `id`. What it ended does not come back.
    pub fn unblock(&self, id: AccountId) -> Result<(), Error> {
        self.signed_in(|token| self.ask("DELETE", &block_path(id), token).map(|_| ()))
    }

    /// Whom this account has blocked, by name.
    pub fn blocked(&self) -> Result<Vec<Account>, Error> {
        #[derive(Deserialize)]
        struct Blocked {
            accounts: Vec<Account>,
        }
        let all: Blocked = self.signed_in(|token| read(self.ask("GET", "/v1/blocks", token)?))?;
        few(all.accounts)
    }
}
