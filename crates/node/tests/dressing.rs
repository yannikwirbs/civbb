//! Putting things on another player over the network (ADR 0244): nothing lands without its leave, what was let is known again after
//! a lost line, and it ends with a player. The rules themselves are tested in `src/dressing.rs` and `src/things.rs`.

use civbb_protocol::thing::{Adjust, Part, Request, Spot, ThingId};
use civbb_protocol::{ClientControl, PlayerId, ServerControl};

use crate::client::{Client, key};
use crate::seats::{frail, lost, steady};
use crate::things::{GRIP, ask, held, node, place, snapshot, stands, thing};

/// What `c` is told next is how it stands with `who`.
async fn told(c: &mut Client, who: PlayerId, asks: bool, lets: bool, may: bool) {
    c.expect(ServerControl::Dressing { who, asks, lets, may }).await;
}

/// Waits until the node has seen all that `c` asked for: the answer about a thing that isn't there.
async fn seen(c: &mut Client) {
    let none = ThingId(7777);
    ask(c, Request::PutAway { thing: none }).await;
    c.expect(ServerControl::ThingsGone { things: vec![none] }).await;
}

/// Spawns a thing and takes it in the right hand; `c` and `others` are told both.
async fn takes(c: &mut Client, others: &mut [&mut Client]) -> ThingId {
    let (item, place) = (0, place(0.0));
    ask(c, Request::Spawn { item, place }).await;
    let id = thing(c).await.id;
    ask(c, Request::Take { thing: id, grip: GRIP }).await;
    thing(c).await;
    for other in others {
        assert_eq!(thing(other).await.id, id);
        thing(other).await;
    }
    id
}

fn dress(thing: ThingId, who: PlayerId) -> Request {
    let part = Part::Head;
    Request::Dress { thing, who, part }
}

fn worn(by: PlayerId) -> Spot {
    let (part, adjust) = (Part::Head, Adjust::default());
    Spot::Worn { by, part, adjust }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_lands_without_leave() {
    let node = node(1);
    let (mut a, pa) = steady(&node).await;
    snapshot(&mut a, 0, 1).await;
    let (mut b, pb) = steady(&node).await;
    snapshot(&mut b, 1, 1).await;
    stands(&a, 0.0).await;
    stands(&b, 1.0).await;
    let hat = takes(&mut a, &mut [&mut b]).await;

    // Never asked: only A hears of it, and the truth.
    ask(&mut a, dress(hat, pb)).await;
    assert_eq!(thing(&mut a).await.spot, held(pa, None));

    ask(&mut a, Request::AskToDress { who: pb }).await;
    told(&mut a, pb, false, false, false).await;
    told(&mut b, pa, true, false, false).await;
    ask(&mut b, Request::MayDress { who: pa, may: false }).await;
    told(&mut b, pa, false, false, false).await;
    told(&mut a, pb, false, false, false).await;
    // Refused: it lands nowhere, and asking again reaches nobody.
    ask(&mut a, Request::AskToDress { who: pb }).await;
    ask(&mut a, dress(hat, pb)).await;
    assert_eq!(thing(&mut a).await.spot, held(pa, None));

    // The first thing B hears since its refusal is of its own change of mind.
    ask(&mut b, Request::MayDress { who: pa, may: true }).await;
    told(&mut b, pa, false, false, true).await;
    told(&mut a, pb, false, true, false).await;
    // Withdrawn, and A dresses before it has read that.
    ask(&mut b, Request::MayDress { who: pa, may: false }).await;
    told(&mut b, pa, false, false, false).await;
    ask(&mut a, dress(hat, pb)).await;
    told(&mut a, pb, false, false, false).await;
    assert_eq!(thing(&mut a).await.spot, held(pa, None));

    // With leave it lands, and all are told.
    let (mut c, _) = steady(&node).await;
    snapshot(&mut c, 2, 1).await;
    assert_eq!(thing(&mut c).await.spot, held(pa, None));
    for other in [&mut a, &mut b] {
        let m = other.next().await;
        assert!(matches!(m, Some(ServerControl::PlayerJoined { .. })), "{m:?}");
    }
    ask(&mut b, Request::MayDress { who: pa, may: true }).await;
    told(&mut b, pa, false, false, true).await;
    told(&mut a, pb, false, true, false).await;
    ask(&mut a, dress(hat, pb)).await;
    for player in [&mut a, &mut b, &mut c] {
        assert_eq!(thing(player).await.spot, worn(pb));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn leave_survives_a_lost_line_and_ends_with_who_leaves() {
    let node = node(1);
    let (mut a, pa) = steady(&node).await;
    snapshot(&mut a, 0, 1).await;
    let (mut b, pb) = frail(&node, key()).await.enter().await;
    snapshot(&mut b, 1, 1).await;
    // Neither has to have sent a pose yet.
    ask(&mut b, Request::MayDress { who: pa, may: true }).await;
    told(&mut b, pa, false, false, true).await;
    assert!(matches!(a.next().await, Some(ServerControl::PlayerJoined { .. })));
    told(&mut a, pb, false, true, false).await;
    // B asks the other way round, which changes nothing for itself.
    ask(&mut b, Request::AskToDress { who: pa }).await;
    told(&mut b, pa, false, false, true).await;
    told(&mut a, pb, true, true, false).await;

    lost(&b).await;
    let (mut b, again) = frail(&node, b.key).await.enter().await;
    assert_eq!(again, pb);
    snapshot(&mut b, 1, 1).await;
    told(&mut b, pa, false, false, true).await;
    stands(&a, 0.0).await;
    stands(&b, 1.0).await;
    let hat = takes(&mut a, &mut [&mut b]).await;
    ask(&mut a, dress(hat, pb)).await;
    assert_eq!(thing(&mut a).await.spot, worn(pb));
    assert_eq!(thing(&mut b).await.spot, worn(pb));

    // Who leaves takes it all along; the hat is A's and lies where B stood.
    b.send(ClientControl::Leave).await;
    assert!(matches!(thing(&mut a).await.spot, Spot::Lying(_)));
    a.expect(ServerControl::PlayerLeft { player: pb }).await;
    seen(&mut a).await;
}
