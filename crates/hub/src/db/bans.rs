//! What the owner and the moderators of an instance do with those in it: kicks and bans, and the lock (ADRs 0226, 0231).

use rusqlite::{Connection, OptionalExtension, params};

use super::instances::{Instance, ruled, ruled_over};
use super::moderators::dismiss;
use super::{Account, Db, account, exists};
use crate::error::Error;

/// Seconds in which somebody who was kicked gets no token. Without that a client that comes back by itself would undo it.
pub const KICK: i64 = 5 * 60;
/// Accounts that one instance keeps out.
const BANS: u32 = 500;

/// Whether the instance `id` keeps `who` out at `now`: the error says why.
pub fn kept_out(db: &Connection, who: &str, id: &str, now: i64) -> Result<(), Error> {
    let sql = "SELECT until FROM bans WHERE instance = ?1 AND account = ?2 AND (until IS NULL OR until > ?3)";
    let until: Option<Option<i64>> = db.query_row(sql, params![id, who, now], |r| r.get(0)).optional()?;
    match until {
        None => Ok(()),
        Some(None) => Err(Error::Banned),
        Some(Some(until)) => Err(Error::Kicked((until - now) as u64)),
    }
}

impl Db {
    /// `me` has `other` leave the instance `id` and not come back: for good, or for [`KICK`] seconds. A kick doesn't end a ban, and a
    /// moderator who is banned is none any more.
    pub fn keep_out(&mut self, me: &str, id: &str, other: &str, for_good: bool, now: i64) -> Result<(), Error> {
        let tx = self.write()?;
        ruled_over(&tx, me, id, other, now)?;
        if !exists(&tx, "SELECT 1 FROM accounts WHERE id = ?1", [other])? {
            return Err(Error::NotFound);
        }
        tx.execute("DELETE FROM bans WHERE until <= ?1", [now])?;
        let sql = "SELECT COUNT(*) FROM bans WHERE instance = ?1 AND account <> ?2";
        if tx.query_row(sql, [id, other], |r| r.get::<_, u32>(0))? >= BANS {
            return Err(Error::TooMany);
        }
        if for_good {
            dismiss(&tx, other, id)?;
        }
        let until = (!for_good).then_some(now + KICK);
        let sql = "INSERT INTO bans (instance, account, created, until) VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT (instance, account) DO UPDATE SET until = excluded.until WHERE bans.until IS NOT NULL";
        tx.execute(sql, params![id, other, now, until])?;
        let sql = "INSERT INTO removals (account, node, instance) SELECT ?1, node, id FROM instances WHERE id = ?2
            ON CONFLICT (account, node, instance) DO UPDATE SET times = removals.times + 1";
        tx.execute(sql, [other, id])?;
        Ok(tx.commit()?)
    }

    /// The instance `id`, where `me` rules, keeps `other` out no more, whoever banned or kicked.
    pub fn let_back(&mut self, me: &str, id: &str, other: &str, now: i64) -> Result<(), Error> {
        let tx = self.write()?;
        ruled(&tx, me, id, now)?;
        let sql = "DELETE FROM bans WHERE instance = ?1 AND account = ?2 AND (until IS NULL OR until > ?3)";
        if tx.execute(sql, params![id, other, now])? == 0 {
            return Err(Error::NotFound);
        }
        Ok(tx.commit()?)
    }

    /// The accounts among `who` that the instance `id` doesn't keep out, by name, for those who rule there.
    pub fn inside(&self, me: &str, id: &str, who: &[String], now: i64) -> Result<Vec<Account>, Error> {
        ruled(&self.0, me, id, now)?;
        let sql = "SELECT a.id, a.name FROM json_each(?1) j JOIN accounts a ON a.id = j.value
            WHERE NOT EXISTS (SELECT 1 FROM bans b WHERE b.instance = ?2 AND b.account = a.id
                AND (b.until IS NULL OR b.until > ?3))
            ORDER BY a.name_key";
        let mut query = self.0.prepare(sql)?;
        let who = serde_json::Value::from(who).to_string();
        let rows = query.query_map(params![who, id, now], account)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Whom the instance `id` keeps out for good, by name, for those who rule there.
    pub fn banned(&self, me: &str, id: &str, now: i64) -> Result<Vec<Account>, Error> {
        ruled(&self.0, me, id, now)?;
        let sql = "SELECT a.id, a.name FROM bans b JOIN accounts a ON a.id = b.account
            WHERE b.instance = ?1 AND b.until IS NULL ORDER BY a.name_key";
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([id], account)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Whether the instance `id`, where `me` rules, lets in nobody else.
    pub fn lock(&mut self, me: &str, id: &str, locked: bool, now: i64) -> Result<Instance, Error> {
        let tx = self.write()?;
        let instance = ruled(&tx, me, id, now)?;
        tx.execute("UPDATE instances SET locked = ?1 WHERE id = ?2", params![locked, id])?;
        tx.commit()?;
        Ok(Instance { locked, ..instance })
    }
}

#[cfg(test)]
mod tests {
    use super::super::instances::Kind;
    use super::super::tests::{accounts, empty};
    use super::*;

    #[test]
    fn a_kick_lasts_minutes_and_a_ban_until_its_owner_lifts_it() {
        let mut db = empty();
        let [anna, ben, cem] = accounts(&mut db, 3).try_into().unwrap();
        db.add_instance((&anna.id, "i"), "home", Kind::Public, None, 0).unwrap();
        db.add_instance((&anna.id, "j"), "home", Kind::Public, None, 0).unwrap();
        let sees = |db: &Db, now| db.instances(&ben.id, now).unwrap().iter().any(|i| i.id == "i");

        db.keep_out(&anna.id, "i", &ben.id, false, 10).unwrap();
        let why = db.joining(&ben.id, "i", 11);
        assert!(matches!(why, Err(Error::Kicked(s)) if s == KICK as u64 - 1), "{why:?}");
        assert!(!sees(&db, 11));
        db.joining(&ben.id, "j", 11).unwrap();
        db.joining(&cem.id, "i", 11).unwrap();
        assert_eq!(db.banned(&anna.id, "i", 20).unwrap(), []);
        db.joining(&ben.id, "i", 10 + KICK).unwrap();
        assert!(sees(&db, 10 + KICK));
        let over = db.let_back(&anna.id, "i", &ben.id, 10 + KICK);
        assert!(matches!(over, Err(Error::NotFound)), "{over:?}");

        // A kick makes no ban shorter; a ban makes a kick one for good.
        for for_good in [false, true, false] {
            db.keep_out(&anna.id, "i", &ben.id, for_good, 20).unwrap();
        }
        assert!(matches!(db.joining(&ben.id, "i", i64::MAX), Err(Error::Banned)));
        assert_eq!(db.banned(&anna.id, "i", 20).unwrap(), std::slice::from_ref(&ben));
        // A link is none past it, and stays good for others.
        let code = db.link(&anna.id, "i", 1, 100, 20).unwrap();
        assert!(matches!(db.enter(&ben.id, &code, 20), Err(Error::Banned)));
        db.let_back(&anna.id, "i", &ben.id, 20).unwrap();
        db.enter(&ben.id, &code, 20).unwrap();
        db.joining(&ben.id, "i", 20).unwrap();

        // Each was to be told to the node, for this instance only.
        let told = db.removals().unwrap();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].instance.as_deref(), Some("i"));
        db.removed(&told[0]).unwrap();
        db.keep_out(&anna.id, "i", &ben.id, true, 30).unwrap();
        db.forget_instance("i").unwrap();
        assert_eq!(db.removals().unwrap(), [], "with the instance");
    }

    #[test]
    fn only_the_owner_rules_over_others_and_within_limits() {
        let mut db = empty();
        let [anna, ben, cem] = accounts(&mut db, 3).try_into().unwrap();
        db.add_instance((&anna.id, "i"), "home", Kind::Public, None, 0).unwrap();
        let not_found = |r: Result<(), Error>| assert!(matches!(r, Err(Error::NotFound)), "{r:?}");
        not_found(db.keep_out(&ben.id, "i", &cem.id, true, 0));
        not_found(db.keep_out(&ben.id, "i", &anna.id, true, 0));
        not_found(db.keep_out(&anna.id, "none", &ben.id, true, 0));
        not_found(db.keep_out(&anna.id, "i", "nobody", true, 0));
        not_found(db.lock(&ben.id, "i", true, 0).map(|_| ()));
        not_found(db.banned(&ben.id, "i", 20).map(|_| ()));
        let own = db.keep_out(&anna.id, "i", &anna.id, true, 0);
        assert!(matches!(own, Err(Error::Yourself)), "{own:?}");
        db.keep_out(&anna.id, "i", &ben.id, true, 0).unwrap();
        not_found(db.let_back(&ben.id, "i", &ben.id, 0));

        for i in 1..BANS {
            let id = format!("b{i}");
            let sql = "INSERT INTO accounts (id, name, name_key, created) VALUES (?1, ?1, ?1, 0)";
            db.0.execute(sql, [&id]).unwrap();
            db.keep_out(&anna.id, "i", &id, i > 1, 0).unwrap();
        }
        let one_more = db.keep_out(&anna.id, "i", &cem.id, true, KICK - 1);
        assert!(matches!(one_more, Err(Error::TooMany)), "{one_more:?}");
        db.keep_out(&anna.id, "i", &ben.id, true, 0).unwrap();
        // The one kick is over.
        db.keep_out(&anna.id, "i", &cem.id, true, KICK).unwrap();
        // A list has no more of an account than there is.
        db.delete_account(&ben.id, 0).unwrap();
        assert!(!db.banned(&anna.id, "i", 20).unwrap().contains(&ben));
    }

    #[test]
    fn a_locked_instance_lets_in_its_owner() {
        let mut db = empty();
        let [anna, ben] = accounts(&mut db, 2).try_into().unwrap();
        db.add_instance((&anna.id, "i"), "home", Kind::Public, None, 0).unwrap();
        assert!(db.lock(&anna.id, "i", true, 0).unwrap().locked);
        assert!(matches!(db.joining(&ben.id, "i", 0), Err(Error::Locked)));
        assert!(db.instances(&ben.id, 0).unwrap()[0].locked, "who may see it does");
        db.joining(&anna.id, "i", 0).unwrap();
        assert!(!db.lock(&anna.id, "i", false, 0).unwrap().locked);
        db.joining(&ben.id, "i", 0).unwrap();
    }
}
