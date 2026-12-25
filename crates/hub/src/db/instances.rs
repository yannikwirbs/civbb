//! Instances, the links that invite to them, and the accounts that came by one (ADR 0204).

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::{Account, DAY, Db, exists};
use crate::credentials;
use crate::error::Error;

/// Instances an account may have open: the design doc's `PERSONAL_NODE_MAX_INSTANCES` (§12b).
const INSTANCES: u32 = 3;
/// Links of one instance that still count.
const LINKS: u32 = 20;
/// Seconds a link may last at most.
pub const LINK_LIFE: i64 = 7 * DAY;
/// Accounts a link may bring in at most.
pub const LINK_USES: u32 = 100;

/// An instance, as those see it who may join it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Instance {
    /// Its id: its number on the node, as hex.
    pub id: String,
    /// Who opened it.
    pub owner: Account,
    /// The name of the node it is on.
    pub node: String,
    /// Players it holds at most, if its owner said so.
    #[serde(skip)]
    pub max_players: Option<u32>,
}

/// Every instance that the account ?1 may join: as its owner or as a guest.
const MINE: &str = "SELECT i.id, i.node, i.max_players, a.id, a.name FROM instances i JOIN accounts a ON a.id = i.owner
    WHERE (i.owner = ?1 OR EXISTS (SELECT 1 FROM guests g WHERE g.instance = i.id AND g.account = ?1))";

fn instance(row: &rusqlite::Row) -> rusqlite::Result<Instance> {
    Ok(Instance {
        id: row.get(0)?,
        node: row.get(1)?,
        max_players: row.get(2)?,
        owner: Account {
            id: row.get(3)?,
            name: row.get(4)?,
        },
    })
}

/// Forgets an instance, its links and its guests, and leaves it to be closed on its node.
fn forget(db: &Connection, id: &str) -> Result<(), Error> {
    db.execute(
        "INSERT INTO closing (id, node) SELECT id, node FROM instances WHERE id = ?1",
        [id],
    )?;
    db.execute("DELETE FROM instances WHERE id = ?1", [id])?;
    Ok(())
}

impl Db {
    /// Stores that `owner` has the instance `id` on `node`.
    pub fn add_instance(
        &mut self,
        (owner, id): (&str, &str),
        node: &str,
        max_players: Option<u32>,
        now: i64,
    ) -> Result<(), Error> {
        let tx = self.write()?;
        let sql = "SELECT COUNT(*) FROM instances WHERE owner = ?1";
        if tx.query_row(sql, [owner], |r| r.get::<_, u32>(0))? >= INSTANCES {
            return Err(Error::TooMany);
        }
        let sql = "INSERT INTO instances (id, owner, node, max_players, created) VALUES (?1, ?2, ?3, ?4, ?5)";
        tx.execute(sql, params![id, owner, node, max_players, now])?;
        Ok(tx.commit()?)
    }

    /// [`forget`].
    pub fn forget_instance(&mut self, id: &str) -> Result<(), Error> {
        let tx = self.write()?;
        forget(&tx, id)?;
        Ok(tx.commit()?)
    }

    /// `node` says that there are players in the instances `busy` and in no other. Forgets those in which nobody has been for
    /// `most` seconds, as far as the hub knows, and says how many.
    pub fn close_empty(&mut self, node: &str, busy: &HashSet<String>, most: i64, now: i64) -> Result<usize, Error> {
        let tx = self.write()?;
        let all: Vec<(String, Option<i64>)> = {
            let mut query = tx.prepare("SELECT id, empty_since FROM instances WHERE node = ?1")?;
            let rows = query.query_map([node], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        let mut closed = 0;
        for (id, since) in all {
            let since = match (busy.contains(&id), since) {
                (false, Some(since)) if now - since >= most => {
                    forget(&tx, &id)?;
                    closed += 1;
                    continue;
                }
                (false, None) => Some(now),
                (true, Some(_)) => None,
                _ => continue,
            };
            tx.execute(
                "UPDATE instances SET empty_since = ?1 WHERE id = ?2",
                params![since, id],
            )?;
        }
        tx.commit()?;
        Ok(closed)
    }

    /// Nobody knows who is in the instances on `node`, or was a moment ago.
    pub fn unwatched(&self, node: &str) -> Result<(), Error> {
        let sql = "UPDATE instances SET empty_since = NULL WHERE node = ?1 AND empty_since IS NOT NULL";
        self.0.execute(sql, [node])?;
        Ok(())
    }

    /// [`Db::instance`], which `me` is about to join: from now on it is not empty.
    pub fn joining(&self, me: &str, id: &str) -> Result<Instance, Error> {
        let instance = self.instance(me, id)?;
        self.0
            .execute("UPDATE instances SET empty_since = NULL WHERE id = ?1", [id])?;
        Ok(instance)
    }

    /// Has the instance `id` closed on `node` as soon as that answers, unless there still is one: who asked for a token may be gone
    /// instead of the instance.
    pub fn close_later(&self, id: &str, node: &str) -> Result<(), Error> {
        let sql =
            "INSERT INTO closing (id, node) SELECT ?1, ?2 WHERE NOT EXISTS (SELECT 1 FROM instances WHERE id = ?1)
            ON CONFLICT DO NOTHING";
        self.0.execute(sql, [id, node])?;
        Ok(())
    }

    /// The instances that are gone but may still be open on their nodes: their ids and the nodes' names.
    pub fn closing(&self) -> Result<Vec<(String, String)>, Error> {
        let mut query = self.0.prepare("SELECT id, node FROM closing ORDER BY node, id")?;
        let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The node has closed the instance `id`.
    pub fn closed(&self, id: &str) -> Result<(), Error> {
        self.0.execute("DELETE FROM closing WHERE id = ?1", [id])?;
        Ok(())
    }

    /// The instances that `me` may join, oldest first.
    pub fn instances(&self, me: &str) -> Result<Vec<Instance>, Error> {
        let mut query = self.0.prepare(&format!("{MINE} ORDER BY i.created, i.id"))?;
        let rows = query.query_map([me], instance)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The instance `id`, if `me` may join it. To others it does not exist.
    pub fn instance(&self, me: &str, id: &str) -> Result<Instance, Error> {
        let row = (self.0).query_row(&format!("{MINE} AND i.id = ?2"), [me, id], instance);
        row.optional()?.ok_or(Error::NotFound)
    }

    /// A new link to `me`'s own instance `id`, which lets in `uses` accounts within `life` seconds: its code.
    pub fn link(&mut self, me: &str, id: &str, uses: u32, life: i64, now: i64) -> Result<String, Error> {
        let code = credentials::invite()?;
        let tx = self.write()?;
        if !exists(&tx, "SELECT 1 FROM instances WHERE id = ?1 AND owner = ?2", [id, me])? {
            return Err(Error::NotFound);
        }
        tx.execute("DELETE FROM instance_links WHERE expires <= ?1", [now])?;
        let sql = "SELECT COUNT(*) FROM instance_links WHERE instance = ?1 AND uses > 0";
        if tx.query_row(sql, [id], |r| r.get::<_, u32>(0))? >= LINKS {
            return Err(Error::TooMany);
        }
        let sql = "INSERT INTO instance_links (code_hash, instance, made_by, created, expires, uses)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
        let hash = credentials::invite_hash(&code);
        tx.execute(sql, params![hash, id, me, now, now + life, uses])?;
        tx.commit()?;
        Ok(code)
    }

    /// Makes `me` a guest of the instance that a link's code leads to. Who may join it already uses nothing up.
    pub fn enter(&mut self, me: &str, code: &str, now: i64) -> Result<Instance, Error> {
        let hash = credentials::invite_hash(code);
        let tx = self.write()?;
        let sql = "SELECT instance FROM instance_links WHERE code_hash = ?1 AND expires > ?2";
        let id: Option<String> = tx.query_row(sql, params![hash, now], |r| r.get(0)).optional()?;
        let id = id.ok_or(Error::Link)?;
        if !exists(&tx, &format!("{MINE} AND i.id = ?2"), [me, &id])? {
            let sql = "UPDATE instance_links SET uses = uses - 1 WHERE code_hash = ?1 AND uses > 0";
            if tx.execute(sql, [&hash])? != 1 {
                return Err(Error::Link);
            }
            let sql = "INSERT INTO guests (instance, account, created) VALUES (?1, ?2, ?3)";
            tx.execute(sql, params![id, me, now])?;
        }
        tx.commit()?;
        self.instance(me, &id)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{accounts, empty};
    use super::*;

    fn ids<const N: usize>(db: &mut Db) -> [String; N] {
        let all: Vec<String> = accounts(db, N).into_iter().map(|a| a.id).collect();
        all.try_into().unwrap()
    }

    #[test]
    fn a_link_lets_in_so_many_accounts_in_its_time() {
        let mut db = empty();
        let [anna, ben, cem, dora] = ids(&mut db);
        db.add_instance((&anna, "i"), "home", Some(5), 0).unwrap();
        assert!(matches!(db.instance(&ben, "i"), Err(Error::NotFound)));
        assert!(matches!(db.link(&ben, "i", 1, 10, 0), Err(Error::NotFound)), "not his");

        let code = db.link(&anna, "i", 2, 10, 0).unwrap();
        // The owner's own try and a guest's second one use nothing up.
        for (who, now) in [(&anna, 0), (&ben, 0), (&ben, 9), (&cem, 9), (&ben, 9)] {
            let i = db.enter(who, &code.to_lowercase(), now).unwrap();
            assert_eq!((i.owner.name.as_str(), i.max_players), ("user0", Some(5)));
        }
        assert!(matches!(db.enter(&dora, &code, 9), Err(Error::Link)), "used up");
        assert!(matches!(db.enter(&ben, &code, 10), Err(Error::Link)), "expired");
        assert_eq!(
            db.instances(&ben).unwrap(),
            [db.instance(&ben, "i").unwrap()],
            "still a guest"
        );
        assert!(
            matches!(db.link(&ben, "i", 1, 10, 0), Err(Error::NotFound)),
            "guests make none"
        );
        // A code for an account is none for an instance, and the other way round.
        let other = db.invite(None, 10, 0).unwrap();
        assert!(matches!(db.enter(&dora, &other, 0), Err(Error::Link)));
        let code = db.link(&anna, "i", 1, 10, 10).unwrap();
        assert!(matches!(db.register("Eve", "k", &code, 10), Err(Error::Invite)));

        db.forget_instance("i").unwrap();
        assert!(db.instances(&ben).unwrap().is_empty());
        assert!(matches!(db.enter(&dora, &code, 10), Err(Error::Link)), "gone with it");
    }

    #[test]
    fn only_an_instance_that_is_gone_is_closed_on_its_node() {
        let mut db = empty();
        let [anna] = ids(&mut db);
        db.add_instance((&anna, "i"), "home", None, 0).unwrap();
        db.close_later("i", "home").unwrap();
        assert_eq!(db.closing().unwrap(), []);
        db.forget_instance("i").unwrap();
        let gone = [("i".into(), "home".into())];
        assert_eq!(db.closing().unwrap(), gone);
        db.closed("i").unwrap();
        assert_eq!(db.closing().unwrap(), []);
        // Its node opened it once more.
        db.close_later("i", "home").unwrap();
        db.close_later("i", "home").unwrap();
        assert_eq!(db.closing().unwrap(), gone);
    }

    #[test]
    fn an_instance_goes_once_it_has_been_empty_for_long_enough() {
        let mut db = empty();
        let [anna, ben] = ids(&mut db);
        for (id, node) in [("i", "home"), ("j", "home"), ("k", "away")] {
            db.add_instance((&anna, id), node, None, 0).unwrap();
        }
        let left = |db: &Db| {
            db.instances(&anna)
                .unwrap()
                .into_iter()
                .map(|i| i.id)
                .collect::<Vec<_>>()
        };
        let home = |db: &mut Db, busy: &[&str], now| {
            let busy = busy.iter().map(|&id| id.to_owned()).collect();
            db.close_empty("home", &busy, 10, now).unwrap()
        };
        // It counts from when the node said so first, not from the opening.
        assert_eq!(home(&mut db, &["j"], 50), 0);
        assert_eq!(home(&mut db, &["j"], 59), 0);
        // Somebody came and went.
        assert_eq!(home(&mut db, &["i", "j"], 60), 0);
        assert_eq!(home(&mut db, &[], 61), 0);
        // Somebody has a token and may be on the way; a stranger has none.
        assert!(matches!(db.joining(&ben, "j"), Err(Error::NotFound)));
        db.joining(&anna, "i").unwrap();
        assert_eq!(home(&mut db, &[], 71), 1);
        assert_eq!(left(&db), ["i", "k"]);
        assert_eq!(db.closing().unwrap(), [("j".into(), "home".into())]);
        assert!(matches!(db.joining(&anna, "j"), Err(Error::NotFound)));
        // The node did not answer for a while: who knows who was there?
        db.unwatched("home").unwrap();
        assert_eq!(home(&mut db, &[], 90), 0);
        assert_eq!(home(&mut db, &[], 99), 0);
        assert_eq!(home(&mut db, &[], 100), 1);
        assert_eq!(left(&db), ["k"], "of the other node nothing was heard");
    }

    #[test]
    fn instances_and_links_are_limited() {
        let mut db = empty();
        let [anna, ben] = ids(&mut db);
        for i in 0..INSTANCES {
            db.add_instance((&anna, &i.to_string()), "home", None, 0).unwrap();
        }
        assert!(matches!(
            db.add_instance((&anna, "x"), "home", None, 0),
            Err(Error::TooMany)
        ));
        db.add_instance((&ben, "x"), "home", None, 0).unwrap();
        db.forget_instance("0").unwrap();
        db.add_instance((&anna, "y"), "home", None, 0).unwrap();

        for _ in 0..LINKS {
            db.link(&anna, "y", 1, 10, 0).unwrap();
        }
        assert!(matches!(db.link(&anna, "y", 1, 10, 9), Err(Error::TooMany)));
        db.link(&anna, "1", 1, 10, 9).unwrap();
        db.link(&anna, "y", 1, 10, 10).unwrap();
    }
}
