//! What the hub does without being asked: it has nodes close the instances that are gone here (ADR 0215).

use std::convert::Infallible;

use crate::Hub;
use crate::error::Error;
use crate::nodes::number;

impl Hub {
    /// Does it all over and over.
    pub(crate) async fn keep_tidy(&self) -> Infallible {
        loop {
            if let Err(e) = self.close_forgotten().await {
                eprintln!("civbb-hub: tidying: {e}");
            }
            tokio::select! {
                () = tokio::time::sleep(self.tidy) => {}
                () = self.forgotten.notified() => {}
            }
        }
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
                    if let Error::Internal(why) = e {
                        eprintln!("civbb-hub: {why}");
                    }
                    away = Some(name);
                }
            }
        }
        Ok(())
    }
}
