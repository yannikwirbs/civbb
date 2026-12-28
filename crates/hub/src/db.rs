//! The database: its schema and every query. Plain SQL that PostgreSQL would take too (ADR 0151): ids, hashes and keys are
//! hex text, times are seconds since 1970, and each function takes the time, so tests can choose it.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;

use crate::credentials;
use crate::error::Error;

mod bans;
mod blocks;
mod devices;
mod instances;
mod moderators;
mod mutes;
mod packages;
mod presence;

pub use devices::{DEVICE_CODE_LIFE, Device, Removal};
pub use instances::{Instance, Kind, LINK_LIFE, LINK_USES};
pub use mutes::{Listed, Untold};
pub use packages::{Package, Quota};

const DAY: i64 = 24 * 60 * 60;
/// Seconds a session lasts.
pub const SESSION_LIFE: i64 = 60 * 60;
/// Seconds in which an account's code can be used.
pub const INVITE_LIFE: i64 = 14 * DAY;
/// Seconds in which an account may make its few codes.
const INVITE_WINDOW: i64 = 30 * DAY;
/// Friends of one account.
const FRIENDS: usize = 500;
/// Questions of one account that wait for an answer.
const ASKED: usize = 50;
/// Questions that wait for one account's answer.
const ASKING: usize = 200;

/// Step `n` brings a database from version `n` to `n + 1`. Steps that ran anywhere are never edited; new ones follow.
const STEPS: &[&str] = &[
    "
CREATE TABLE accounts (
    id TEXT NOT NULL PRIMARY KEY,
    name TEXT NOT NULL,
    -- The name in lowercase: names that differ only in case are the same.
    name_key TEXT NOT NULL UNIQUE,
    -- D6 (ADR 0001): 'unknown' until there is an age check.
    age_status TEXT NOT NULL DEFAULT 'unknown',
    created BIGINT NOT NULL
);
CREATE TABLE devices (
    id TEXT NOT NULL PRIMARY KEY,
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    -- Ed25519.
    public_key TEXT NOT NULL UNIQUE,
    created BIGINT NOT NULL
);
CREATE INDEX devices_account ON devices (account);
CREATE TABLE sessions (
    token_hash TEXT NOT NULL PRIMARY KEY,
    device TEXT NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    expires BIGINT NOT NULL
);
CREATE INDEX sessions_device ON sessions (device);
CREATE INDEX sessions_expires ON sessions (expires);
CREATE TABLE invite_codes (
    code_hash TEXT NOT NULL PRIMARY KEY,
    -- NULL: the operator.
    made_by TEXT REFERENCES accounts (id) ON DELETE SET NULL,
    created BIGINT NOT NULL,
    expires BIGINT NOT NULL,
    used BIGINT,
    used_by TEXT REFERENCES accounts (id) ON DELETE SET NULL
);
CREATE INDEX invite_codes_made_by ON invite_codes (made_by);
-- One row per pair, so two accounts cannot stand in two relations. Blocks (#204) get a table of their own: they have a
-- direction, and one can exist without the other.
CREATE TABLE friendships (
    low TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    high TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    asked_by TEXT NOT NULL,
    created BIGINT NOT NULL,
    -- NULL: asked, not answered.
    accepted BIGINT,
    PRIMARY KEY (low, high),
    CHECK (low < high),
    CHECK (asked_by = low OR asked_by = high)
);
CREATE INDEX friendships_high ON friendships (high);
",
    "
CREATE TABLE instances (
    -- Its number on the node, as 16 digits of hex.
    id TEXT NOT NULL PRIMARY KEY,
    owner TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    -- The node's name in the hub's settings.
    node TEXT NOT NULL,
    -- NULL: as many as the node takes.
    max_players BIGINT,
    created BIGINT NOT NULL
);
CREATE INDEX instances_owner ON instances (owner);
CREATE TABLE instance_links (
    code_hash TEXT NOT NULL PRIMARY KEY,
    instance TEXT NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    made_by TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created BIGINT NOT NULL,
    expires BIGINT NOT NULL,
    -- How many accounts it still lets in.
    uses BIGINT NOT NULL,
    CHECK (uses >= 0)
);
CREATE INDEX instance_links_instance ON instance_links (instance);
CREATE INDEX instance_links_made_by ON instance_links (made_by);
CREATE INDEX instance_links_expires ON instance_links (expires);
-- Who came by a link and may come back without one.
CREATE TABLE guests (
    instance TEXT NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created BIGINT NOT NULL,
    PRIMARY KEY (instance, account)
);
CREATE INDEX guests_account ON guests (account);
",
    "
-- Files in the folder `packages`, one row each.
CREATE TABLE packages (
    -- Its content id.
    id TEXT NOT NULL PRIMARY KEY,
    name TEXT NOT NULL,
    platform TEXT NOT NULL,
    bytes BIGINT NOT NULL,
    -- What the hub counted, as JSON.
    cost TEXT NOT NULL
);
-- Whoever uploaded it has it: two accounts can have the same. One that nobody has goes, with its file.
CREATE TABLE package_owners (
    package TEXT NOT NULL REFERENCES packages (id) ON DELETE CASCADE,
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created BIGINT NOT NULL,
    PRIMARY KEY (package, account)
);
CREATE INDEX package_owners_account ON package_owners (account);
",
    "
-- When it last signed in, or was added.
ALTER TABLE devices ADD COLUMN signed_in BIGINT NOT NULL DEFAULT 0;
UPDATE devices SET signed_in = created;
-- Devices that show a code by which an account can add them. Strangers ask for these.
CREATE TABLE device_requests (
    code_hash TEXT NOT NULL PRIMARY KEY,
    public_key TEXT NOT NULL UNIQUE,
    -- The account it wants, whether or not there is one.
    name_key TEXT NOT NULL,
    expires BIGINT NOT NULL
);
CREATE INDEX device_requests_expires ON device_requests (expires);
-- Names of deleted accounts that nobody gets yet.
CREATE TABLE freed_names (
    name_key TEXT NOT NULL PRIMARY KEY,
    until BIGINT NOT NULL
);
-- Instances that are gone here, but whose nodes have not confirmed it.
CREATE TABLE closing (
    id TEXT NOT NULL PRIMARY KEY,
    node TEXT NOT NULL
);
",
    "
-- Since when its node has said without a break that nobody is in it; NULL: somebody is, may be on the way, or nobody knows.
ALTER TABLE instances ADD COLUMN empty_since BIGINT;
",
    "
-- Accounts that nodes were not yet seen to remove from their instances. An account may be gone by then.
CREATE TABLE removals (
    account TEXT NOT NULL,
    node TEXT NOT NULL,
    -- How often that was wanted: what a node confirms may be older than the last time.
    times BIGINT NOT NULL DEFAULT 1,
    PRIMARY KEY (account, node)
);
",
    "
-- Who may join without a link: 'public', 'friends_plus', 'friends_only' or 'invite_only', as every instance was before.
ALTER TABLE instances ADD COLUMN type TEXT NOT NULL DEFAULT 'invite_only';
-- 1: only its owner comes in.
ALTER TABLE instances ADD COLUMN locked BIGINT NOT NULL DEFAULT 0;
-- Whom an instance keeps out.
CREATE TABLE bans (
    instance TEXT NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created BIGINT NOT NULL,
    -- NULL: for good.
    until BIGINT,
    PRIMARY KEY (instance, account)
);
CREATE INDEX bans_account ON bans (account);
CREATE INDEX bans_until ON bans (until);
-- `removals` with the one instance, or '' for all that the node has.
CREATE TABLE removals_new (
    account TEXT NOT NULL,
    node TEXT NOT NULL,
    instance TEXT NOT NULL,
    times BIGINT NOT NULL DEFAULT 1,
    PRIMARY KEY (account, node, instance)
);
INSERT INTO removals_new (account, node, instance, times) SELECT account, node, '', times FROM removals;
DROP TABLE removals;
ALTER TABLE removals_new RENAME TO removals;
",
    "
-- 1: its friends don't learn when it is online, nor where.
ALTER TABLE accounts ADD COLUMN hidden BIGINT NOT NULL DEFAULT 0;
",
    "
-- Friends of an instance's owner who may kick, ban and lock there.
CREATE TABLE moderators (
    instance TEXT NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created BIGINT NOT NULL,
    PRIMARY KEY (instance, account)
);
CREATE INDEX moderators_account ON moderators (account);
",
    "
-- Accounts that nobody hears in an instance.
CREATE TABLE mutes (
    instance TEXT NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created BIGINT NOT NULL,
    PRIMARY KEY (instance, account)
);
CREATE INDEX mutes_account ON mutes (account);
-- How often its mutes have changed, and up to which change its node knows them.
ALTER TABLE instances ADD COLUMN mutes_changed BIGINT NOT NULL DEFAULT 0;
ALTER TABLE instances ADD COLUMN mutes_told BIGINT NOT NULL DEFAULT 0;
",
    "
CREATE TABLE blocks (
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    blocked TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created BIGINT NOT NULL,
    PRIMARY KEY (account, blocked)
);
CREATE INDEX blocks_blocked ON blocks (blocked);
-- How often whom it has blocked has changed.
ALTER TABLE accounts ADD COLUMN blocks_changed BIGINT NOT NULL DEFAULT 0;
-- Nodes that may not know the newest list of an account.
CREATE TABLE untold_blocks (
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    node TEXT NOT NULL,
    PRIMARY KEY (account, node)
);
",
    "
-- The format version of the file; NULL until the hub has looked (ADR 0269).
ALTER TABLE packages ADD COLUMN format BIGINT;
",
];

/// An account as others see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Account {
    /// Its id, which never changes.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// How a friendship stands, seen from one side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Both agreed.
    Friends,
    /// The viewer asked and waits.
    Asked,
    /// The other one asked and waits for the viewer.
    Asking,
}

/// Somebody the viewer is friends with, or may become.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Friend {
    /// Who.
    pub account: Account,
    /// How it stands.
    pub state: State,
    /// `online`, `offline` or `unknown`: only of friends, and only in the list of them ([`Db::friends`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presence: Option<&'static str>,
    /// Where it is, if the viewer may join that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance: Option<Instance>,
}

impl Friend {
    fn new(account: Account, state: State) -> Friend {
        Friend {
            account,
            state,
            presence: None,
            instance: None,
        }
    }
}

/// The one connection to the database.
pub struct Db(Connection);

impl Db {
    /// Opens the database at `path`, makes it if there is none, and brings it to this version.
    pub fn open(path: &Path) -> Result<Db, Error> {
        let mut db = Connection::open(path)?;
        // `civbb-hub invite` writes beside a running hub: readers go on during a write, writers wait for each other.
        db.busy_timeout(Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        migrate(&mut db, STEPS)?;
        Ok(Db(db))
    }

    /// Writers take turns from the start, so what one reads still holds when it writes.
    fn write(&mut self) -> Result<Transaction<'_>, Error> {
        Ok(self.0.transaction_with_behavior(TransactionBehavior::Immediate)?)
    }

    /// A new invite code for `life` seconds; `by` an account, which may make `limit` in 30 days, or the operator.
    pub fn invite(&mut self, by: Option<(&str, u32)>, life: i64, now: i64) -> Result<String, Error> {
        let code = credentials::invite()?;
        let tx = self.write()?;
        if let Some((account, limit)) = by {
            let sql = "SELECT COUNT(*) FROM invite_codes WHERE made_by = ?1 AND created > ?2";
            let made: u32 = tx.query_row(sql, params![account, now - INVITE_WINDOW], |r| r.get(0))?;
            if made >= limit {
                return Err(Error::TooMany);
            }
        }
        let sql = "INSERT INTO invite_codes (code_hash, made_by, created, expires) VALUES (?1, ?2, ?3, ?4)";
        let by = by.map(|(account, _)| account);
        tx.execute(sql, params![credentials::invite_hash(&code), by, now, now + life])?;
        tx.commit()?;
        Ok(code)
    }

    /// Makes an account and its first device, using up the invite code. Without a valid code nothing tells which names
    /// are taken; with one, a taken name leaves the code unused.
    pub fn register(&mut self, name: &str, public_key: &str, invite: &str, now: i64) -> Result<Account, Error> {
        let (code, name_key) = (credentials::invite_hash(invite), name.to_ascii_lowercase());
        let (account, device) = (credentials::id()?, credentials::id()?);
        let tx = self.write()?;
        let valid = "SELECT 1 FROM invite_codes WHERE code_hash = ?1 AND used IS NULL AND expires > ?2";
        if !exists(&tx, valid, params![code, now])? {
            return Err(Error::Invite);
        }
        let kept = "SELECT 1 FROM freed_names WHERE name_key = ?1 AND until > ?2";
        if exists(&tx, "SELECT 1 FROM accounts WHERE name_key = ?1", [&name_key])?
            || exists(&tx, kept, params![name_key, now])?
        {
            return Err(Error::NameTaken);
        }
        if exists(&tx, "SELECT 1 FROM devices WHERE public_key = ?1", params![public_key])? {
            return Err(Error::DeviceTaken);
        }
        let sql = "INSERT INTO accounts (id, name, name_key, created) VALUES (?1, ?2, ?3, ?4)";
        tx.execute(sql, params![account, name, name_key, now])?;
        let sql = "INSERT INTO devices (id, account, public_key, created, signed_in) VALUES (?1, ?2, ?3, ?4, ?4)";
        tx.execute(sql, params![device, account, public_key, now])?;
        let sql = "UPDATE invite_codes SET used = ?1, used_by = ?2 WHERE code_hash = ?3 AND used IS NULL";
        if tx.execute(sql, params![now, account, code])? != 1 {
            return Err(Error::Invite);
        }
        tx.commit()?;
        Ok(Account {
            id: account,
            name: name.to_owned(),
        })
    }

    /// The account and the device id that a public key belongs to.
    pub fn device(&self, public_key: &str) -> Result<Option<(Account, String)>, Error> {
        let sql =
            "SELECT a.id, a.name, d.id FROM devices d JOIN accounts a ON a.id = d.account WHERE d.public_key = ?1";
        let row = (self.0).query_row(sql, [public_key], |r| Ok((account(r)?, r.get(2)?)));
        Ok(row.optional()?)
    }

    /// Stores a session of a device, and drops those that have ended.
    pub fn sign_in(&mut self, device: &str, token_hash: &str, now: i64) -> Result<(), Error> {
        let tx = self.write()?;
        tx.execute("DELETE FROM sessions WHERE expires <= ?1", [now])?;
        // Removed since it proved its key.
        if tx.execute("UPDATE devices SET signed_in = ?1 WHERE id = ?2", params![now, device])? == 0 {
            return Err(Error::UnknownDevice);
        }
        let sql = "INSERT INTO sessions (token_hash, device, expires) VALUES (?1, ?2, ?3)";
        tx.execute(sql, params![token_hash, device, now + SESSION_LIFE])?;
        Ok(tx.commit()?)
    }

    /// Whose session it is and of which device, if it has not ended.
    pub fn session(&self, token_hash: &str, now: i64) -> Result<Option<(Account, String)>, Error> {
        let sql = "SELECT a.id, a.name, d.id FROM sessions s JOIN devices d ON d.id = s.device
            JOIN accounts a ON a.id = d.account WHERE s.token_hash = ?1 AND s.expires > ?2";
        let row = (self.0).query_row(sql, params![token_hash, now], |r| Ok((account(r)?, r.get(2)?)));
        Ok(row.optional()?)
    }

    /// Ends a session.
    pub fn sign_out(&self, token_hash: &str) -> Result<(), Error> {
        self.0
            .execute("DELETE FROM sessions WHERE token_hash = ?1", [token_hash])?;
        Ok(())
    }

    /// `me` asks the account called `name`. Whoever is asked back by somebody they asked becomes a friend; asking again
    /// changes nothing.
    pub fn ask(&mut self, me: &str, name: &str, now: i64) -> Result<Friend, Error> {
        let tx = self.write()?;
        let sql = "SELECT id, name FROM accounts WHERE name_key = ?1";
        let other = (tx.query_row(sql, [name.to_ascii_lowercase()], account).optional()?).ok_or(Error::NotFound)?;
        if other.id == me {
            return Err(Error::Yourself);
        }
        // Mine first: who both have blocked each other hears of their own, which they can lift.
        if blocks::has(&tx, me, &other.id)? {
            return Err(Error::Blocked);
        }
        if blocks::has(&tx, &other.id, me)? {
            return Err(Error::NotFound);
        }
        let mine = friends(&tx, me)?;
        let state = match mine.iter().find(|f| f.account == other).map(|f| f.state) {
            Some(State::Asking) => {
                accept(&tx, me, &other.id, now)?;
                State::Friends
            }
            Some(state) => state,
            None => {
                let theirs = friends(&tx, &other.id)?;
                if count(&mine, State::Asked) >= ASKED || count(&theirs, State::Asking) >= ASKING {
                    return Err(Error::TooMany);
                }
                let (low, high) = pair(me, &other.id);
                let sql = "INSERT INTO friendships (low, high, asked_by, created) VALUES (?1, ?2, ?3, ?4)";
                tx.execute(sql, params![low, high, me, now])?;
                State::Asked
            }
        };
        tx.commit()?;
        Ok(Friend::new(other, state))
    }

    /// `me` accepts what the account `other` asked.
    pub fn accept(&mut self, me: &str, other: &str, now: i64) -> Result<Friend, Error> {
        let tx = self.write()?;
        let asking = |f: &Friend| f.account.id == other && f.state == State::Asking;
        let friend = (friends(&tx, me)?.into_iter().find(asking)).ok_or(Error::NotFound)?;
        accept(&tx, me, other, now)?;
        tx.commit()?;
        Ok(Friend::new(friend.account, State::Friends))
    }

    /// Ends whatever is between the two: a friendship, and what one moderates of the other by it, or a question of either.
    pub fn remove(&mut self, me: &str, other: &str) -> Result<(), Error> {
        let (low, high) = pair(me, other);
        let tx = self.write()?;
        if tx.execute("DELETE FROM friendships WHERE low = ?1 AND high = ?2", [low, high])? == 0 {
            return Err(Error::NotFound);
        }
        moderators::part(&tx, me, other)?;
        Ok(tx.commit()?)
    }
}

/// Runs the steps a database has not had, all or none.
fn migrate(db: &mut Connection, steps: &[&str]) -> Result<(), Error> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version BIGINT NOT NULL)")?;
    let version: u32 = tx.query_row("SELECT COUNT(*) FROM schema_version", [], |r| r.get(0))?;
    let missing = steps.get(version as usize..).ok_or_else(|| {
        Error::Internal(format!(
            "the database has version {version}, this hub knows {}: it is older than the one that made it",
            steps.len()
        ))
    })?;
    for (step, version) in missing.iter().zip(version + 1..) {
        tx.execute_batch(step)?;
        // One row per step that ran.
        tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [version])?;
    }
    Ok(tx.commit()?)
}

fn exists(tx: &Connection, sql: &str, params: impl rusqlite::Params) -> Result<bool, Error> {
    Ok(tx.query_row(sql, params, |_| Ok(())).optional()?.is_some())
}

/// An account from a row that starts with its id and name.
fn account(row: &rusqlite::Row) -> rusqlite::Result<Account> {
    Ok(Account {
        id: row.get(0)?,
        name: row.get(1)?,
    })
}

fn pair<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if a < b { (a, b) } else { (b, a) }
}

fn count(friends: &[Friend], state: State) -> usize {
    friends.iter().filter(|f| f.state == state).count()
}

/// Everybody `me` is friends with, has asked, or is asked by, by name.
fn friends(db: &Connection, me: &str) -> Result<Vec<Friend>, Error> {
    let sql = "SELECT a.id, a.name, f.accepted IS NOT NULL, f.asked_by = ?1
        FROM friendships f JOIN accounts a ON a.id = CASE WHEN f.low = ?1 THEN f.high ELSE f.low END
        WHERE f.low = ?1 OR f.high = ?1 ORDER BY a.name_key";
    let mut query = db.prepare(sql)?;
    let rows = query.query_map([me], |r| {
        let state = match (r.get(2)?, r.get(3)?) {
            (true, _) => State::Friends,
            (false, true) => State::Asked,
            (false, false) => State::Asking,
        };
        Ok(Friend::new(account(r)?, state))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Makes friends of two accounts, one of which asked, if both have room.
fn accept(tx: &Transaction, me: &str, other: &str, now: i64) -> Result<(), Error> {
    for who in [me, other] {
        if count(&friends(tx, who)?, State::Friends) >= FRIENDS {
            return Err(Error::TooMany);
        }
    }
    let (low, high) = pair(me, other);
    let sql = "UPDATE friendships SET accepted = ?1 WHERE low = ?2 AND high = ?3";
    tx.execute(sql, params![now, low, high])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::instances::Role;
    use super::*;

    pub fn empty() -> Db {
        Db::open(Path::new(":memory:")).unwrap()
    }

    /// `n` accounts called `user0`, `user1`, and so on.
    pub fn accounts(db: &mut Db, n: usize) -> Vec<Account> {
        let mut make = |i| {
            let code = db.invite(None, 10, 0).unwrap();
            db.register(&format!("user{i}"), &format!("key{i}"), &code, 0).unwrap()
        };
        (0..n).map(&mut make).collect()
    }

    #[test]
    fn a_code_makes_one_account_in_its_time() {
        let mut db = empty();
        let code = db.invite(None, 10, 100).unwrap();
        let late = db.register("Late", "k", &code, 110);
        assert!(matches!(late, Err(Error::Invite)), "{late:?}");
        db.register("Anna", "k", &code, 109).unwrap();
        let again = db.register("Ben", "k2", &code, 109);
        assert!(matches!(again, Err(Error::Invite)), "{again:?}");

        // Refused for the name or the key, a code stays good.
        let code = db.invite(None, 10, 100).unwrap();
        assert!(matches!(db.register("ANNA", "k2", &code, 100), Err(Error::NameTaken)));
        assert!(matches!(db.register("Ben", "k", &code, 100), Err(Error::DeviceTaken)));
        db.register("Ben", "k2", &code, 100).unwrap();
    }

    #[test]
    fn an_account_makes_a_few_codes_in_30_days() {
        let mut db = empty();
        let anna = accounts(&mut db, 1).remove(0).id;
        let mut make = |now| db.invite(Some((&anna, 2)), INVITE_LIFE, now);
        make(0).unwrap();
        make(DAY).unwrap();
        assert!(matches!(make(29 * DAY), Err(Error::TooMany)));
        make(30 * DAY).unwrap();
        assert!(matches!(make(30 * DAY), Err(Error::TooMany)));
    }

    #[test]
    fn a_session_ends_by_itself_and_leaves_no_row() {
        let mut db = empty();
        let anna = accounts(&mut db, 1).remove(0);
        let (_, device) = db.device("key0").unwrap().unwrap();
        db.sign_in(&device, "one", 0).unwrap();
        assert_eq!(
            db.session("one", SESSION_LIFE - 1).unwrap(),
            Some((anna, device.clone()))
        );
        assert_eq!(db.session("one", SESSION_LIFE).unwrap(), None);
        db.sign_in(&device, "two", SESSION_LIFE).unwrap();
        let rows: u32 =
            db.0.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
                .unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn friends_and_open_questions_are_limited() {
        let mut db = empty();
        let all = accounts(&mut db, ASKED + 2);
        let me = &all[0].id;
        for i in 1..=ASKED {
            db.ask(me, &format!("user{i}"), 0).unwrap();
        }
        let last = format!("user{}", ASKED + 1);
        assert!(matches!(db.ask(me, &last, 0), Err(Error::TooMany)));
        assert_eq!(db.ask(me, "USER1", 0).unwrap().state, State::Asked, "asking again");
        db.accept(&all[1].id, me, 0).unwrap();
        db.ask(me, &last, 0).unwrap();

        // Full lists, written straight into the table.
        let fill = |db: &Db, who: &str, n: usize, accepted: Option<i64>| {
            for i in 0..n {
                let id = format!("{}{i:04}", if accepted.is_some() { "f" } else { "e" });
                let sql = "INSERT INTO accounts (id, name, name_key, created) VALUES (?1, ?1, ?1, 0)";
                db.0.execute(sql, [&id]).unwrap();
                let (low, high) = pair(&id, who);
                let sql = "INSERT INTO friendships VALUES (?1, ?2, ?3, 0, ?4)";
                db.0.execute(sql, params![low, high, id, accepted]).unwrap();
            }
        };
        let (busy, asker) = (&all[2].id, &all[3].id);
        db.remove(me, busy).unwrap();
        fill(&db, busy, ASKING, None);
        assert!(matches!(db.ask(asker, "user2", 0), Err(Error::TooMany)));
        db.accept(busy, "e0000", 0).unwrap();
        db.ask(asker, "user2", 0).unwrap();
        fill(&db, busy, FRIENDS - 1, Some(0));
        assert!(matches!(db.accept(busy, asker, 0), Err(Error::TooMany)));
        db.remove(busy, "f0000").unwrap();
        db.accept(busy, asker, 0).unwrap();
    }

    #[test]
    fn instances_and_removals_from_before_types_stay_what_they_were() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db, &STEPS[..6]).unwrap();
        db.execute_batch(
            "INSERT INTO accounts (id, name, name_key, created) VALUES ('a', 'Anna', 'anna', 0);
            INSERT INTO instances (id, owner, node, created) VALUES ('i', 'a', 'home', 0);
            INSERT INTO removals VALUES ('b', 'home', 3)",
        )
        .unwrap();
        migrate(&mut db, STEPS).unwrap();
        let db = Db(db);
        let instance = &db.instances("a", 0).unwrap()[0];
        assert_eq!((instance.kind.as_str(), instance.locked), ("invite_only", false));
        let removal = &db.removals().unwrap()[0];
        assert_eq!((removal.account.as_str(), &removal.instance), ("b", &None));
        db.removed(removal).unwrap();
        assert_eq!(db.removals().unwrap(), []);
    }

    #[test]
    fn a_database_from_before_moderators_goes_on_and_gets_them() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db, &STEPS[..8]).unwrap();
        db.execute_batch(
            "INSERT INTO accounts (id, name, name_key, created) VALUES ('a', 'Anna', 'anna', 0), ('b', 'Ben', 'ben', 0), ('c', 'Cem', 'cem', 0);
            INSERT INTO friendships VALUES ('a', 'b', 'a', 0, 0);
            INSERT INTO instances (id, owner, node, created, type, locked) VALUES ('i', 'a', 'home', 0, 'public', 1);
            INSERT INTO bans VALUES ('i', 'c', 0, NULL)",
        )
        .unwrap();
        migrate(&mut db, STEPS).unwrap();
        let mut db = Db(db);
        assert_eq!(db.instance("b", "i", 0).unwrap().role, Role::Visitor);
        assert!(matches!(db.joining("b", "i", 0), Err(Error::Locked)));
        db.name_moderator("a", "i", "b", 0).unwrap();
        assert_eq!(db.joining("b", "i", 0).unwrap().role, Role::Moderator);
        assert_eq!(db.banned("b", "i", 0).unwrap()[0].id, "c");
    }

    #[test]
    fn a_database_gets_only_the_steps_it_lacks_and_a_newer_one_is_refused() {
        let mut db = Connection::open_in_memory().unwrap();
        let steps = ["CREATE TABLE a (x BIGINT)", "CREATE TABLE b (x BIGINT)"];
        migrate(&mut db, &steps[..1]).unwrap();
        migrate(&mut db, &steps).unwrap();
        migrate(&mut db, &steps).unwrap();
        db.execute_batch("INSERT INTO a VALUES (1); INSERT INTO b VALUES (1)")
            .unwrap();
        let older = migrate(&mut db, &steps[..1]).unwrap_err().to_string();
        assert!(older.contains("version 2, this hub knows 1"), "{older}");

        // A step that fails leaves nothing behind.
        let broken = [steps[0], steps[1], "CREATE TABLE c (x BIGINT); nonsense"];
        assert!(migrate(&mut db, &broken).is_err());
        assert!(db.execute_batch("SELECT * FROM c").is_err());
        migrate(&mut db, &steps).unwrap();
    }
}
