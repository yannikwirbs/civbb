//! What the hub does without being asked: it asks nodes who is where (ADR 0228), closes instances that nobody is in (ADR 0216), and has
//! nodes close those that are gone here (ADR 0215) and remove accounts that are gone or lost a device (ADR 0223), or whom an instance
//! keeps out (ADR 0226), and tells them who is muted (ADR 0233) and whom accounts have blocked (ADR 0245).

use std::convert::Infallible;
use std::time::Instant;

use crate::db::{Removal, Untold};
use crate::error::Error;
use crate::nodes::{Node, number};
use crate::whereabouts::Said;
use crate::{Hub, now};

impl Hub {
    /// Does it all over and over.
    pub(crate) async fn keep_tidy(&self) -> Infallible {
        loop {
            // First what somebody waits for. Who was in an instance that closes hears that, not that the account is removed.
            let done = [
                self.close_forgotten().await,
                self.remove_accounts().await,
                self.tell_mutes().await,
                self.tell_blocks().await,
                self.close_empty().await,
            ];
            for done in done {
                if let Err(e) = done {
                    eprintln!("civbb-hub: tidying: {e}");
                }
            }
            tokio::select! {
                () = tokio::time::sleep(self.tidy) => {}
                () = self.forgotten.notified() => {}
            }
        }
    }

    /// Has nodes remove whom they have to. What a node does not confirm is tried again the next time.
    async fn remove_accounts(&self) -> Result<(), Error> {
        let _one = self.removing.lock().await;
        let removals = self.db(|db| db.removals()).await?;
        // An account that was deleted since the instances were closed has its own among what is to close, and whoever is in one hears
        // that only if it closes first. What deletes an account commits both at once, so reading them again now has every one.
        if !removals.is_empty() {
            self.close_forgotten().await?;
        }
        let mut away = None;
        for removal in removals {
            // One that is no longer in the settings may come back.
            let Some(node) = (self.node(&removal.node)).filter(|_| away.as_ref() != Some(&removal.node)) else {
                continue;
            };
            if let Err(e) = self.remove(node, &removal).await {
                tell(&e);
                away = Some(removal.node);
            }
        }
        Ok(())
    }

    /// Has `node` do at once what of its removals would undo a token given to `account` now: a node lets nobody in by a token from
    /// before it was told to remove them.
    pub(crate) async fn remove_first(&self, node: &Node, account: &str) -> Result<(), Error> {
        let mine = |r: &Removal| r.account == account && r.node == node.name;
        if !self.db(|db| db.removals()).await?.iter().any(mine) {
            return Ok(());
        }
        // Whoever is at it already may be about to tell the node: read again after that.
        let _one = self.removing.lock().await;
        for removal in self.db(|db| db.removals()).await?.iter().filter(|r| mine(r)) {
            self.remove(node, removal).await?;
        }
        Ok(())
    }

    /// Only while `removing` is held.
    async fn remove(&self, node: &Node, removal: &Removal) -> Result<(), Error> {
        let from = removal.instance.as_deref();
        node.remove(&removal.account, from.map(number).transpose()?).await?;
        self.whereabouts.removed(&removal.node, &removal.account, from);
        let done = removal.clone();
        self.db(move |db| db.removed(&done)).await
    }

    /// Tells nodes who is muted, where that has changed. What a node does not confirm is tried again the next time. By opening the
    /// instance, or one that a request is just having opened could miss it.
    async fn tell_mutes(&self) -> Result<(), Error> {
        let mut away = None;
        for Untold {
            id,
            node: name,
            max_players,
            mutes,
        } in self.db(|db| db.untold_mutes()).await?
        {
            // One that is no longer in the settings may come back.
            let Some(node) = self.node(&name).filter(|_| away.as_ref() != Some(&name)) else {
                continue;
            };
            match node.open(&self.join_key, number(&id)?, max_players, &mutes).await {
                Ok(_) => self.db(move |db| db.told_mutes(&id, mutes.changes)).await?,
                // Then it isn't open there, and nobody in it.
                Err(Error::NodeFull) => {}
                Err(e) => {
                    tell(&e);
                    away = Some(name);
                }
            }
        }
        Ok(())
    }

    /// Tells nodes whom accounts have blocked, where that has changed. What a node does not confirm is tried again the next time.
    async fn tell_blocks(&self) -> Result<(), Error> {
        let mut away = None;
        for (account, name, blocks) in self.db(|db| db.untold_blocks()).await? {
            // One that is no longer in the settings may come back.
            let Some(node) = self.node(&name).filter(|_| away.as_ref() != Some(&name)) else {
                continue;
            };
            match node.block(&account, &blocks).await {
                Ok(()) => {
                    self.db(move |db| db.told_blocks(&account, &name, blocks.changes))
                        .await?
                }
                Err(e) => {
                    tell(&e);
                    away = Some(name);
                }
            }
        }
        Ok(())
    }

    /// Asks each node who is there, and forgets the instances where nobody has been for a while. An instance on a node that does not
    /// answer is not empty: nobody knows.
    async fn close_empty(&self) -> Result<(), Error> {
        for node in &self.nodes {
            let asked = Instant::now();
            let (busy, said) = match node.inside().await.inspect_err(tell) {
                Ok(inside) => (Some(inside.busy), inside.who.map_or(Said::Numbers, Said::Who)),
                Err(_) => (None, Said::Nothing),
            };
            self.whereabouts.heard(&node.name, said, asked);
            let (name, most) = (node.name.clone(), self.empty.as_secs() as i64);
            let closed = self
                .db(move |db| match busy {
                    Some(busy) => db.close_empty(&name, &busy, most, now()),
                    None => db.unwatched(&name).map(|()| 0),
                })
                .await?;
            if closed > 0 {
                self.forgotten.notify_one();
                eprintln!("civbb-hub: closed {closed} empty instances on node {:?}", node.name);
            }
        }
        Ok(())
    }

    /// Closes what is gone here on its node. What a node does not confirm is tried again the next time.
    async fn close_forgotten(&self) -> Result<(), Error> {
        let mut away = None;
        for (id, name) in self.db(|db| db.closing()).await? {
            // One that is no longer in the settings may come back.
            let Some(node) = self.node(&name).filter(|_| away.as_ref() != Some(&name)) else {
                continue;
            };
            match node.close(number(&id)?).await {
                Ok(()) => self.db(move |db| db.closed(&id)).await?,
                Err(e) => {
                    tell(&e);
                    away = Some(name);
                }
            }
        }
        Ok(())
    }
}

/// Logs what a node's answer was wrong about; that it is away is logged already.
fn tell(e: &Error) {
    if let Error::Internal(why) = e {
        eprintln!("civbb-hub: {why}");
    }
}
