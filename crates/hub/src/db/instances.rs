//! Instances, who may join one by its type (ADR 0226), the links that invite to them, and the accounts that came by one (ADR 0204).

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::bans::kept_out;
use super::blocks::between;
use super::moderators::moderates;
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

/// Instances that one answer lists.
const LISTED: u32 = 200;

/// Who may join an instance, besides its owner and who came by a link.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Everybody with an account.
    Public,
    /// The owner's friends and theirs.
    FriendsPlus,
    /// The owner's friends.
    FriendsOnly,
    /// Nobody.
    InviteOnly,
}

impl Kind {
    /// As the database and the API have it.
    fn name(self) -> &'static str {
        match self {
            Kind::Public => "public",
            Kind::FriendsPlus => "friends_plus",
            Kind::FriendsOnly => "friends_only",
            Kind::InviteOnly => "invite_only",
        }
    }
}

/// What the asking account may do in an instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Everything: it opened it.
    Owner,
    /// Kick, ban, mute, lock, and take those back; not against the owner or other moderators.
    Moderator,
    /// Join.
    Visitor,
}

/// An instance, as those see it who may join it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Instance {
    /// Its id: its number on the node, as hex.
    pub id: String,
    /// Who opened it.
    pub owner: Account,
    /// The name of the node it is on.
    pub node: String,
    /// Its [`Kind`].
    #[serde(rename = "type")]
    pub kind: String,
    /// Whether it lets in nobody but its owner and moderators.
    pub locked: bool,
    /// What the account that sees it may do.
    pub role: Role,
    /// Players it holds at most, if its owner said so.
    #[serde(skip)]
    pub max_players: Option<u32>,
}

/// Every instance that the account ?1 sees: its own, those it moderates or is a guest of, and those whose type lets it in.
const SEEN: &str = "WITH mine (id) AS (
        SELECT high FROM friendships WHERE low = ?1 AND accepted IS NOT NULL
        UNION ALL SELECT low FROM friendships WHERE high = ?1 AND accepted IS NOT NULL)
    SELECT i.id, i.node, i.max_players, a.id, a.name, i.type, i.locked, i.owner = ?1,
        EXISTS (SELECT 1 FROM moderators m WHERE m.instance = i.id AND m.account = ?1) FROM instances i JOIN accounts a ON a.id = i.owner
    WHERE (i.owner = ?1 OR i.type = 'public'
        OR EXISTS (SELECT 1 FROM moderators m WHERE m.instance = i.id AND m.account = ?1)
        OR EXISTS (SELECT 1 FROM guests g WHERE g.instance = i.id AND g.account = ?1)
        OR (i.type IN ('friends_only', 'friends_plus') AND i.owner IN (SELECT id FROM mine))
        OR (i.type = 'friends_plus' AND (
            EXISTS (SELECT 1 FROM friendships f WHERE f.low = i.owner AND f.accepted IS NOT NULL
                AND f.high IN (SELECT id FROM mine))
            OR EXISTS (SELECT 1 FROM friendships f WHERE f.high = i.owner AND f.accepted IS NOT NULL
                AND f.low IN (SELECT id FROM mine)))))
        AND NOT EXISTS (SELECT 1 FROM blocks b WHERE (b.account = i.owner AND b.blocked = ?1)
            OR (b.account = ?1 AND b.blocked = i.owner))";

fn instance(row: &rusqlite::Row) -> rusqlite::Result<Instance> {
    Ok(Instance {
        id: row.get(0)?,
        node: row.get(1)?,
        max_players: row.get(2)?,
        owner: Account {
            id: row.get(3)?,
            name: row.get(4)?,
        },
        kind: row.get(5)?,
        locked: row.get(6)?,
        role: match (row.get(7)?, row.get(8)?) {
            (true, _) => Role::Owner,
            (false, true) => Role::Moderator,
            (false, false) => Role::Visitor,
        },
    })
}

/// The instance `id`, if `me` sees it.
fn seen(db: &Connection, me: &str, id: &str) -> Result<Option<Instance>, Error> {
    let row = db.query_row(&format!("{SEEN} AND i.id = ?2"), [me, id], instance);
    Ok(row.optional()?)
}

/// The instance `id`, if `me` opened it. To others it does not exist.
pub fn owned(db: &Connection, me: &str, id: &str) -> Result<Instance, Error> {
    seen(db, me, id)?
        .filter(|i| i.role == Role::Owner)
        .ok_or(Error::NotFound)
}

/// The instance `id`, if `me` rules there: as its owner, or as a moderator who isn't kicked out just now. To others it does not exist.
pub fn ruled(db: &Connection, me: &str, id: &str, now: i64) -> Result<Instance, Error> {
    let instance = seen(db, me, id)?
        .filter(|i| i.role != Role::Visitor)
        .ok_or(Error::NotFound)?;
    kept_out(db, me, id, now)?;
    Ok(instance)
}

/// [`ruled`], and `other` is somebody whom `me` rules over there: nobody rules over the owner, and only the owner over moderators.
pub fn ruled_over(db: &Connection, me: &str, id: &str, other: &str, now: i64) -> Result<Instance, Error> {
    let instance = ruled(db, me, id, now)?;
    if other == me {
        return Err(Error::Yourself);
    }
    if other == instance.owner.id || (instance.role != Role::Owner && moderates(db, other, id)?) {
        return Err(Error::Protected);
    }
    Ok(instance)
}

/// Forgets an instance, its links, guests, moderators, bans and mutes, and leaves it to be closed on its node.
fn forget(db: &Connection, id: &str) -> Result<(), Error> {
    db.execute(
        "INSERT INTO closing (id, node) SELECT id, node FROM instances WHERE id = ?1",
        [id],
    )?;
    // It takes everybody with it.
    db.execute("DELETE FROM removals WHERE instance = ?1", [id])?;
    db.execute("DELETE FROM instances WHERE id = ?1", [id])?;
    Ok(())
}

impl Db {
    /// Stores that `owner` has the instance `id` on `node`.
    pub fn add_instance(
        &mut self,
        (owner, id): (&str, &str),
        node: &str,
        kind: Kind,
        max_players: Option<u32>,
        now: i64,
    ) -> Result<(), Error> {
        let tx = self.write()?;
        let sql = "SELECT COUNT(*) FROM instances WHERE owner = ?1";
        if tx.query_row(sql, [owner], |r| r.get::<_, u32>(0))? >= INSTANCES {
            return Err(Error::TooMany);
        }
        let sql = "INSERT INTO instances (id, owner, node, type, max_players, created) VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
        tx.execute(sql, params![id, owner, node, kind.name(), max_players, now])?;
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

    /// The instance `id`, if it lets `me` in now: a token for it may be given.
    pub fn admitted(&self, me: &str, id: &str, now: i64) -> Result<Instance, Error> {
        let instance = self.instance(me, id, now)?;
        if instance.locked && instance.role == Role::Visitor {
            return Err(Error::Locked);
        }
        Ok(instance)
    }

    /// [`Db::admitted`], and `me` is about to join: from now on it is not empty.
    pub fn joining(&self, me: &str, id: &str, now: i64) -> Result<Instance, Error> {
        let instance = self.admitted(me, id, now)?;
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

    /// The instances that `me` may join, locked ones too: first the own ones, then those it is a guest of, those of friends and the
    /// others, each oldest first, [`LISTED`] at most.
    pub fn instances(&self, me: &str, now: i64) -> Result<Vec<Instance>, Error> {
        let mut query = self.0.prepare(&format!(
            "{SEEN} AND NOT EXISTS (SELECT 1 FROM bans b WHERE b.instance = i.id AND b.account = ?1
                AND (b.until IS NULL OR b.until > ?2))
            ORDER BY i.owner = ?1 DESC, EXISTS (SELECT 1 FROM guests g WHERE g.instance = i.id AND g.account = ?1) DESC,
                i.owner IN (SELECT id FROM mine) DESC, i.created, i.id LIMIT {LISTED}"
        ))?;
        let rows = query.query_map(params![me, now], instance)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The instance `id`, if `me` may join it, locked or not. Who is kept out hears why; to others it does not exist.
    pub fn instance(&self, me: &str, id: &str, now: i64) -> Result<Instance, Error> {
        let instance = seen(&self.0, me, id)?.ok_or(Error::NotFound)?;
        kept_out(&self.0, me, id, now)?;
        Ok(instance)
    }

    /// The accounts among `who` that there are, for whoever may join the instance `id`. Not who is inside: the hub knows that only roughly.
    pub fn names(&self, me: &str, id: &str, who: &[String], now: i64) -> Result<Vec<Account>, Error> {
        self.instance(me, id, now)?;
        let mut query = self.0.prepare("SELECT id, name FROM accounts WHERE id = ?1")?;
        let mut found = Vec::with_capacity(who.len());
        for one in who {
            found.extend(query.query_row([one], super::account).optional()?);
        }
        Ok(found)
    }

    /// The instance `id`, if `me` opened it.
    pub fn own_instance(&self, me: &str, id: &str) -> Result<Instance, Error> {
        owned(&self.0, me, id)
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
        let sql = "SELECT i.id, i.owner FROM instance_links l JOIN instances i ON i.id = l.instance
            WHERE l.code_hash = ?1 AND l.expires > ?2";
        let row = tx.query_row(sql, params![hash, now], |r| Ok((r.get(0)?, r.get(1)?)));
        let (id, owner): (String, String) = row.optional()?.ok_or(Error::Link)?;
        // Before a use is taken, and before a ban: to who is blocked the instance does not exist.
        if between(&tx, me, &owner)? {
            return Err(Error::Link);
        }
        kept_out(&tx, me, &id, now)?;
        if seen(&tx, me, &id)?.is_none() {
            let sql = "UPDATE instance_links SET uses = uses - 1 WHERE code_hash = ?1 AND uses > 0";
            if tx.execute(sql, [&hash])? != 1 {
                return Err(Error::Link);
            }
            let sql = "INSERT INTO guests (instance, account, created) VALUES (?1, ?2, ?3)";
            tx.execute(sql, params![id, me, now])?;
        }
        tx.commit()?;
        self.instance(me, &id, now)
    }

    /// `me` is no guest of the instance `id` any more.
    pub fn leave(&self, me: &str, id: &str) -> Result<(), Error> {
        let sql = "DELETE FROM guests WHERE instance = ?1 AND account = ?2";
        match self.0.execute(sql, [id, me])? {
            0 => Err(Error::NotFound),
            _ => Ok(()),
        }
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
        db.add_instance((&anna, "i"), "home", Kind::InviteOnly, Some(5), 0)
            .unwrap();
        assert!(matches!(db.instance(&ben, "i", 0), Err(Error::NotFound)));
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
            db.instances(&ben, 0).unwrap(),
            [db.instance(&ben, "i", 0).unwrap()],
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

        db.leave(&cem, "i").unwrap();
        assert!(db.instances(&cem, 0).unwrap().is_empty());
        for (who, id) in [(&cem, "i"), (&anna, "i"), (&ben, "none")] {
            assert!(matches!(db.leave(who, id), Err(Error::NotFound)), "no guest");
        }
        db.forget_instance("i").unwrap();
        assert!(db.instances(&ben, 0).unwrap().is_empty());
        assert!(matches!(db.enter(&dora, &code, 10), Err(Error::Link)), "gone with it");
    }

    #[test]
    fn the_type_says_who_joins_without_a_link() {
        let mut db = empty();
        let [anna, friend, theirs, stranger, asked, asking, guest] = ids(&mut db);
        let befriend = |db: &mut Db, one: &str, name: &str, other: &str| {
            db.ask(one, name, 0).unwrap();
            db.accept(other, one, 0).unwrap();
        };
        befriend(&mut db, &anna, "user1", &friend);
        befriend(&mut db, &theirs, "user1", &friend);
        // The friend of a friend of a friend is a stranger, and a question makes no friend.
        befriend(&mut db, &stranger, "user2", &theirs);
        db.ask(&anna, "user4", 0).unwrap();
        db.ask(&asking, "user0", 0).unwrap();
        for (kind, may) in [
            (Kind::Public, [true, true, true, true, true, true]),
            (Kind::FriendsPlus, [true, true, true, false, false, false]),
            (Kind::FriendsOnly, [true, true, false, false, false, false]),
            (Kind::InviteOnly, [true, false, false, false, false, false]),
        ] {
            db.add_instance((&anna, "i"), "home", kind, None, 0).unwrap();
            for (who, may) in [&anna, &friend, &theirs, &stranger, &asked, &asking]
                .into_iter()
                .zip(may)
            {
                let joining = db.joining(who, "i", 0);
                match may {
                    true => assert_eq!(joining.unwrap().kind, kind.name()),
                    false => assert!(matches!(joining, Err(Error::NotFound)), "{kind:?}: {joining:?}"),
                }
                let listed = db.instances(who, 0).unwrap();
                assert_eq!(listed.iter().any(|i| i.id == "i"), may, "{kind:?}");
            }
            // A link lets in anybody; only who needs it uses it up.
            let code = db.link(&anna, "i", 1, 10, 0).unwrap();
            db.enter(&friend, &code, 0).unwrap();
            if !matches!(kind, Kind::InviteOnly) {
                db.enter(&guest, &code, 0).unwrap();
                db.joining(&guest, "i", 0).unwrap();
            }
            db.forget_instance("i").unwrap();
            db.closed("i").unwrap();
        }
        // The end of a friendship is one here too.
        db.add_instance((&anna, "i"), "home", Kind::FriendsPlus, None, 0)
            .unwrap();
        db.remove(&friend, &anna).unwrap();
        for who in [&friend, &theirs] {
            assert!(matches!(db.joining(who, "i", 0), Err(Error::NotFound)));
        }
    }

    #[test]
    fn a_list_has_an_end_and_what_is_near_comes_first() {
        let mut db = empty();
        let [anna, ben, cem] = ids(&mut db);
        let add = |db: &Db, id: &str, owner: &str, kind: Kind| {
            let sql = "INSERT INTO instances (id, owner, node, type, created) VALUES (?1, ?2, 'home', ?3, 0)";
            db.0.execute(sql, [id, owner, kind.name()]).unwrap();
        };
        for i in 0..LISTED {
            add(&db, &format!("a{i:03}"), &cem, Kind::Public);
        }
        add(&db, "own", &anna, Kind::InviteOnly);
        add(&db, "friend's", &ben, Kind::FriendsOnly);
        add(&db, "guest's", &cem, Kind::InviteOnly);
        db.ask(&anna, "user1", 0).unwrap();
        db.accept(&ben, &anna, 0).unwrap();
        let code = db.link(&cem, "guest's", 1, 10, 0).unwrap();
        db.enter(&anna, &code, 0).unwrap();
        let all = db.instances(&anna, 0).unwrap();
        let first: Vec<_> = all.iter().take(4).map(|i| i.id.as_str()).collect();
        assert_eq!(first, ["own", "guest's", "friend's", "a000"]);
        assert_eq!(all.len(), LISTED as usize);
    }

    #[test]
    fn only_an_instance_that_is_gone_is_closed_on_its_node() {
        let mut db = empty();
        let [anna] = ids(&mut db);
        db.add_instance((&anna, "i"), "home", Kind::InviteOnly, None, 0)
            .unwrap();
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
            db.add_instance((&anna, id), node, Kind::InviteOnly, None, 0).unwrap();
        }
        let left = |db: &Db| {
            db.instances(&anna, 0)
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
        assert!(matches!(db.joining(&ben, "j", 0), Err(Error::NotFound)));
        db.joining(&anna, "i", 0).unwrap();
        assert_eq!(home(&mut db, &[], 71), 1);
        assert_eq!(left(&db), ["i", "k"]);
        assert_eq!(db.closing().unwrap(), [("j".into(), "home".into())]);
        assert!(matches!(db.joining(&anna, "j", 0), Err(Error::NotFound)));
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
            db.add_instance((&anna, &i.to_string()), "home", Kind::InviteOnly, None, 0)
                .unwrap();
        }
        assert!(matches!(
            db.add_instance((&anna, "x"), "home", Kind::InviteOnly, None, 0),
            Err(Error::TooMany)
        ));
        db.add_instance((&ben, "x"), "home", Kind::InviteOnly, None, 0).unwrap();
        db.forget_instance("0").unwrap();
        db.add_instance((&anna, "y"), "home", Kind::InviteOnly, None, 0)
            .unwrap();

        for _ in 0..LINKS {
            db.link(&anna, "y", 1, 10, 0).unwrap();
        }
        assert!(matches!(db.link(&anna, "y", 1, 10, 9), Err(Error::TooMany)));
        db.link(&anna, "1", 1, 10, 9).unwrap();
        db.link(&anna, "y", 1, 10, 10).unwrap();
    }
}
