//! Whom the owner of an instance names to rule over the others in it (ADR 0231).

use rusqlite::{Connection, params};

use super::instances::{owned, ruled};
use super::{Account, Db, account, exists, pair};
use crate::error::Error;

/// Moderators of one instance.
const MODERATORS: u32 = 20;

/// Whether the owner of the instance `id` named `who`.
pub fn moderates(db: &Connection, who: &str, id: &str) -> Result<bool, Error> {
    let sql = "SELECT 1 FROM moderators WHERE instance = ?1 AND account = ?2";
    exists(db, sql, [id, who])
}

/// `who` moderates the instance `id` no more; whether it did.
pub fn dismiss(db: &Connection, who: &str, id: &str) -> Result<bool, Error> {
    let sql = "DELETE FROM moderators WHERE instance = ?1 AND account = ?2";
    Ok(db.execute(sql, [id, who])? > 0)
}

/// Neither of the two moderates an instance of the other any more: their friendship is over.
pub fn part(db: &Connection, one: &str, other: &str) -> Result<(), Error> {
    let sql = "DELETE FROM moderators WHERE account = ?1 AND instance IN (SELECT id FROM instances WHERE owner = ?2)";
    db.execute(sql, [one, other])?;
    db.execute(sql, [other, one])?;
    Ok(())
}

impl Db {
    /// `other`, a friend of `me`, moderates the own instance `id` from now on, and is kept out of it no more.
    pub fn name_moderator(&mut self, me: &str, id: &str, other: &str, now: i64) -> Result<(), Error> {
        let tx = self.write()?;
        owned(&tx, me, id)?;
        if other == me {
            return Err(Error::Yourself);
        }
        // Before anything else about `other`: a stranger's id gets the answer of one that nobody has.
        let (low, high) = pair(me, other);
        let sql = "SELECT 1 FROM friendships WHERE low = ?1 AND high = ?2 AND accepted IS NOT NULL";
        if !exists(&tx, sql, [low, high])? {
            return Err(Error::NotFound);
        }
        let sql = "SELECT COUNT(*) FROM moderators WHERE instance = ?1 AND account <> ?2";
        if tx.query_row(sql, [id, other], |r| r.get::<_, u32>(0))? >= MODERATORS {
            return Err(Error::TooMany);
        }
        let sql = "INSERT INTO moderators (instance, account, created) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING";
        tx.execute(sql, params![id, other, now])?;
        tx.execute("DELETE FROM bans WHERE instance = ?1 AND account = ?2", [id, other])?;
        Ok(tx.commit()?)
    }

    /// `other` moderates `me`'s own instance `id` no more.
    pub fn remove_moderator(&mut self, me: &str, id: &str, other: &str) -> Result<(), Error> {
        let tx = self.write()?;
        owned(&tx, me, id)?;
        if !dismiss(&tx, other, id)? {
            return Err(Error::NotFound);
        }
        Ok(tx.commit()?)
    }

    /// Who moderates the instance `id`, by name, for those who rule there.
    pub fn moderators(&self, me: &str, id: &str, now: i64) -> Result<Vec<Account>, Error> {
        ruled(&self.0, me, id, now)?;
        let sql = "SELECT a.id, a.name FROM moderators m JOIN accounts a ON a.id = m.account
            WHERE m.instance = ?1 ORDER BY a.name_key";
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([id], account)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::bans::KICK;
    use super::super::instances::{Kind, Role};
    use super::super::tests::{accounts, empty};
    use super::*;

    /// `N` accounts, of which the first is friends with all but the last, and has the invite-only instance "i".
    fn with_friends<const N: usize>() -> (Db, [String; N]) {
        let mut db = empty();
        let all = accounts(&mut db, N);
        for friend in &all[1..N - 1] {
            befriend(&mut db, &all[0], friend);
        }
        db.add_instance((&all[0].id, "i"), "home", Kind::InviteOnly, None, 0)
            .unwrap();
        let ids: Vec<_> = all.into_iter().map(|a| a.id).collect();
        (db, ids.try_into().unwrap())
    }

    fn befriend(db: &mut Db, one: &Account, other: &Account) {
        db.ask(&one.id, &other.name, 0).unwrap();
        db.accept(&other.id, &one.id, 0).unwrap();
    }

    fn not_found<T: std::fmt::Debug>(answer: Result<T, Error>) {
        assert!(matches!(answer, Err(Error::NotFound)), "{answer:?}");
    }

    /// Everything that a moderator may do, tried on `whom`: at its end nobody is kept out.
    fn rules(db: &mut Db, who: &str, whom: &str, now: i64) -> Vec<Result<(), Error>> {
        vec![
            db.keep_out(who, "i", whom, false, now),
            db.keep_out(who, "i", whom, true, now),
            db.banned(who, "i", now).map(|_| ()),
            db.let_back(who, "i", whom, now),
            db.lock(who, "i", true, now).map(|_| ()),
            db.lock(who, "i", false, now).map(|_| ()),
            db.moderators(who, "i", now).map(|_| ()),
        ]
    }

    #[test]
    fn a_moderator_comes_in_and_rules_over_who_is_none() {
        let (mut db, [anna, ben, cem, dora]) = with_friends();
        for answer in rules(&mut db, &ben, &dora, 0) {
            not_found(answer);
        }
        not_found(db.joining(&ben, "i", 0));
        db.name_moderator(&anna, "i", &ben, 0).unwrap();
        db.name_moderator(&anna, "i", &ben, 0).unwrap();
        for who in [&anna, &ben] {
            for answer in rules(&mut db, who, &dora, 0) {
                answer.unwrap();
            }
            let names: Vec<_> = db.moderators(who, "i", 0).unwrap().into_iter().map(|a| a.id).collect();
            assert_eq!(names, std::slice::from_ref(&ben));
        }

        // Named, he may join, locked or not, and everybody hears what they may do.
        db.lock(&ben, "i", true, 0).unwrap();
        assert_eq!(db.joining(&ben, "i", 0).unwrap().role, Role::Moderator);
        assert_eq!(db.instances(&ben, 0).unwrap()[0].role, Role::Moderator);
        assert_eq!(db.instance(&anna, "i", 0).unwrap().role, Role::Owner);
        let code = db.link(&anna, "i", 1, 10, 0).unwrap();
        assert_eq!(db.enter(&cem, &code, 0).unwrap().role, Role::Visitor);
        assert!(matches!(db.joining(&cem, "i", 0), Err(Error::Locked)));
        for answer in rules(&mut db, &cem, &dora, 0) {
            not_found(answer);
        }
        // It is for the one instance.
        db.add_instance((&anna, "j"), "home", Kind::Public, None, 0).unwrap();
        assert_eq!(db.instance(&ben, "j", 0).unwrap().role, Role::Visitor);
        not_found(db.keep_out(&ben, "j", &dora, true, 0));
    }

    #[test]
    fn a_moderator_is_none_against_the_owner_and_other_moderators() {
        let (mut db, [anna, ben, cem, dora, eve]) = with_friends();
        for who in [&ben, &cem] {
            db.name_moderator(&anna, "i", who, 0).unwrap();
        }
        for for_good in [false, true] {
            for whom in [&anna, &cem] {
                let answer = db.keep_out(&ben, "i", whom, for_good, 0);
                assert!(matches!(answer, Err(Error::Protected)), "{answer:?}");
            }
            let own = db.keep_out(&ben, "i", &ben, for_good, 0);
            assert!(matches!(own, Err(Error::Yourself)), "{own:?}");
        }
        assert!(db.removals().unwrap().is_empty());
        // What stays with the owner. Dora is a friend of Ben's too, so that isn't the reason.
        db.ask(&ben, "user3", 0).unwrap();
        db.accept(&dora, &ben, 0).unwrap();
        for whom in [&dora, &eve, &cem, &ben, &anna] {
            not_found(db.name_moderator(&ben, "i", whom, 0));
            not_found(db.remove_moderator(&ben, "i", whom));
        }
        not_found(db.own_instance(&ben, "i"));
        not_found(db.link(&ben, "i", 1, 10, 0));
        assert_eq!(db.moderators(&anna, "i", 0).unwrap().len(), 2);
    }

    #[test]
    fn the_right_ends_at_once() {
        let (mut db, [anna, ben, cem, dora]) = with_friends();
        let gone = |db: &mut Db, whom: &str| {
            for answer in rules(db, &ben, whom, 0) {
                not_found(answer);
            }
            assert_eq!(db.moderators(&anna, "i", 0).unwrap(), []);
        };
        db.name_moderator(&anna, "i", &ben, 0).unwrap();
        db.remove_moderator(&anna, "i", &ben).unwrap();
        not_found(db.remove_moderator(&anna, "i", &ben));
        gone(&mut db, &dora);
        not_found(db.joining(&ben, "i", 0));

        // By a ban, which its end doesn't undo; but naming lets back in.
        db.name_moderator(&anna, "i", &ben, 0).unwrap();
        db.keep_out(&anna, "i", &ben, true, 0).unwrap();
        gone(&mut db, &dora);
        gone(&mut db, &ben);
        db.let_back(&anna, "i", &ben, 0).unwrap();
        gone(&mut db, &dora);
        db.keep_out(&anna, "i", &ben, true, 0).unwrap();
        db.name_moderator(&anna, "i", &ben, 0).unwrap();
        db.joining(&ben, "i", 0).unwrap();

        // By the end of the friendship, whoever ends it; a new one brings nothing back.
        for (who, other, name) in [(&anna, &ben, "user1"), (&ben, &anna, "user0")] {
            db.name_moderator(&anna, "i", &ben, 0).unwrap();
            db.add_instance((&ben, "his"), "home", Kind::Public, None, 0).unwrap();
            db.name_moderator(&ben, "his", &anna, 0).unwrap();
            db.name_moderator(&anna, "i", &cem, 0).unwrap();
            db.remove(who, other).unwrap();
            assert_eq!(db.moderators(&ben, "his", 0).unwrap(), []);
            assert_eq!(db.moderators(&anna, "i", 0).unwrap().len(), 1, "Cem stays");
            db.remove_moderator(&anna, "i", &cem).unwrap();
            db.ask(who, name, 0).unwrap();
            db.accept(other, who, 0).unwrap();
            gone(&mut db, &dora);
            db.forget_instance("his").unwrap();
            db.closed("his").unwrap();
        }

        db.name_moderator(&anna, "i", &ben, 0).unwrap();
        db.delete_account(&ben, 0).unwrap();
        gone(&mut db, &dora);
    }

    #[test]
    fn a_kick_of_the_owners_rests_the_right_while_it_lasts() {
        let (mut db, [anna, ben, dora]) = with_friends();
        db.name_moderator(&anna, "i", &ben, 0).unwrap();
        db.keep_out(&anna, "i", &ben, false, 0).unwrap();
        // Not even his own way back.
        for whom in [&dora, &ben] {
            for answer in rules(&mut db, &ben, whom, KICK - 1) {
                assert!(matches!(answer, Err(Error::Kicked(1))), "{answer:?}");
            }
        }
        for answer in rules(&mut db, &ben, &dora, KICK) {
            answer.unwrap();
        }
    }

    #[test]
    fn only_friends_are_named_and_others_look_like_nobody() {
        let (mut db, [anna, ben, dora, eve]) = with_friends();
        db.remove(&anna, &dora).unwrap();
        db.ask(&anna, "user2", 0).unwrap();
        db.ask(&eve, "user0", 0).unwrap();
        // Until the list is full too.
        for i in 0..MODERATORS {
            for whom in [dora.as_str(), &eve, "nobody", ""] {
                not_found(db.name_moderator(&anna, "i", whom, 0));
                not_found(db.remove_moderator(&anna, "i", whom));
            }
            let id = format!("f{i}");
            let sql = "INSERT INTO accounts (id, name, name_key, created) VALUES (?1, ?1, ?1, 0)";
            db.0.execute(sql, [&id]).unwrap();
            let (low, high) = pair(&anna, &id);
            let sql = "INSERT INTO friendships VALUES (?1, ?2, ?1, 0, 0)";
            db.0.execute(sql, [low, high]).unwrap();
            db.name_moderator(&anna, "i", &id, 0).unwrap();
        }
        for whom in [dora.as_str(), &eve, "nobody"] {
            not_found(db.name_moderator(&anna, "i", whom, 0));
        }
        let own = db.name_moderator(&anna, "i", &anna, 0);
        assert!(matches!(own, Err(Error::Yourself)), "{own:?}");
        let more = db.name_moderator(&anna, "i", &ben, 0);
        assert!(matches!(more, Err(Error::TooMany)), "{more:?}");
        db.name_moderator(&anna, "i", "f0", 0).unwrap();
        db.remove_moderator(&anna, "i", "f0").unwrap();
        db.name_moderator(&anna, "i", &ben, 0).unwrap();
    }
}
