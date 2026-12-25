//! What the hub does without being asked: it closes instances that nobody is in (ADR 0216), and has nodes close those that are gone
//! here (ADR 0215).

use std::convert::Infallible;

use crate::error::Error;
use crate::nodes::number;
use crate::{Hub, now};

impl Hub {
    /// Does it all over and over.
    pub(crate) async fn keep_tidy(&self) -> Infallible {
        loop {
            for done in [self.close_empty().await, self.close_forgotten().await] {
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

    /// Asks each node who is there, and forgets the instances where nobody has been for a while. An instance on a node that does not
    /// answer is not empty: nobody knows.
    async fn close_empty(&self) -> Result<(), Error> {
        for node in &self.nodes {
            let busy = node.busy().await.inspect_err(tell).ok();
            let (name, most) = (node.name.clone(), self.empty.as_secs() as i64);
            let closed = self
                .db(move |db| match busy {
                    Some(busy) => db.close_empty(&name, &busy, most, now()),
                    None => db.unwatched(&name).map(|()| 0),
                })
                .await?;
            if closed > 0 {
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
