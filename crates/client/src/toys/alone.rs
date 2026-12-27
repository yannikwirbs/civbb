//! The toy box without a node (ADRs 0222, 0225): one player's things, by the rules that a node has for its own, as far as they matter alone.

use civbb_protocol::PlayerId;
use civbb_protocol::thing::{Item, Request, Spot, Thing, ThingId};

use crate::net::things::Things;

/// Who is alone.
const ME: PlayerId = PlayerId(0);

/// The things, and the number of the next.
#[derive(Debug)]
pub struct Alone {
    /// As a node would tell them.
    pub things: Things,
    next: u16,
}

impl Alone {
    /// An empty one, that has `items`.
    pub fn new(items: Vec<Item>) -> Alone {
        let mut things = Things {
            you: Some(ME),
            settled: true,
            ..Things::default()
        };
        things.offer(true, items);
        Alone { things, next: 0 }
    }

    /// Does it, if a node would.
    pub fn ask(&mut self, request: Request) {
        let things = &mut self.things;
        match request {
            Request::Spawn { item, place } => {
                if things.full() || usize::from(item) >= things.items.len() {
                    return;
                }
                while things.all.contains_key(&ThingId(self.next)) {
                    self.next = self.next.wrapping_add(1);
                }
                things.put([Thing {
                    id: ThingId(self.next),
                    item,
                    owner: ME,
                    spot: Spot::Lying(place),
                }]);
                self.next = self.next.wrapping_add(1);
            }
            Request::Take { thing, grip } => {
                if things.held(ME, grip.hand).is_some_and(|t| t != thing) {
                    return;
                }
                if let Some(t) = things.all.get_mut(&thing) {
                    t.spot = Spot::Held {
                        by: ME,
                        grip,
                        waits: None,
                    };
                }
            }
            Request::PutDown { thing, place } => {
                if let Some(t) = things.all.get_mut(&thing)
                    && !matches!(t.spot, Spot::Lying(_))
                {
                    t.spot = Spot::Lying(place);
                }
            }
            Request::PutAway { thing } => _ = things.all.remove(&thing),
            Request::Clear => things.all.clear(),
            Request::Wear { thing, part, adjust } => {
                if things.worn(ME, part).is_some_and(|t| t != thing) {
                    return;
                }
                if let Some(t) = things.all.get_mut(&thing)
                    && !matches!(t.spot, Spot::Lying(_))
                {
                    t.spot = Spot::Worn { by: ME, part, adjust };
                }
            }
            // Nobody else is there to ask or to dress.
            Request::AskToDress { .. } | Request::MayDress { .. } | Request::Dress { .. } => {}
        }
    }
}
