//! Packages and who has them (ADR 0210). The files themselves are `crate::packages`'s.

use std::collections::HashSet;

use civbb_format::FORMAT_VERSION;
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::Value;

use super::{Db, exists};
use crate::error::Error;

/// A package, as an account that has it sees it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Package {
    /// Its content id.
    pub id: String,
    /// The avatar's name.
    pub name: String,
    /// What it was compiled for: `desktop` or `quest`.
    pub platform: String,
    /// The size of its file.
    pub bytes: i64,
    /// What the hub counted.
    pub cost: Value,
    /// When the account uploaded it.
    pub created: i64,
    /// Of another format version than this hub's: no client reads it, and it takes no room (ADR 0269).
    pub outdated: bool,
}

/// What an account may keep.
#[derive(Clone, Copy, Debug)]
pub struct Quota {
    /// Packages.
    pub packages: u32,
    /// Bytes of all of them.
    pub bytes: u64,
}

/// Whether `account` may have another package of `bytes`.
fn room(db: &Connection, account: &str, bytes: u64, quota: Quota) -> Result<(), Error> {
    let sql = "SELECT COUNT(*), COALESCE(SUM(p.bytes), 0) FROM package_owners o JOIN packages p ON p.id = o.package
        WHERE o.account = ?1 AND p.format = ?2";
    let row = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?));
    let (packages, taken): (u32, i64) = db.query_row(sql, params![account, FORMAT_VERSION], row)?;
    let fits = (taken as u64).saturating_add(bytes) <= quota.bytes;
    (packages < quota.packages && fits).then_some(()).ok_or(Error::Full)
}

impl Db {
    /// [`room`], to refuse an upload before it is sent.
    pub fn package_room(&self, account: &str, bytes: u64, quota: Quota) -> Result<(), Error> {
        room(&self.0, account, bytes, quota)
    }

    /// Stores that `account` has `package`. `place` puts the file where it belongs; if it cannot, nothing is stored.
    pub fn add_package(
        &mut self,
        account: &str,
        package: &Package,
        quota: Quota,
        place: impl FnOnce() -> Result<(), Error>,
    ) -> Result<(), Error> {
        let p = package;
        let tx = self.write()?;
        let has = "SELECT 1 FROM package_owners WHERE package = ?1 AND account = ?2";
        if !exists(&tx, has, params![p.id, account])? {
            room(&tx, account, p.bytes as u64, quota)?;
        }
        // The checker lets no other version pass.
        let sql = "INSERT INTO packages (id, name, platform, bytes, cost, format) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT DO NOTHING";
        let cost = p.cost.to_string();
        tx.execute(sql, params![p.id, p.name, p.platform, p.bytes, cost, FORMAT_VERSION])?;
        let sql = "INSERT INTO package_owners (package, account, created) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING";
        tx.execute(sql, params![p.id, account, p.created])?;
        place()?;
        Ok(tx.commit()?)
    }

    /// The packages `account` has, newest first.
    pub fn packages(&self, account: &str) -> Result<Vec<Package>, Error> {
        let sql = "SELECT p.id, p.name, p.platform, p.bytes, p.cost, o.created, p.format FROM package_owners o
            JOIN packages p ON p.id = o.package WHERE o.account = ?1 ORDER BY o.created DESC, p.name, p.id";
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([account], |r| {
            Ok(Package {
                id: r.get(0)?,
                name: r.get(1)?,
                platform: r.get(2)?,
                bytes: r.get(3)?,
                cost: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                created: r.get(5)?,
                outdated: r.get::<_, Option<u32>>(6)? != Some(FORMAT_VERSION),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Takes the package `id` from `account`.
    pub fn remove_package(&self, account: &str, id: &str) -> Result<(), Error> {
        let sql = "DELETE FROM package_owners WHERE package = ?1 AND account = ?2";
        match self.0.execute(sql, [id, account])? {
            0 => Err(Error::NotFound),
            _ => Ok(()),
        }
    }

    /// The packages whose format version is not noted yet.
    pub fn unversioned(&self) -> Result<Vec<String>, Error> {
        let mut query = self.0.prepare("SELECT id FROM packages WHERE format IS NULL")?;
        let rows = query.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Notes the format version of the package `id`; 0 for a file that says none.
    pub fn set_version(&self, id: &str, version: u32) -> Result<(), Error> {
        let sql = "UPDATE packages SET format = ?2 WHERE id = ?1";
        self.0.execute(sql, params![id, version])?;
        Ok(())
    }

    /// Forgets the packages that nobody has any more; the ids of those that are left.
    pub fn owned_packages(&self) -> Result<HashSet<String>, Error> {
        let sql =
            "DELETE FROM packages WHERE NOT EXISTS (SELECT 1 FROM package_owners o WHERE o.package = packages.id)";
        self.0.execute(sql, [])?;
        let mut query = self.0.prepare("SELECT id FROM packages")?;
        let rows = query.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{accounts, empty};
    use super::*;

    const QUOTA: Quota = Quota {
        packages: 2,
        bytes: 100,
    };

    fn package(id: &str, bytes: i64) -> Package {
        Package {
            id: id.into(),
            name: "Avatar".into(),
            platform: "desktop".into(),
            bytes,
            cost: serde_json::json!({ "cpu": 1 }),
            created: 5,
            outdated: false,
        }
    }

    #[test]
    fn an_account_has_so_many_packages_of_so_many_bytes() {
        let mut db = empty();
        let ids: Vec<String> = accounts(&mut db, 2).into_iter().map(|a| a.id).collect();
        let mut add = |who: usize, id, bytes| db.add_package(&ids[who], &package(id, bytes), QUOTA, || Ok(()));
        add(0, "a", 60).unwrap();
        assert!(matches!(add(0, "b", 41), Err(Error::Full)));
        add(0, "b", 40).unwrap();
        add(0, "a", 60).unwrap();
        assert!(matches!(add(0, "c", 0), Err(Error::Full)));
        // Each account's count for itself, also of the same package.
        add(1, "a", 60).unwrap();
        assert_eq!(db.packages(&ids[1]).unwrap(), [package("a", 60)]);
        assert_eq!(db.packages(&ids[0]).unwrap().len(), 2);
        assert!(matches!(db.package_room(&ids[1], 41, QUOTA), Err(Error::Full)));
    }

    #[test]
    fn outdated_packages_take_no_room() {
        let mut db = empty();
        let me = accounts(&mut db, 1).remove(0).id;
        let add = |db: &mut Db, id, bytes| db.add_package(&me, &package(id, bytes), QUOTA, || Ok(()));
        add(&mut db, "a", 60).unwrap();
        add(&mut db, "b", 40).unwrap();
        db.set_version("a", FORMAT_VERSION - 1).unwrap();
        // Neither its bytes nor its place; those of the current one count.
        assert!(matches!(db.package_room(&me, 61, QUOTA), Err(Error::Full)));
        add(&mut db, "c", 60).unwrap();
        assert!(matches!(add(&mut db, "d", 0), Err(Error::Full)));
        let outdated: Vec<_> = db.packages(&me).unwrap().into_iter().filter(|p| p.outdated).collect();
        assert_eq!(outdated.iter().map(|p| &p.id).collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn a_package_stays_while_somebody_has_it() {
        let mut db = empty();
        let ids: Vec<String> = accounts(&mut db, 2).into_iter().map(|a| a.id).collect();
        for who in &ids {
            db.add_package(who, &package("a", 1), QUOTA, || Ok(())).unwrap();
        }
        db.remove_package(&ids[0], "a").unwrap();
        assert!(matches!(db.remove_package(&ids[0], "a"), Err(Error::NotFound)));
        assert_eq!(db.owned_packages().unwrap().len(), 1);
        // An account that goes leaves its packages to nobody (#277).
        db.0.execute("DELETE FROM accounts WHERE id = ?1", [&ids[1]]).unwrap();
        assert_eq!(db.owned_packages().unwrap().len(), 0);
    }

    #[test]
    fn without_its_file_a_package_is_not_stored() {
        let mut db = empty();
        let me = accounts(&mut db, 1).remove(0).id;
        let broken = || Err(Error::Internal("the disk is full".into()));
        assert!(db.add_package(&me, &package("a", 1), QUOTA, broken).is_err());
        assert_eq!(db.packages(&me).unwrap(), []);
        assert_eq!(db.owned_packages().unwrap().len(), 0);
    }
}
