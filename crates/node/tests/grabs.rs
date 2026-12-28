//! Hands on avatars' bones over the network (ADR 0266): who is told of a hold, what is refused, and when one ends by itself. The
//! table's rules are tested in `src/grabs.rs`, what blocks do to holds in `apart.rs`.

use civbb_protocol::grab::{Hold, Request};
use civbb_protocol::thing::Hand;
use civbb_protocol::{AvatarId, ClientControl, PlayerId, ServerControl};

use crate::client::{Client, key};
use crate::seats::{frail, lost, steady};
use crate::things::{node, stands};

pub fn bone(on: PlayerId, chain: u16) -> Hold {
    Hold { on, chain, bone: 1 }
}

pub async fn ask(c: &mut Client, request: Request) {
    c.send(ClientControl::Grab { request }).await;
}

pub async fn grab(c: &mut Client, hand: Hand, hold: Hold) {
    ask(c, Request::Grab { hand, hold }).await;
}

pub fn grabbed(by: PlayerId, hand: Hand, hold: Hold) -> ServerControl {
    ServerControl::Grabbed { by, hand, hold }
}

pub fn let_go(by: PlayerId, hand: Hand, pose: bool) -> ServerControl {
    ServerControl::LetGo { by, hand, pose }
}

pub async fn all_told(all: &mut [&mut Client], m: ServerControl) {
    for c in all {
        c.expect(m.clone()).await;
    }
}

/// Nothing is queued for `c`: the next it is told answers its ping. What the instance queued for it before it answered somebody
/// else is ahead of that.
pub async fn quiet(c: &mut Client) {
    c.send(ClientControl::Ping { time: 0 }).await;
    let m = c.next().await;
    assert!(matches!(m, Some(ServerControl::Pong { .. })), "{m:?}");
}

/// Reads that `count` players are here.
pub async fn here(c: &mut Client, count: usize) {
    for _ in 0..count {
        let m = c.next().await;
        assert!(matches!(m, Some(ServerControl::PlayerJoined { .. })), "{m:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hold_is_told_to_all_and_to_who_comes_later() {
    let node = node(0);
    let (mut a, pa) = steady(&node).await;
    let (mut b, pb) = steady(&node).await;
    let (mut c, _) = steady(&node).await;
    here(&mut a, 2).await;
    here(&mut b, 2).await;
    here(&mut c, 2).await;
    stands(&a, 0.0).await;
    stands(&b, 1.0).await;

    let hold = bone(pb, 2);
    grab(&mut a, Hand::Left, hold).await;
    all_told(&mut [&mut a, &mut b, &mut c], grabbed(pa, Hand::Left, hold)).await;

    let (mut late, _) = steady(&node).await;
    here(&mut late, 3).await;
    late.expect(grabbed(pa, Hand::Left, hold)).await;
    for other in [&mut a, &mut b, &mut c] {
        here(other, 1).await;
    }

    let pose = true;
    ask(&mut a, Request::LetGo { hand: Hand::Left, pose }).await;
    all_told(&mut [&mut a, &mut b, &mut c, &mut late], let_go(pa, Hand::Left, true)).await;
    // A hand that holds nothing has nothing to let go of.
    ask(&mut a, Request::LetGo { hand: Hand::Left, pose }).await;
    grab(&mut a, Hand::Right, hold).await;
    all_told(&mut [&mut a, &mut b], grabbed(pa, Hand::Right, hold)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_held_is_refused_to_who_asked() {
    let node = node(0);
    let (mut a, pa) = steady(&node).await;
    let (mut b, pb) = steady(&node).await;
    here(&mut a, 1).await;
    here(&mut b, 1).await;
    let no = |hand| let_go(pa, hand, false);

    // Before A has sent a pose, and before B has.
    grab(&mut a, Hand::Left, bone(pa, 0)).await;
    a.expect(no(Hand::Left)).await;
    stands(&a, 0.0).await;
    grab(&mut a, Hand::Left, bone(pb, 0)).await;
    a.expect(no(Hand::Left)).await;
    stands(&b, 100.0).await;
    for hold in [bone(pb, 0), bone(PlayerId(999), 0)] {
        grab(&mut a, Hand::Left, hold).await;
        a.expect(no(Hand::Left)).await;
    }
    quiet(&mut b).await;

    // One's own avatar.
    grab(&mut a, Hand::Left, bone(pa, 0)).await;
    all_told(&mut [&mut a, &mut b], grabbed(pa, Hand::Left, bone(pa, 0))).await;
    // Its chain is that hand's: the other is refused.
    grab(&mut a, Hand::Right, bone(pa, 0)).await;
    a.expect(no(Hand::Right)).await;
    quiet(&mut b).await;
    grab(&mut b, Hand::Left, bone(pb, 0)).await;
    all_told(&mut [&mut a, &mut b], grabbed(pb, Hand::Left, bone(pb, 0))).await;
    // A refused grab opens the hand: all who saw what it held are told.
    grab(&mut a, Hand::Left, bone(pb, 1)).await;
    all_told(&mut [&mut a, &mut b], no(Hand::Left)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hold_ends_by_shaking_off_a_new_avatar_and_a_leave() {
    let node = node(0);
    let (mut a, pa) = steady(&node).await;
    let (mut b, pb) = steady(&node).await;
    let (mut c, _) = steady(&node).await;
    here(&mut a, 2).await;
    here(&mut b, 2).await;
    here(&mut c, 2).await;
    stands(&a, 0.0).await;
    stands(&b, 1.0).await;
    stands(&c, 2.0).await;
    let avatar = AvatarId([7; 32]);
    b.send(ClientControl::Avatar { avatar }).await;
    all_told(&mut [&mut a, &mut c], ServerControl::Avatar { player: pb, avatar }).await;
    let hold = bone(pb, 0);
    let hand = Hand::Left;
    let held = grabbed(pa, hand, hold);

    grab(&mut a, hand, hold).await;
    all_told(&mut [&mut a, &mut b, &mut c], held.clone()).await;
    // Not for another to shake off.
    ask(&mut c, Request::ShakeOff { by: pa, hand }).await;
    quiet(&mut a).await;
    ask(&mut b, Request::ShakeOff { by: pa, hand }).await;
    all_told(&mut [&mut a, &mut b, &mut c], let_go(pa, hand, false)).await;

    grab(&mut a, hand, hold).await;
    all_told(&mut [&mut a, &mut b, &mut c], held.clone()).await;
    // The same again is no change.
    b.send(ClientControl::Avatar { avatar }).await;
    let avatar = AvatarId([8; 32]);
    b.send(ClientControl::Avatar { avatar }).await;
    all_told(&mut [&mut a, &mut b, &mut c], let_go(pa, hand, false)).await;
    all_told(&mut [&mut a, &mut c], ServerControl::Avatar { player: pb, avatar }).await;

    grab(&mut a, hand, hold).await;
    all_told(&mut [&mut a, &mut b, &mut c], held).await;
    b.send(ClientControl::Leave).await;
    all_told(&mut [&mut a, &mut c], ServerControl::PlayerLeft { player: pb }).await;
    quiet(&mut a).await;
    quiet(&mut c).await;
    grab(&mut a, hand, bone(pa, 0)).await;
    all_told(&mut [&mut a, &mut c], grabbed(pa, hand, bone(pa, 0))).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn who_is_lost_keeps_its_holds_and_finds_them_again() {
    let node = node(0);
    let (mut a, pa) = steady(&node).await;
    let (mut b, pb) = frail(&node, key()).await.enter().await;
    here(&mut a, 1).await;
    here(&mut b, 1).await;
    stands(&a, 0.0).await;
    stands(&b, 1.0).await;
    let hold = bone(pa, 0);
    grab(&mut b, Hand::Right, hold).await;
    all_told(&mut [&mut a, &mut b], grabbed(pb, Hand::Right, hold)).await;

    lost(&b).await;
    let (mut late, _) = steady(&node).await;
    here(&mut late, 2).await;
    late.expect(grabbed(pb, Hand::Right, hold)).await;
    here(&mut a, 1).await;
    quiet(&mut a).await;

    let (mut b, again) = frail(&node, b.key).await.enter().await;
    assert_eq!(again, pb);
    here(&mut b, 2).await;
    b.expect(grabbed(pb, Hand::Right, hold)).await;
    assert_ne!(pa, pb);
}
