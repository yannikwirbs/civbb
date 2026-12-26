//! Whom the hub has muted for everybody (#313, ADR 0233), nobody hears, whatever its client sends: from when the node knows, after it joins
//! again and after a lost line, until the hub says otherwise. It is told so; the others are not.

use std::collections::BTreeMap;
use std::time::Duration;

use civbb_node::admin::Ready;
use civbb_protocol::pose;
use civbb_protocol::token::{Claims, LIFE};
use civbb_protocol::{AccountId, ClientControl, InstanceId, NodeId, SeatKey, ServerControl, hex};
use tokio::time::timeout;

use crate::client::{Client, key};
use crate::seats::{frail, lost};
use crate::tokens::{api, ask, ask_as, host, hub, node};
use crate::voice::{Someone, talk};

const MUTED: ServerControl = ServerControl::Muted { muted: true };
const HEARD: ServerControl = ServerControl::Muted { muted: false };

/// What `c` is told next, but for who comes and goes.
async fn told(c: &mut Client) -> Option<ServerControl> {
    loop {
        match c.next().await {
            Some(ServerControl::PlayerJoined { .. } | ServerControl::PlayerLeft { .. }) => {}
            other => return other,
        }
    }
}

async fn told_nothing(c: &mut Client) {
    let more = timeout(Duration::from_millis(200), told(c)).await;
    assert!(more.is_err(), "{more:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_hears_a_muted_account_until_the_hub_says_otherwise() {
    let (hub, node) = (hub(), node(Some(&hub())));
    let api = api(&node).await;
    let [anna, ben, cem] = [0xa, 0xb, 0xc].map(|b| AccountId([b; 16]));
    // What the hub asks with `muted` in it, and what it signs then.
    let put = async |muted: &str| {
        let body = host(&node, &hub).replace('}', &format!("{muted}}}"));
        api("PUT", "/instances/5", body).await
    };
    let mute = async |changes: u64, who: &[AccountId]| {
        let who: Vec<_> = who.iter().map(|a| hex::encode(&a.0)).collect();
        let (status, answer) = put(&format!(r#","muted":{{"changes":{changes},"accounts":{who:?}}}"#)).await;
        assert_eq!(status, 200, "{answer}");
        serde_json::from_str::<Ready>(&answer).expect("JSON")
    };
    let enter = |id: u8, at: &Ready, account: AccountId, key: SeatKey| {
        let claims = Claims {
            node: NodeId::of(&node.certificate),
            run: at.run,
            instance: InstanceId(5),
            account,
            id: [id; 16],
            expires: at.clock + LIFE.as_micros() as u64,
        };
        ClientControl::Enter {
            token: claims.sign(&hub),
            key,
        }
    };
    let inside = async |(c, answer): (Client, ServerControl), x: f32| {
        let ServerControl::Joined { you: id, .. } = answer else {
            panic!("{answer:?}");
        };
        let mut s = Someone {
            c,
            id,
            poses: pose::Sender::default(),
        };
        s.go(x).await;
        s
    };

    // The node is new, or has started anew: who is muted is so before anybody joins.
    let ready = mute(3, &[cem]).await;
    let mut listener = inside(ask(&node, enter(1, &ready, anna, key())).await, 0.0).await;
    let mut bens = inside(ask(&node, enter(2, &ready, ben, key())).await, 1.0).await;
    let mut cems = inside(ask(&node, enter(3, &ready, cem, key())).await, 2.0).await;
    cems.c.expect(MUTED).await;
    talk([&bens, &cems].into_iter(), 0..10);
    assert_eq!(listener.heard().await.keys().copied().collect::<Vec<_>>(), [bens.id]);
    assert_eq!(
        cems.heard().await.keys().copied().collect::<Vec<_>>(),
        [bens.id],
        "she hears on"
    );
    // Loopback may lose a few.
    assert!((8..=10).contains(&node.dropped().muted));

    // While he talks: from the node's answer on nothing comes through. She may talk again, and is heard at once.
    talk([&bens].into_iter(), 10..15);
    mute(4, &[ben]).await;
    talk([&bens, &cems].into_iter(), 15..25);
    assert_eq!(told(&mut bens.c).await, Some(MUTED));
    assert_eq!(told(&mut cems.c).await, Some(HEARD));
    let heard = listener.heard().await;
    assert!(heard[&bens.id].iter().all(|&seq| seq < 15), "{heard:?}");
    assert!(heard[&cems.id][0] < 18, "{heard:?}");
    assert!((16..=20).contains(&node.dropped().muted));

    // What the hub said earlier and arrives later, the same once more, and to say nothing of it change nothing.
    mute(3, &[cem]).await;
    mute(4, &[ben]).await;
    assert_eq!(put("").await.0, 200);
    assert_eq!(
        put(r#","muted":{"changes":5,"accounts":["0A"]}"#).await,
        (400, "account".into())
    );
    for c in [&mut listener.c, &mut bens.c, &mut cems.c] {
        told_nothing(c).await;
    }

    // From another client, then by its key after a lost line, and as a new player after leaving.
    let secret = key();
    let asked = enter(4, &ready, ben, secret);
    let mut there = inside(ask_as(frail(&node, secret).await, asked).await, 1.0).await;
    assert_eq!(there.id, bens.id);
    there.c.expect(MUTED).await;
    lost(&there.c).await;
    let back = ClientControl::Join {
        instance: InstanceId(5),
        key: secret,
    };
    let mut there = inside(ask(&node, back.clone()).await, 1.0).await;
    there.c.expect(MUTED).await;
    talk([&there].into_iter(), 30..35);
    there.c.send(ClientControl::Leave).await;
    there.c.conn.close(0u32.into(), b"");
    let mut anew = inside(ask(&node, enter(5, &ready, ben, secret)).await, 1.0).await;
    assert_ne!(anew.id, bens.id);
    anew.c.expect(MUTED).await;
    talk([&anew].into_iter(), 35..40);
    assert_eq!(listener.heard().await, BTreeMap::new());

    // It ends while he is away: he comes back heard, and is not told of it.
    drop(anew);
    let ready = mute(6, &[]).await;
    let mut there = inside(
        ask_as(frail(&node, secret).await, enter(6, &ready, ben, secret)).await,
        1.0,
    )
    .await;
    told_nothing(&mut there.c).await;
    lost(&there.c).await;
    mute(7, &[ben]).await;
    // It began while his line was lost.
    let mut there = inside(ask(&node, back).await, 1.0).await;
    there.c.expect(MUTED).await;
    mute(8, &[]).await;
    assert_eq!(told(&mut there.c).await, Some(HEARD));
    talk([&there].into_iter(), 40..50);
    let heard = listener.heard().await;
    assert_eq!(heard.keys().copied().collect::<Vec<_>>(), [there.id]);
}
