//! Whom nobody hears in an instance, and what of that its node knows (ADR 0233).

use rusqlite::{Connection, params};

use super::instances::{ruled, ruled_over};
use super::{Account, Db, account, exists};
use crate::error::Error;

/// Accounts that are muted in one instance.
const MUTES: u32 = 500;

/// A list of accounts as a node is told it: those muted in an instance, or those one account has blocked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    /// How often they have changed: a node keeps the newest it was told.
    pub changes: i64,
    /// Their ids.
    pub accounts: Vec<String>,
}

/// An instance whose node doesn't know yet who is muted there now.
#[derive(Debug)]
pub struct Untold {
    /// The instance.
    pub id: String,
    /// The node's name.
    pub node: String,
    /// Players it holds at most, if its owner said so.
    pub max_players: Option<u32>,
    /// Who is muted.
    pub mutes: Listed,
}

fn changed(db: &Connection, id: &str) -> Result<(), Error> {
    db.execute(
        "UPDATE instances SET mutes_changed = mutes_changed + 1 WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

impl Db {
    /// `me` has nobody hear `other` in the instance `id`, there or not, until [`Db::unmute`].
    pub fn mute(&mut self, me: &str, id: &str, other: &str, now: i64) -> Result<(), Error> {
        let tx = self.write()?;
        ruled_over(&tx, me, id, other, now)?;
        if !exists(&tx, "SELECT 1 FROM accounts WHERE id = ?1", [other])? {
            return Err(Error::NotFound);
        }
        let sql = "SELECT COUNT(*) FROM mutes WHERE instance = ?1 AND account <> ?2";
        if tx.query_row(sql, [id, other], |r| r.get::<_, u32>(0))? >= MUTES {
            return Err(Error::TooMany);
        }
        let sql = "INSERT INTO mutes (instance, account, created) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING";
        if tx.execute(sql, params![id, other, now])? == 1 {
            changed(&tx, id)?;
        }
        Ok(tx.commit()?)
    }

    /// Everybody hears `other` again in the instance `id`, whoever muted. Not by itself, nor by one moderator for another: only the owner
    /// mutes them.
    pub fn unmute(&mut self, me: &str, id: &str, other: &str, now: i64) -> Result<(), Error> {
        let tx = self.write()?;
        ruled_over(&tx, me, id, other, now)?;
        if tx.execute("DELETE FROM mutes WHERE instance = ?1 AND account = ?2", [id, other])? == 0 {
            return Err(Error::NotFound);
        }
        changed(&tx, id)?;
        Ok(tx.commit()?)
    }

    /// Who is muted in the instance `id`, by name, for those who rule there.
    pub fn muted(&self, me: &str, id: &str, now: i64) -> Result<Vec<Account>, Error> {
        ruled(&self.0, me, id, now)?;
        let sql = "SELECT a.id, a.name FROM mutes m JOIN accounts a ON a.id = m.account WHERE m.instance = ?1 ORDER BY a.name_key";
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([id], account)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The same for its node.
    pub fn mutes(&self, id: &str) -> Result<Listed, Error> {
        let changes = (self.0).query_row("SELECT mutes_changed FROM instances WHERE id = ?1", [id], |r| r.get(0))?;
        let mut query = self
            .0
            .prepare("SELECT account FROM mutes WHERE instance = ?1 ORDER BY account")?;
        let accounts = query.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(Listed { changes, accounts })
    }

    /// Where that has changed since the node was told.
    pub fn untold_mutes(&self) -> Result<Vec<Untold>, Error> {
        let sql = "SELECT id, node, max_players FROM instances WHERE mutes_told < mutes_changed ORDER BY node, id";
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.map(|row| {
            let (id, node, max_players): (String, _, _) = row?;
            let mutes = self.mutes(&id)?;
            Ok(Untold {
                id,
                node,
                max_players,
                mutes,
            })
        })
        .collect()
    }

    /// The node of the instance `id` knows its mutes up to this count of [`Listed::changes`].
    pub fn told_mutes(&self, id: &str, changes: i64) -> Result<(), Error> {
        let sql = "UPDATE instances SET mutes_told = ?1 WHERE id = ?2 AND mutes_told < ?1";
        self.0.execute(sql, params![changes, id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::instances::Kind;
    use super::super::tests::{accounts, empty};
    use super::*;

    #[test]
    fn a_mute_lasts_until_it_is_lifted_and_its_node_hears_of_every_change() {
        let mut db = empty();
        let [anna, ben, cem] = accounts(&mut db, 3).try_into().unwrap();
        for id in ["i", "j"] {
            db.add_instance((&anna.id, id), "home", Kind::Public, Some(5), 0)
                .unwrap();
        }
        assert!(db.untold_mutes().unwrap().is_empty() && db.mutes("i").unwrap() == Listed::default());
        db.mute(&anna.id, "i", &ben.id, 0).unwrap();
        db.mute(&anna.id, "i", &ben.id, 0).unwrap();
        let untold = db.untold_mutes().unwrap();
        assert_eq!(untold.len(), 1);
        assert_eq!(
            (untold[0].id.as_str(), untold[0].node.as_str(), untold[0].max_players),
            ("i", "home", Some(5))
        );
        assert_eq!(
            untold[0].mutes,
            Listed {
                changes: 1,
                accounts: vec![ben.id.clone()]
            }
        );
        assert_eq!(db.muted(&anna.id, "i", 0).unwrap(), std::slice::from_ref(&ben));

        // One more while the node was being told of the first.
        db.mute(&anna.id, "i", &cem.id, 0).unwrap();
        db.told_mutes("i", 1).unwrap();
        assert_eq!(db.untold_mutes().unwrap()[0].mutes.changes, 2);
        db.told_mutes("i", 2).unwrap();
        db.told_mutes("i", 1).unwrap();
        assert!(db.untold_mutes().unwrap().is_empty());

        // Neither a kick nor its end changes anything.
        db.keep_out(&anna.id, "i", &ben.id, false, 0).unwrap();
        db.let_back(&anna.id, "i", &ben.id, 0).unwrap();
        assert_eq!(db.mutes("i").unwrap().accounts.len(), 2);
        db.unmute(&anna.id, "i", &ben.id, 0).unwrap();
        assert_eq!(
            db.untold_mutes().unwrap()[0].mutes,
            Listed {
                changes: 3,
                accounts: vec![cem.id.clone()]
            }
        );
        let again = db.unmute(&anna.id, "i", &ben.id, 0);
        assert!(matches!(again, Err(Error::NotFound)), "{again:?}");

        // It ends with the account and with the instance.
        db.delete_account(&cem.id, 0).unwrap();
        assert_eq!(db.muted(&anna.id, "i", 0).unwrap(), []);
        db.mute(&anna.id, "i", &ben.id, 0).unwrap();
        db.forget_instance("i").unwrap();
        assert!(db.untold_mutes().unwrap().is_empty());
        let left: u32 = db.0.query_row("SELECT COUNT(*) FROM mutes", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn who_rules_mutes_those_ruled_over_within_a_limit() {
        let mut db = empty();
        let [anna, ben, cem, dora] = accounts(&mut db, 4).try_into().unwrap();
        for (i, friend) in [&ben, &cem].into_iter().enumerate() {
            db.ask(&anna.id, &format!("user{}", i + 1), 0).unwrap();
            db.accept(&friend.id, &anna.id, 0).unwrap();
        }
        db.add_instance((&anna.id, "i"), "home", Kind::Public, None, 0).unwrap();
        let not_found = |r: Result<(), Error>| assert!(matches!(r, Err(Error::NotFound)), "{r:?}");
        not_found(db.mute(&ben.id, "i", &dora.id, 0));
        not_found(db.muted(&ben.id, "i", 0).map(|_| ()));
        not_found(db.mute(&anna.id, "i", "nobody", 0));
        not_found(db.mute(&anna.id, "none", &ben.id, 0));

        db.name_moderator(&anna.id, "i", &ben.id, 0).unwrap();
        db.name_moderator(&anna.id, "i", &cem.id, 0).unwrap();
        db.mute(&ben.id, "i", &dora.id, 0).unwrap();
        db.unmute(&cem.id, "i", &dora.id, 0).unwrap();
        // The owner mutes a moderator, and neither he nor another one lifts it.
        db.mute(&anna.id, "i", &ben.id, 0).unwrap();
        for (who, whom) in [(&cem, &anna), (&cem, &ben)] {
            for r in [db.mute(&who.id, "i", &whom.id, 0), db.unmute(&who.id, "i", &whom.id, 0)] {
                assert!(matches!(r, Err(Error::Protected)), "{r:?}");
            }
        }
        for who in [&anna, &ben] {
            let own = [db.mute(&who.id, "i", &who.id, 0), db.unmute(&who.id, "i", &who.id, 0)];
            assert!(matches!(own, [Err(Error::Yourself), Err(Error::Yourself)]), "{own:?}");
        }

        for i in 1..MUTES {
            let id = format!("b{i}");
            let sql = "INSERT INTO accounts (id, name, name_key, created) VALUES (?1, ?1, ?1, 0)";
            db.0.execute(sql, [&id]).unwrap();
            db.mute(&anna.id, "i", &id, 0).unwrap();
        }
        let one_more = db.mute(&anna.id, "i", &dora.id, 0);
        assert!(matches!(one_more, Err(Error::TooMany)), "{one_more:?}");
        db.mute(&anna.id, "i", &ben.id, 0).unwrap();
    }
}
