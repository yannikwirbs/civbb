//! Whom an account has blocked, and which nodes don't know it yet (ADR 0245).

use rusqlite::{Connection, params};

use super::{Account, Db, Listed, account, exists, moderators, pair};
use crate::error::Error;

/// Accounts that one account has blocked.
const BLOCKS: u32 = 1_000;

/// Whether either of the two has blocked the other.
pub fn between(db: &Connection, one: &str, other: &str) -> Result<bool, Error> {
    Ok(has(db, one, other)? || has(db, other, one)?)
}

/// Whether `who` has blocked `other`.
pub fn has(db: &Connection, who: &str, other: &str) -> Result<bool, Error> {
    let sql = "SELECT 1 FROM blocks WHERE account = ?1 AND blocked = ?2";
    exists(db, sql, [who, other])
}

/// The list of `me` is another one now: every node with instances has to hear it.
fn changed(db: &Connection, me: &str) -> Result<(), Error> {
    db.execute(
        "UPDATE accounts SET blocks_changed = blocks_changed + 1 WHERE id = ?1",
        [me],
    )?;
    let sql = "INSERT INTO untold_blocks (account, node) SELECT DISTINCT ?1, node FROM instances WHERE true
        ON CONFLICT DO NOTHING";
    db.execute(sql, [me])?;
    Ok(())
}

impl Db {
    /// `me` blocks `other`, until [`Db::unblock`]: nothing is between the two any more, and the other one leaves every instance of
    /// `me`.
    pub fn block(&mut self, me: &str, other: &str, now: i64) -> Result<(), Error> {
        let tx = self.write()?;
        if other == me {
            return Err(Error::Yourself);
        }
        if !exists(&tx, "SELECT 1 FROM accounts WHERE id = ?1", [other])? {
            return Err(Error::NotFound);
        }
        let sql = "SELECT COUNT(*) FROM blocks WHERE account = ?1 AND blocked <> ?2";
        if tx.query_row(sql, [me, other], |r| r.get::<_, u32>(0))? >= BLOCKS {
            return Err(Error::TooMany);
        }
        let sql = "INSERT INTO blocks (account, blocked, created) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING";
        if tx.execute(sql, params![me, other, now])? == 1 {
            let (low, high) = pair(me, other);
            tx.execute("DELETE FROM friendships WHERE low = ?1 AND high = ?2", [low, high])?;
            moderators::part(&tx, me, other)?;
            let sql =
                "DELETE FROM guests WHERE account = ?1 AND instance IN (SELECT id FROM instances WHERE owner = ?2)";
            tx.execute(sql, [me, other])?;
            tx.execute(sql, [other, me])?;
            let sql =
                "INSERT INTO removals (account, node, instance) SELECT ?1, node, id FROM instances WHERE owner = ?2
                ON CONFLICT (account, node, instance) DO UPDATE SET times = removals.times + 1";
            tx.execute(sql, [other, me])?;
            changed(&tx, me)?;
        }
        Ok(tx.commit()?)
    }

    /// `me` blocks `other` no more. Nothing that the block ended comes back.
    pub fn unblock(&mut self, me: &str, other: &str) -> Result<(), Error> {
        let tx = self.write()?;
        if tx.execute("DELETE FROM blocks WHERE account = ?1 AND blocked = ?2", [me, other])? == 0 {
            return Err(Error::NotFound);
        }
        changed(&tx, me)?;
        Ok(tx.commit()?)
    }

    /// Whom `me` has blocked, by name.
    pub fn blocked(&self, me: &str) -> Result<Vec<Account>, Error> {
        let sql = "SELECT a.id, a.name FROM blocks b JOIN accounts a ON a.id = b.blocked WHERE b.account = ?1 ORDER BY a.name_key";
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([me], account)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The same as a node is told it.
    pub fn blocks(&self, id: &str) -> Result<Listed, Error> {
        let changes = (self.0).query_row("SELECT blocks_changed FROM accounts WHERE id = ?1", [id], |r| r.get(0))?;
        let mut query = self
            .0
            .prepare("SELECT blocked FROM blocks WHERE account = ?1 ORDER BY blocked")?;
        let accounts = query.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(Listed { changes, accounts })
    }

    /// The accounts whose list a node may not know: each with the node's name and the list.
    pub fn untold_blocks(&self) -> Result<Vec<(String, String, Listed)>, Error> {
        let sql = "SELECT account, node FROM untold_blocks ORDER BY node, account";
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.map(|row| {
            let (id, node): (String, String) = row?;
            let blocks = self.blocks(&id)?;
            Ok((id, node, blocks))
        })
        .collect()
    }

    /// The node knows the list of `account` as of this count of [`Listed::changes`].
    pub fn told_blocks(&self, account: &str, node: &str, changes: i64) -> Result<(), Error> {
        let sql = "DELETE FROM untold_blocks WHERE account = ?1 AND node = ?2
            AND (SELECT blocks_changed FROM accounts WHERE id = ?1) = ?3";
        self.0.execute(sql, params![account, node, changes])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::State;
    use super::super::instances::{Kind, Role};
    use super::super::tests::{accounts, empty};
    use super::*;

    fn four(db: &mut Db) -> [Account; 4] {
        accounts(db, 4).try_into().unwrap()
    }

    fn friends(db: &mut Db, asker: &Account, other: &Account) {
        db.ask(&asker.id, &other.name, 0).unwrap();
        db.accept(&other.id, &asker.id, 0).unwrap();
    }

    fn open(db: &mut Db, owner: &Account, id: &str, kind: Kind) {
        db.add_instance((&owner.id, id), "home", kind, None, 0).unwrap();
    }

    fn rows(db: &Db, table: &str) -> u32 {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        db.0.query_row(&sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_block_ends_what_was_between_the_two_and_lifting_it_brings_nothing_back() {
        // Either of the two blocks.
        for turned in [false, true] {
            let mut db = empty();
            let [anna, ben, cem, dora] = four(&mut db);
            friends(&mut db, &anna, &ben);
            // Questions, in either direction.
            db.ask(&anna.id, &cem.name, 0).unwrap();
            db.ask(&dora.id, &anna.name, 0).unwrap();
            for (owner, other, id) in [(&anna, &ben, "a"), (&ben, &anna, "b")] {
                open(&mut db, owner, id, Kind::InviteOnly);
                let code = db.link(&owner.id, id, 1, 10, 0).unwrap();
                db.enter(&other.id, &code, 0).unwrap();
                db.name_moderator(&owner.id, id, &other.id, 0).unwrap();
            }
            assert_eq!((rows(&db, "moderators"), rows(&db, "guests")), (2, 2));
            for other in [&ben, &cem, &dora] {
                let (who, whom) = if turned { (other, &anna) } else { (&anna, other) };
                db.block(&who.id, &whom.id, 0).unwrap();
            }
            for table in ["friendships", "moderators", "guests"] {
                assert_eq!(rows(&db, table), 0, "{table}");
            }
            for other in [&ben, &cem, &dora] {
                let (who, whom) = if turned { (other, &anna) } else { (&anna, other) };
                db.unblock(&who.id, &whom.id).unwrap();
            }
            assert!(matches!(db.instance(&ben.id, "a", 0), Err(Error::NotFound)));
            assert!(matches!(db.instance(&anna.id, "b", 0), Err(Error::NotFound)));
            assert_eq!(db.ask(&anna.id, &ben.name, 0).unwrap().state, State::Asked);
        }
    }

    #[test]
    fn neither_joins_the_others_instance() {
        let mut db = empty();
        let [anna, ben, cem, _] = four(&mut db);
        open(&mut db, &anna, "a", Kind::Public);
        open(&mut db, &anna, "a2", Kind::InviteOnly);
        open(&mut db, &ben, "b", Kind::Public);
        open(&mut db, &cem, "c", Kind::Public);
        let code = db.link(&anna.id, "a2", 2, 10, 0).unwrap();
        let his = db.link(&ben.id, "b", 2, 10, 0).unwrap();
        db.enter(&ben.id, &code, 0).unwrap();
        db.block(&anna.id, &ben.id, 0).unwrap();

        for (who, id) in [(&ben, "a"), (&ben, "a2"), (&anna, "b")] {
            assert!(matches!(db.instance(&who.id, id, 0), Err(Error::NotFound)), "{id}");
            assert!(matches!(db.joining(&who.id, id, 0), Err(Error::NotFound)), "{id}");
            assert!(db.instances(&who.id, 0).unwrap().iter().all(|i| i.id != id), "{id}");
        }
        for (who, code) in [(&ben, &code), (&anna, &his)] {
            assert!(matches!(db.enter(&who.id, code, 0), Err(Error::Link)));
        }
        let uses: u32 =
            db.0.query_row("SELECT SUM(uses) FROM instance_links", [], |r| r.get(0))
                .unwrap();
        assert_eq!(uses, 1 + 2);
        // Their own, and a third one's.
        for (who, id) in [(&anna, "a"), (&ben, "b"), (&anna, "c"), (&ben, "c")] {
            db.joining(&who.id, id, 0).unwrap();
        }
        assert_eq!(db.instance(&cem.id, "a", 0).unwrap().role, Role::Visitor);

        // The owner blocked: one removal per instance of the owner. Who blocks an owner throws nobody out.
        let mut removals: Vec<_> = (db.removals().unwrap().into_iter())
            .map(|r| (r.account, r.instance.unwrap()))
            .collect();
        removals.sort();
        assert_eq!(
            removals,
            [(ben.id.clone(), "a".to_owned()), (ben.id.clone(), "a2".to_owned())]
        );
    }

    #[test]
    fn asking_tells_the_blocked_one_nothing() {
        let mut db = empty();
        let [anna, ben, _, _] = four(&mut db);
        db.block(&anna.id, &ben.id, 0).unwrap();
        let asked = db.ask(&ben.id, &anna.name, 0);
        assert!(matches!(asked, Err(Error::NotFound)), "{asked:?}");
        let nobody = db.ask(&ben.id, "nobody", 0);
        assert!(matches!(nobody, Err(Error::NotFound)), "{nobody:?}");
        let asked = db.ask(&anna.id, &ben.name, 0);
        assert!(matches!(asked, Err(Error::Blocked)), "{asked:?}");
        db.block(&ben.id, &anna.id, 0).unwrap();
        for (who, whom) in [(&anna, &ben), (&ben, &anna)] {
            let asked = db.ask(&who.id, &whom.name, 0);
            assert!(matches!(asked, Err(Error::Blocked)), "{asked:?}");
        }
        assert_eq!(rows(&db, "friendships"), 0);
    }

    #[test]
    fn an_account_blocks_so_many_and_a_node_hears_of_every_change() {
        let mut db = empty();
        let [anna, ben, cem, _] = four(&mut db);
        let not_found = |r: Result<(), Error>| assert!(matches!(r, Err(Error::NotFound)), "{r:?}");
        assert!(matches!(db.block(&anna.id, &anna.id, 0), Err(Error::Yourself)));
        not_found(db.block(&anna.id, "nobody", 0));
        not_found(db.unblock(&anna.id, &ben.id));
        assert_eq!(db.blocks(&anna.id).unwrap(), Listed::default());

        // Without instances there is nobody to tell.
        db.block(&anna.id, &cem.id, 0).unwrap();
        assert!(db.untold_blocks().unwrap().is_empty());
        open(&mut db, &ben, "i", Kind::Public);
        open(&mut db, &ben, "j", Kind::Public);
        db.block(&anna.id, &ben.id, 0).unwrap();
        let both = Listed {
            changes: 2,
            accounts: {
                let mut ids = vec![ben.id.clone(), cem.id.clone()];
                ids.sort();
                ids
            },
        };
        assert_eq!(
            db.untold_blocks().unwrap(),
            [(anna.id.clone(), "home".to_owned(), both)]
        );
        assert_eq!(db.blocked(&anna.id).unwrap(), [ben.clone(), cem.clone()]);
        // Changed while the node was being told of an older list.
        db.told_blocks(&anna.id, "home", 1).unwrap();
        assert_eq!(db.untold_blocks().unwrap().len(), 1);
        db.told_blocks(&anna.id, "home", 2).unwrap();
        db.block(&anna.id, &ben.id, 0).unwrap();
        assert_eq!(db.blocks(&anna.id).unwrap().changes, 2);
        assert!(db.untold_blocks().unwrap().is_empty());

        for i in 2..BLOCKS {
            let id = format!("b{i}");
            let sql = "INSERT INTO accounts (id, name, name_key, created) VALUES (?1, ?1, ?1, 0)";
            db.0.execute(sql, [&id]).unwrap();
            db.block(&anna.id, &id, 0).unwrap();
        }
        assert_eq!(db.blocked(&anna.id).unwrap().len(), BLOCKS as usize);
        db.0.execute(
            "INSERT INTO accounts (id, name, name_key, created) VALUES ('m', 'm', 'm', 0)",
            [],
        )
        .unwrap();
        let one_more = db.block(&anna.id, "m", 0);
        assert!(matches!(one_more, Err(Error::TooMany)), "{one_more:?}");
        db.block(&anna.id, &ben.id, 0).unwrap();

        // It ends with either account.
        db.delete_account(&ben.id, 0).unwrap();
        assert_eq!(db.blocked(&anna.id).unwrap().len(), BLOCKS as usize - 1);
        db.delete_account(&anna.id, 0).unwrap();
        assert_eq!((rows(&db, "blocks"), rows(&db, "untold_blocks")), (0, 0));
    }
}
