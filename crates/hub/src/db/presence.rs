//! Which friends are online and where, as far as somebody may know it (ADR 0228), and hiding from them.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, params};

use super::instances::Instance;
use super::{Db, Friend, State, friends};
use crate::error::Error;
use crate::whereabouts::Place;

impl Db {
    /// Whether `me` hides from friends.
    pub fn hidden(&self, me: &str) -> Result<bool, Error> {
        let sql = "SELECT hidden FROM accounts WHERE id = ?1";
        let hidden = self.0.query_row(sql, [me], |r| r.get(0)).optional()?;
        // Deleted since its request began.
        hidden.ok_or(Error::Session)
    }

    /// `me` hides from friends, or no more.
    pub fn hide(&self, me: &str, hidden: bool) -> Result<(), Error> {
        let sql = "UPDATE accounts SET hidden = ?1 WHERE id = ?2";
        self.0.execute(sql, params![hidden, me])?;
        Ok(())
    }

    /// Everybody `me` is friends with, has asked, or is asked by, by name; and whether friends are online, by where they are
    /// (`Whereabouts::of`). Names the instance only if `me` may join it, locked or not.
    pub fn friends(&self, me: &str, of: impl Fn(&str) -> Place, now: i64) -> Result<Vec<Friend>, Error> {
        let sql = "SELECT id FROM accounts WHERE hidden = 1 AND id IN (
            SELECT high FROM friendships WHERE low = ?1 UNION ALL SELECT low FROM friendships WHERE high = ?1)";
        let mut query = self.0.prepare(sql)?;
        let hidden: HashSet<String> = query.query_map([me], |r| r.get(0))?.collect::<Result<_, _>>()?;
        // Friends are often in the same one.
        let mut seen: HashMap<String, Option<Instance>> = HashMap::new();
        let mut all = friends(&self.0, me)?;
        for friend in all.iter_mut().filter(|f| f.state == State::Friends) {
            // Who hides is looked up as an account that is never anywhere: nothing tells the two apart, nor does the time it takes.
            let who = match hidden.contains(&friend.account.id) {
                true => "",
                false => &friend.account.id,
            };
            let instances = match of(who) {
                Place::In(instances) => instances,
                Place::Nowhere => {
                    friend.presence = Some("offline");
                    continue;
                }
                Place::Unknown => {
                    friend.presence = Some("unknown");
                    continue;
                }
            };
            friend.presence = Some("online");
            for id in instances {
                if !seen.contains_key(&id) {
                    let instance = match self.instance(me, &id, now) {
                        Ok(instance) => Some(instance),
                        Err(Error::NotFound | Error::Banned | Error::Kicked(_)) => None,
                        Err(e) => return Err(e),
                    };
                    seen.insert(id.clone(), instance);
                }
                friend.instance = seen[&id].clone();
                if friend.instance.is_some() {
                    break;
                }
            }
        }
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Kind;
    use super::super::tests::{accounts, empty};
    use super::*;

    #[test]
    fn a_friend_is_seen_where_one_may_go_and_nowhere_once_hidden() {
        let mut db = empty();
        let [anna, ben, cem, dora] = accounts(&mut db, 4).try_into().unwrap();
        for friend in [&ben, &dora] {
            db.ask(&anna.id, &friend.name, 0).unwrap();
            db.accept(&friend.id, &anna.id, 0).unwrap();
        }
        db.ask(&cem.id, &anna.name, 0).unwrap();
        for (id, kind) in [("private", Kind::InviteOnly), ("open", Kind::Public)] {
            db.add_instance((&cem.id, id), "home", kind, None, 0).unwrap();
        }
        let seen = |db: &Db, places: &[&str]| {
            let of = |who: &str| match who {
                "" => Place::Nowhere,
                who if who == dora.id => Place::Unknown,
                _ => Place::In(places.iter().map(|&p| p.into()).collect()),
            };
            let all = db.friends(&anna.id, of, 1).unwrap().into_iter();
            all.map(|f| (f.presence, f.instance.map(|i| i.id))).collect::<Vec<_>>()
        };
        let dora_is = (Some("unknown"), None);
        // Cem only asked.
        let with = |ben| [ben, (None, None), dora_is.clone()];
        let open = with((Some("online"), Some("open".into())));
        let hides = with((Some("offline"), None));
        assert_eq!(seen(&db, &["private", "gone"]), with((Some("online"), None)));
        assert_eq!(seen(&db, &["private", "open"]), open);
        // Where Anna doesn't get in, the answer is that of any instance she doesn't know of.
        db.keep_out(&cem.id, "open", &anna.id, false, 1).unwrap();
        assert_eq!(seen(&db, &["open"]), with((Some("online"), None)));
        db.let_back(&cem.id, "open", &anna.id, 1).unwrap();
        db.lock(&cem.id, "open", true, 1).unwrap();
        assert_eq!(seen(&db, &["open"]), open, "a locked one is told as one");

        db.hide(&ben.id, true).unwrap();
        assert!(db.hidden(&ben.id).unwrap() && !db.hidden(&anna.id).unwrap());
        assert_eq!(seen(&db, &["open"]), hides);
        db.hide(&ben.id, false).unwrap();
        assert_eq!(seen(&db, &["open"]), open);
        db.remove(&ben.id, &anna.id).unwrap();
        assert_eq!(seen(&db, &["open"]).len(), 2);
    }
}
