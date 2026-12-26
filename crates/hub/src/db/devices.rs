//! The devices of accounts: adding one by the code it shows, removing them, and the end of an account (ADR 0215); and whom nodes have
//! to remove for that (ADR 0223).

use rusqlite::{OptionalExtension, Transaction, params};
use serde::Serialize;

use super::{DAY, Db, exists};
use crate::credentials;
use crate::error::Error;

/// Devices of one account.
const DEVICES: u32 = 10;
/// Seconds in which a device must be added by the code it shows.
pub const DEVICE_CODE_LIFE: i64 = 15 * 60;
/// Devices that show a code at once. Strangers ask for these.
const WAITING: u32 = 10_000;
/// Seconds in which nobody gets the name of a deleted account.
const NAME_KEPT: i64 = 90 * DAY;

/// A device, as its account sees it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Device {
    /// Its id.
    pub id: String,
    /// When it was added.
    pub created: i64,
    /// When it last signed in, or was added.
    pub signed_in: i64,
    /// Whether it is the one that asks.
    pub current: bool,
}

/// Adds the device that shows `code` and named this account, and forgets the code.
fn add(tx: &Transaction, account: &str, code: &str, now: i64) -> Result<String, Error> {
    let hash = credentials::invite_hash(code);
    let sql = "SELECT public_key FROM device_requests WHERE code_hash = ?1 AND expires > ?2
        AND name_key = (SELECT name_key FROM accounts WHERE id = ?3)";
    let key: Option<String> = tx
        .query_row(sql, params![hash, now, account], |r| r.get(0))
        .optional()?;
    let key = key.ok_or(Error::DeviceCode)?;
    tx.execute("DELETE FROM device_requests WHERE code_hash = ?1", [hash])?;
    if exists(tx, "SELECT 1 FROM devices WHERE public_key = ?1", [&key])? {
        return Err(Error::DeviceTaken);
    }
    let id = credentials::id()?;
    let sql = "INSERT INTO devices (id, account, public_key, created, signed_in) VALUES (?1, ?2, ?3, ?4, ?4)";
    tx.execute(sql, params![id, account, key, now])?;
    Ok(id)
}

fn devices(tx: &Transaction, account: &str) -> Result<u32, Error> {
    let sql = "SELECT COUNT(*) FROM devices WHERE account = ?1";
    Ok(tx.query_row(sql, [account], |r| r.get(0))?)
}

/// Leaves `account` to be removed from every node that may have it.
fn remove_from_nodes(tx: &Transaction, account: &str) -> Result<(), Error> {
    let sql = "INSERT INTO removals (account, node, instance) SELECT DISTINCT ?1, node, '' FROM instances WHERE true
        ON CONFLICT (account, node, instance) DO UPDATE SET times = removals.times + 1";
    tx.execute(sql, [account])?;
    Ok(())
}

/// An account that a node has to remove from an instance, or from all it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    /// The account's id.
    pub account: String,
    /// The node's name.
    pub node: String,
    /// The one instance.
    pub instance: Option<String>,
    /// How often that was wanted.
    times: i64,
}

impl Db {
    /// A code for a device to show, whose key asks to be added to the account called `name`. Nothing tells whether there is one.
    pub fn request_device(&mut self, name: &str, public_key: &str, now: i64) -> Result<String, Error> {
        let code = credentials::device_code()?;
        let tx = self.write()?;
        if exists(&tx, "SELECT 1 FROM devices WHERE public_key = ?1", [public_key])? {
            return Err(Error::DeviceTaken);
        }
        let sql = "DELETE FROM device_requests WHERE expires <= ?1 OR public_key = ?2";
        tx.execute(sql, params![now, public_key])?;
        if tx.query_row("SELECT COUNT(*) FROM device_requests", [], |r| r.get::<_, u32>(0))? >= WAITING {
            return Err(Error::Rate(60));
        }
        let sql = "INSERT INTO device_requests (code_hash, public_key, name_key, expires) VALUES (?1, ?2, ?3, ?4)";
        let hash = credentials::invite_hash(&code);
        tx.execute(
            sql,
            params![hash, public_key, name.to_ascii_lowercase(), now + DEVICE_CODE_LIFE],
        )?;
        tx.commit()?;
        Ok(code)
    }

    /// Adds the device that shows `code` to the account `me`, which it must have named.
    pub fn add_device(&mut self, me: &str, code: &str, now: i64) -> Result<Device, Error> {
        let tx = self.write()?;
        if devices(&tx, me)? >= DEVICES {
            return Err(Error::TooMany);
        }
        let id = add(&tx, me, code, now)?;
        tx.commit()?;
        Ok(Device {
            id,
            created: now,
            signed_in: now,
            current: false,
        })
    }

    /// Gives the account called `name` to the device that shows `code`, and to no other: for who lost the only one.
    pub fn replace_devices(&mut self, name: &str, code: &str, now: i64) -> Result<(), Error> {
        let tx = self.write()?;
        let sql = "SELECT id FROM accounts WHERE name_key = ?1";
        let account: Option<String> = tx
            .query_row(sql, [name.to_ascii_lowercase()], |r| r.get(0))
            .optional()?;
        let account = account.ok_or(Error::NotFound)?;
        tx.execute("DELETE FROM devices WHERE account = ?1", [&account])?;
        add(&tx, &account, code, now)?;
        remove_from_nodes(&tx, &account)?;
        Ok(tx.commit()?)
    }

    /// Whether the device `id` has not been removed.
    pub fn has_device(&self, id: &str) -> Result<bool, Error> {
        exists(&self.0, "SELECT 1 FROM devices WHERE id = ?1", [id])
    }

    /// Whom nodes have to remove, by node.
    pub fn removals(&self) -> Result<Vec<Removal>, Error> {
        let sql = "SELECT account, node, instance, times FROM removals ORDER BY node, account, instance";
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([], |r| {
            Ok(Removal {
                account: r.get(0)?,
                node: r.get(1)?,
                instance: Some(r.get(2)?).filter(|i: &String| !i.is_empty()),
                times: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The node has done it. If it was wanted once more since, that is still to be done.
    pub fn removed(&self, done: &Removal) -> Result<(), Error> {
        let sql = "DELETE FROM removals WHERE account = ?1 AND node = ?2 AND instance = ?3 AND times = ?4";
        let instance = done.instance.as_deref().unwrap_or_default();
        self.0
            .execute(sql, params![done.account, done.node, instance, done.times])?;
        Ok(())
    }

    /// The devices of the account `me`, which asks from the device `current`, oldest first.
    pub fn devices(&self, me: &str, current: &str) -> Result<Vec<Device>, Error> {
        let sql = "SELECT id, created, signed_in, id = ?2 FROM devices WHERE account = ?1 ORDER BY created, id";
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([me, current], |r| {
            Ok(Device {
                id: r.get(0)?,
                created: r.get(1)?,
                signed_in: r.get(2)?,
                current: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Removes a device of the account `me` and ends its sessions. The last one stays, or nobody could sign in any more.
    pub fn remove_device(&mut self, me: &str, id: &str) -> Result<(), Error> {
        let tx = self.write()?;
        let left = devices(&tx, me)?;
        if tx.execute("DELETE FROM devices WHERE id = ?1 AND account = ?2", [id, me])? == 0 {
            return Err(Error::NotFound);
        }
        if left < 2 {
            return Err(Error::LastDevice);
        }
        remove_from_nodes(&tx, me)?;
        Ok(tx.commit()?)
    }

    /// Deletes the account `me` and all that is only its own. Its instances are left to be closed on their nodes, its packages'
    /// files to `Store::sweep`, and its name is free after a while.
    pub fn delete_account(&mut self, me: &str, now: i64) -> Result<(), Error> {
        let tx = self.write()?;
        tx.execute("DELETE FROM freed_names WHERE until <= ?1", [now])?;
        let sql = "INSERT INTO freed_names (name_key, until) SELECT name_key, ?2 FROM accounts WHERE id = ?1";
        if tx.execute(sql, params![me, now + NAME_KEPT])? == 0 {
            // By another request, a moment ago.
            return Err(Error::Session);
        }
        let sql = "INSERT INTO closing (id, node) SELECT id, node FROM instances WHERE owner = ?1";
        tx.execute(sql, [me])?;
        remove_from_nodes(&tx, me)?;
        // Those that made an account stay, without who made them; the others are of no use to whom they were given.
        tx.execute("DELETE FROM invite_codes WHERE made_by = ?1 AND used IS NULL", [me])?;
        tx.execute("DELETE FROM accounts WHERE id = ?1", [me])?;
        Ok(tx.commit()?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::instances::Kind;
    use super::super::tests::{accounts, empty};
    use super::super::{INVITE_LIFE, SESSION_LIFE};
    use super::*;

    fn rows(db: &Db, table: &str) -> u32 {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        db.0.query_row(&sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_code_adds_the_device_that_shows_it_to_the_account_it_named() {
        let mut db = empty();
        let [anna, ben] = accounts(&mut db, 2).try_into().unwrap();
        let code = db.request_device("USER0", "new", 0).unwrap();
        assert!(matches!(db.add_device(&ben.id, &code, 0), Err(Error::DeviceCode)));
        let late = db.add_device(&anna.id, &code, DEVICE_CODE_LIFE);
        assert!(matches!(late, Err(Error::DeviceCode)), "{late:?}");
        let sloppy = code.to_lowercase().replace('-', " ");
        db.add_device(&anna.id, &sloppy, DEVICE_CODE_LIFE - 1).unwrap();
        assert_eq!(db.device("new").unwrap().unwrap().0, anna);
        assert!(matches!(db.add_device(&anna.id, &code, 0), Err(Error::DeviceCode)));

        // A key asks for one account at a time, and only while it has none.
        assert!(matches!(db.request_device("user0", "new", 0), Err(Error::DeviceTaken)));
        let old = db.request_device("user0", "newer", 0).unwrap();
        let code = db.request_device("user1", "newer", 0).unwrap();
        assert!(matches!(db.add_device(&anna.id, &old, 0), Err(Error::DeviceCode)));
        db.add_device(&ben.id, &code, 0).unwrap();
        db.request_device("nobody", "k", 0).unwrap();
        assert_eq!(rows(&db, "device_requests"), 1);
    }

    #[test]
    fn devices_and_waiting_ones_are_limited() {
        let mut db = empty();
        let anna = accounts(&mut db, 1).remove(0).id;
        for i in 1..DEVICES {
            let code = db.request_device("user0", &format!("k{i}"), 0).unwrap();
            db.add_device(&anna, &code, 0).unwrap();
        }
        let code = db.request_device("user0", "last", 0).unwrap();
        assert!(matches!(db.add_device(&anna, &code, 0), Err(Error::TooMany)));
        let all = db.devices(&anna, "").unwrap();
        db.remove_device(&anna, &all[0].id).unwrap();
        db.add_device(&anna, &code, 0).unwrap();

        let sql = "INSERT INTO device_requests VALUES (?1, ?1, 'x', 5)";
        for i in 0..WAITING {
            db.0.execute(sql, [format!("w{i}")]).unwrap();
        }
        assert!(matches!(db.request_device("user0", "k", 4), Err(Error::Rate(_))));
        db.request_device("user0", "k", 5).unwrap();
        assert_eq!(rows(&db, "device_requests"), 1, "the others' time is over");
    }

    #[test]
    fn a_removed_device_has_no_session_and_the_last_one_stays() {
        let mut db = empty();
        let [anna, ben] = accounts(&mut db, 2).try_into().unwrap();
        let first = db.device("key0").unwrap().unwrap().1;
        db.sign_in(&first, "one", 7).unwrap();
        let last = db.remove_device(&anna.id, &first);
        assert!(matches!(last, Err(Error::LastDevice)), "{last:?}");

        let code = db.request_device("user0", "new", 8).unwrap();
        let second = db.add_device(&anna.id, &code, 9).unwrap().id;
        let all = db.devices(&anna.id, &second).unwrap();
        let seen = all.iter().map(|d| (d.created, d.signed_in, d.current));
        assert_eq!(seen.collect::<Vec<_>>(), [(0, 7, false), (9, 9, true)]);
        assert!(matches!(db.remove_device(&ben.id, &first), Err(Error::NotFound)));
        db.remove_device(&anna.id, &first).unwrap();
        assert_eq!(db.session("one", 10).unwrap(), None);
        // It had proved its key just before.
        assert!(matches!(db.sign_in(&first, "two", 10), Err(Error::UnknownDevice)));
        assert!(db.device("key0").unwrap().is_none());
    }

    #[test]
    fn the_operator_gives_an_account_to_one_device() {
        let mut db = empty();
        let anna = accounts(&mut db, 1).remove(0);
        let first = db.device("key0").unwrap().unwrap().1;
        db.sign_in(&first, "one", 0).unwrap();
        let wrong = db.replace_devices("User0", "0000-0000", 0);
        assert!(matches!(wrong, Err(Error::DeviceCode)), "{wrong:?}");
        assert!(db.session("one", 0).unwrap().is_some(), "nothing happened");
        let code = db.request_device("user0", "new", 0).unwrap();
        assert!(matches!(db.replace_devices("user1", &code, 0), Err(Error::NotFound)));
        db.replace_devices("User0", &code, 0).unwrap();
        assert_eq!(db.session("one", 0).unwrap(), None);
        assert_eq!(db.devices(&anna.id, "").unwrap().len(), 1);
        assert_eq!(db.device("new").unwrap().unwrap().0, anna);
    }

    #[test]
    fn an_account_is_removed_from_every_node_until_that_says_so() {
        let mut db = empty();
        let [anna, ben] = accounts(&mut db, 2).try_into().unwrap();
        for (id, node) in [("i", "home"), ("j", "home"), ("k", "away")] {
            db.add_instance((&ben.id, id), node, Kind::InviteOnly, None, 0).unwrap();
        }
        let lose_one = |db: &mut Db, new: &str| {
            let code = db.request_device("user0", new, 0).unwrap();
            let id = db.add_device(&anna.id, &code, 0).unwrap().id;
            assert!(db.has_device(&id).unwrap());
            db.remove_device(&anna.id, &id).unwrap();
            assert!(!db.has_device(&id).unwrap());
        };
        let last = db.devices(&anna.id, "").unwrap()[0].id.clone();
        assert!(matches!(db.remove_device(&anna.id, &last), Err(Error::LastDevice)));
        assert_eq!(db.removals().unwrap(), [], "nobody was removed");
        lose_one(&mut db, "new");
        let wanted = |db: &Db| {
            let all = db.removals().unwrap().into_iter();
            all.map(|r| (r.account, r.node)).collect::<Vec<_>>()
        };
        let both = ["away", "home"].map(|node| (anna.id.clone(), node.to_owned()));
        assert_eq!(wanted(&db), both);
        // Another one is lost while a node is being asked.
        let asked = db.removals().unwrap();
        lose_one(&mut db, "newer");
        db.removed(&asked[0]).unwrap();
        assert_eq!(wanted(&db), both);
        db.removed(&db.removals().unwrap()[1]).unwrap();
        assert_eq!(wanted(&db), both[..1]);

        let code = db.request_device("user0", "newest", 0).unwrap();
        db.replace_devices("user0", &code, 0).unwrap();
        assert_eq!(wanted(&db), both);
        // Of an account that is gone too.
        db.removals().unwrap().iter().for_each(|r| db.removed(r).unwrap());
        db.delete_account(&anna.id, 0).unwrap();
        assert_eq!(wanted(&db), both);
    }

    #[test]
    fn of_a_deleted_account_only_its_name_is_left_for_a_while() {
        let mut db = empty();
        let [anna, ben] = accounts(&mut db, 2).try_into().unwrap();
        let device = db.device("key0").unwrap().unwrap().1;
        db.sign_in(&device, "one", 0).unwrap();
        db.ask(&anna.id, "user1", 0).unwrap();
        db.accept(&ben.id, &anna.id, 0).unwrap();
        let unused = db.invite(Some((&anna.id, 5)), INVITE_LIFE, 0).unwrap();
        db.add_instance((&anna.id, "i"), "home", Kind::InviteOnly, None, 0)
            .unwrap();
        db.add_instance((&ben.id, "j"), "home", Kind::InviteOnly, None, 0)
            .unwrap();
        for (id, owner) in [("i", &anna.id), ("j", &ben.id)] {
            db.link(owner, id, 1, 10, 0).unwrap();
        }
        let link = db.link(&ben.id, "j", 2, 10, 0).unwrap();
        db.enter(&anna.id, &link, 0).unwrap();

        db.delete_account(&anna.id, 0).unwrap();
        assert!(matches!(db.delete_account(&anna.id, 0), Err(Error::Session)));
        assert_eq!(db.session("one", 0).unwrap(), None);
        assert_eq!(super::super::friends(&db.0, &ben.id).unwrap(), []);
        assert_eq!(db.closing().unwrap(), [("i".into(), "home".into())]);
        assert_eq!(db.instances(&ben.id, 0).unwrap().len(), 1);
        for (table, left) in [("accounts", 1), ("devices", 1), ("guests", 0), ("instances", 1)] {
            assert_eq!(rows(&db, table), left, "{table}");
        }
        let taken = db.register("Eve", "e", &unused, 0);
        assert!(matches!(taken, Err(Error::Invite)), "{taken:?}");

        // What was on its way when the account went is refused as if the session had ended.
        for late in [
            db.add_instance((&anna.id, "k"), "home", Kind::InviteOnly, None, 0)
                .map(|_| ()),
            db.ask(&anna.id, "user1", 0).map(|_| ()),
            db.enter(&anna.id, &link, 0).map(|_| ()),
            db.invite(Some((&anna.id, 5)), INVITE_LIFE, 0).map(|_| ()),
        ] {
            assert!(matches!(late, Err(Error::Session)), "{late:?}");
        }

        let code = db.invite(None, 2 * NAME_KEPT, 0).unwrap();
        let early = db.register("User0", "k", &code, NAME_KEPT - 1);
        assert!(matches!(early, Err(Error::NameTaken)), "{early:?}");
        db.register("User0", "k", &code, NAME_KEPT).unwrap();
        // And once more, past the row of the first time.
        let again = db.device("k").unwrap().unwrap().0;
        db.delete_account(&again.id, NAME_KEPT + SESSION_LIFE).unwrap();
        assert_eq!(rows(&db, "freed_names"), 1);
    }
}
