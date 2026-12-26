//! A node of a hub (#274, ADR 0204): only a token that its hub signed for this node, this start of it and now lets anybody in,
//! once; a hub opens instances only on a node that takes its tokens, and has accounts removed (#295, ADR 0223). A node without a hub
//! takes none.

use crate::client::{Client, key};
use crate::seats::{frail, lost};
use civbb_node::admin::{self, Player, Ready};
use civbb_node::{Config, Node};
use civbb_protocol::token::{Claims, LIFE, SigningKey};
use civbb_protocol::{
    AccountId, ClientControl, Identity, InstanceId, NodeId, PlayerId, Refusal, ServerControl, Token, VERSION, hex,
};

const ADMIN: &str = "0123456789abcdef0123456789abcdef";

pub fn hub() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

pub fn node(hub: Option<&SigningKey>) -> Node {
    Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        hub: hub.map(SigningKey::verifying_key),
        ..Config::default()
    })
    .expect("node starts")
}

/// Serves the node's admin API and returns a way to ask it: method, path and JSON to status and answer.
pub async fn api(node: &Node) -> impl AsyncFn(&'static str, &str, String) -> (u16, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("port");
    let address = listener.local_addr().expect("address");
    tokio::spawn(admin::serve(
        listener,
        node.manager.clone(),
        ADMIN.into(),
        "here".into(),
    ));
    async move |method: &'static str, path: &str, body: String| {
        let request = format!(
            "{method} {path} HTTP/1.0\r\nAuthorization: Bearer {ADMIN}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let answer = tokio::task::spawn_blocking(move || {
            use std::io::{Read, Write};
            let mut stream = std::net::TcpStream::connect(address).expect("connects");
            stream.write_all(request.as_bytes()).expect("sent");
            let mut answer = String::new();
            stream.read_to_string(&mut answer).expect("an answer");
            answer
        });
        let answer = answer.await.expect("asked");
        let (head, body) = answer.split_once("\r\n\r\n").expect("HTTP");
        (head[9..12].parse().expect("a status"), body.to_owned())
    }
}

pub fn host(node: &Node, hub: &SigningKey) -> String {
    let id = NodeId::of(&node.certificate);
    let key = hex::encode(hub.verifying_key().as_bytes());
    format!(r#"{{"hub_key":"{key}","node":"{}"}}"#, hex::encode(&id.0))
}

/// Connects and asks to join with `asked`; the client and the answer.
pub async fn ask(node: &Node, asked: ClientControl) -> (Client, ServerControl) {
    ask_as(Client::connect(node).await, asked).await
}

/// [`ask`] by a client that is connected.
pub async fn ask_as(mut c: Client, asked: ClientControl) -> (Client, ServerControl) {
    let build = "test".into();
    c.send(ClientControl::Hello {
        version: VERSION,
        build,
    })
    .await;
    c.expect(ServerControl::Welcome { version: VERSION }).await;
    c.send(asked).await;
    let answer = c.next().await.expect("an answer to the join");
    (c, answer)
}

fn refused(reason: Refusal) -> ServerControl {
    ServerControl::Refused { reason }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_counts_once_here_now_and_unaltered() {
    let (hub, node) = (hub(), node(Some(&hub())));
    let api = api(&node).await;
    let (status, ready) = api("PUT", "/instances/5", host(&node, &hub)).await;
    assert_eq!(status, 200, "{ready}");
    let Ready { run, clock } = serde_json::from_str(&ready).expect("JSON");
    let claims = |id: u8| Claims {
        node: NodeId::of(&node.certificate),
        run,
        instance: InstanceId(5),
        account: AccountId([0xab; 16]),
        id: [id; 16],
        expires: clock + LIFE.as_micros() as u64,
    };
    let enter = |token: Token| ask(&node, ClientControl::Enter { token, key: key() });

    let good = claims(1).sign(&hub);
    let (_inside, answer) = enter(good).await;
    let joined = ServerControl::Joined {
        instance: InstanceId(5),
        you: PlayerId(0),
    };
    assert_eq!(answer, joined);
    let (_, players) = api("GET", "/instances/5/players", String::new()).await;
    let players: Vec<Player> = serde_json::from_str(&players).expect("JSON");
    assert_eq!(players[0].account, Some("ab".repeat(16)), "the node knows who it is");

    let mut altered = claims(2).sign(&hub);
    altered.0[40] ^= 1;
    let elsewhere = NodeId::of(b"another certificate");
    for (what, token) in [
        ("used", good),
        ("altered", altered),
        ("another hub's", claims(3).sign(&SigningKey::from_bytes(&[8; 32]))),
        (
            "another node's",
            Claims {
                node: elsewhere,
                ..claims(4)
            }
            .sign(&hub),
        ),
        (
            "from before a restart",
            Claims {
                run: run ^ 1,
                ..claims(5)
            }
            .sign(&hub),
        ),
        (
            "expired",
            Claims {
                expires: clock,
                ..claims(6)
            }
            .sign(&hub),
        ),
        (
            "too long",
            Claims {
                expires: clock + 3 * LIFE.as_micros() as u64,
                ..claims(7)
            }
            .sign(&hub),
        ),
        (
            "for ever",
            Claims {
                expires: u64::MAX,
                ..claims(8)
            }
            .sign(&hub),
        ),
    ] {
        let (mut c, answer) = enter(token).await;
        assert_eq!(answer, refused(Refusal::Token), "{what}");
        assert_eq!(c.next().await, None, "{what}: one try for a connection");
    }
    // None of these took the ids: a token counts that says the same and is right.
    assert!(matches!(
        enter(claims(2).sign(&hub)).await.1,
        ServerControl::Joined { .. }
    ));
    let nowhere = Claims {
        instance: InstanceId(6),
        ..claims(9)
    }
    .sign(&hub);
    assert_eq!(enter(nowhere).await.1, refused(Refusal::NoInstance));

    // Without a token nobody comes in, whichever instance it is.
    for instance in [1, 5] {
        let instance = InstanceId(instance);
        let (_, answer) = ask(&node, ClientControl::Join { instance, key: key() }).await;
        assert_eq!(answer, refused(Refusal::Token));
    }
}

/// The seat is the account's (ADR 0213): another token brings it back from any client, the key of the last one without a token.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_has_one_seat_which_the_last_to_join_has() {
    let (hub, node) = (hub(), node(Some(&hub())));
    let api = api(&node).await;
    let (_, ready) = api("PUT", "/instances/1", host(&node, &hub)).await;
    let Ready { run, clock } = serde_json::from_str(&ready).expect("JSON");
    let instance = InstanceId(1);
    let enter = |id: u8, account: u8, key| {
        let claims = Claims {
            node: NodeId::of(&node.certificate),
            run,
            instance,
            account: AccountId([account; 16]),
            id: [id; 16],
            expires: clock + LIFE.as_micros() as u64,
        };
        let token = claims.sign(&hub);
        ask(&node, ClientControl::Enter { token, key })
    };
    let back = |instance, key| ask(&node, ClientControl::Join { instance, key });
    let joined = |you| ServerControl::Joined {
        instance,
        you: PlayerId(you),
    };

    let (first, second) = (key(), key());
    let (mut one, answer) = enter(1, 0xa, first).await;
    assert_eq!(answer, joined(0));
    let (mut two, answer) = enter(2, 0xa, second).await;
    assert_eq!(answer, joined(0));
    one.expect(refused(Refusal::Elsewhere)).await;
    assert_eq!(one.next().await, None);
    // The first does not get it back, or the two would take it from each other for ever.
    assert_eq!(back(instance, first).await.1, refused(Refusal::Token));

    // Another account gets a seat of its own, even with that key, and is known by its account.
    let (_other, answer) = enter(3, 0xb, second).await;
    assert_eq!(answer, joined(1));
    let who = Identity([0xb; 16]);
    let Some(ServerControl::PlayerJoined { player, who: w, .. }) = two.next().await else {
        panic!("nobody announced");
    };
    assert_eq!((player, w), (PlayerId(1), who));

    let (_two, answer) = back(instance, second).await;
    assert_eq!(answer, joined(0));
    two.expect(refused(Refusal::Elsewhere)).await;
    // Without a token nobody learns which instances there are.
    for instance in [InstanceId(1), InstanceId(6)] {
        assert_eq!(back(instance, key()).await.1, refused(Refusal::Token));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hub_opens_instances_only_where_its_tokens_count() {
    let (hub, other) = (hub(), SigningKey::from_bytes(&[8; 32]));
    let (ours, open) = (node(Some(&hub)), node(None));
    let (ask_ours, ask_open) = (api(&ours).await, api(&open).await);
    let conflict = |why: &str| (409, why.to_owned());
    assert_eq!(
        ask_ours("PUT", "/instances/5", host(&ours, &other)).await,
        conflict("hub_key")
    );
    assert_eq!(
        ask_ours("PUT", "/instances/5", host(&open, &hub)).await,
        conflict("certificate")
    );
    assert_eq!(
        ask_open("PUT", "/instances/5", host(&open, &hub)).await,
        conflict("hub_key")
    );
    assert_eq!((ours.manager.instances().len(), open.manager.instances().len()), (1, 1));

    // Again changes nothing but the clock.
    let mut clocks = Vec::new();
    for _ in 0..2 {
        let (status, ready) = ask_ours("PUT", "/instances/5", host(&ours, &hub)).await;
        assert_eq!(status, 200);
        clocks.push(serde_json::from_str::<Ready>(&ready).expect("JSON"));
    }
    assert!(clocks[0].run == clocks[1].run && clocks[0].clock < clocks[1].clock);
    assert_eq!(ours.manager.instances().len(), 2);

    // A token for a node without a hub: it cannot check it.
    let token = Token([0; Token::LEN]);
    let (_, answer) = ask(&open, ClientControl::Enter { token, key: key() }).await;
    assert_eq!(answer, refused(Refusal::Denied));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_account_is_out_at_once_and_comes_back_only_with_a_new_token() {
    let (hub, node) = (hub(), node(Some(&hub())));
    let api = api(&node).await;
    let clock = async || {
        let (status, ready) = api("PUT", "/instances/5", host(&node, &hub)).await;
        assert_eq!(status, 200, "{ready}");
        serde_json::from_str::<Ready>(&ready).expect("JSON")
    };
    let before = clock().await;
    let token = |id: u8, at: &Ready, account: u8, instance| ClientControl::Enter {
        token: Claims {
            node: NodeId::of(&node.certificate),
            run: at.run,
            instance: InstanceId(instance),
            account: AccountId([account; 16]),
            id: [id; 16],
            expires: at.clock + LIFE.as_micros() as u64,
        }
        .sign(&hub),
        key: key(),
    };
    let (anna, ben) = (0xa, 0xb);
    let is_in = |answer: &ServerControl| matches!(answer, ServerControl::Joined { .. });
    let out = refused(Refusal::Token);
    let left = |player| ServerControl::PlayerLeft {
        player: PlayerId(player),
    };
    let delete = async |path: &str| api("DELETE", path, String::new()).await.0;
    let everywhere = format!("/players/{}", "0a".repeat(16));

    // Ben is in both instances, and so is Anna; one of her lines is lost.
    let mut bens = Vec::new();
    for (id, instance) in [(1, 1), (2, 5)] {
        let (c, answer) = ask(&node, token(id, &before, ben, instance)).await;
        assert!(is_in(&answer));
        bens.push(c);
    }
    let (mut here, answer) = ask(&node, token(3, &before, anna, 5)).await;
    assert!(is_in(&answer));
    let secret = key();
    let asked = match token(4, &before, anna, 1) {
        ClientControl::Enter { token, .. } => ClientControl::Enter { token, key: secret },
        other => other,
    };
    let (gone, answer) = ask_as(frail(&node, secret).await, asked).await;
    assert!(is_in(&answer));
    lost(&gone).await;

    // From one instance: she stays in the other.
    let one = format!("/instances/5{everywhere}");
    assert_eq!(delete(&one).await, 204);
    here.expect(ServerControl::PlayerJoined {
        player: PlayerId(0),
        who: Identity([ben; 16]),
        avatar: None,
        pose: None,
    })
    .await;
    here.expect(out.clone()).await;
    assert_eq!(here.next().await, None);
    let mut told = Vec::new();
    for b in &mut bens {
        told.push(b.next().await);
    }
    assert!(
        told.iter()
            .all(|m| matches!(m, Some(ServerControl::PlayerJoined { .. })))
    );
    bens[1].expect(left(1)).await;
    assert_eq!(node.manager.instances()[0].players, 2);
    assert_eq!(ask(&node, token(5, &before, anna, 5)).await.1, out);

    // From all: the seat that waits for her is free at once, and its key opens nothing.
    assert_eq!(delete(&everywhere).await, 204);
    bens[0].expect(left(1)).await;
    let instance = InstanceId(1);
    assert_eq!(ask(&node, ClientControl::Join { instance, key: secret }).await.1, out);
    // Tokens still on the way count for nobody but others, also where nobody was removed from.
    assert_eq!(ask(&node, token(6, &before, anna, 1)).await.1, out);
    let (_cem, answer) = ask(&node, token(7, &before, 0xc, 1)).await;
    assert!(is_in(&answer));

    // What the hub signs from now on counts, and an old token doesn't take that seat over.
    let (mut again, answer) = ask(&node, token(8, &clock().await, anna, 5)).await;
    assert!(is_in(&answer));
    assert_eq!(ask(&node, token(9, &before, anna, 5)).await.1, out);
    assert!(matches!(again.next().await, Some(ServerControl::PlayerJoined { .. })));
    // Whoever is not there is not missed, and what is no account is said to be none.
    assert_eq!(delete("/instances/9/players/0a").await, 400);
    assert_eq!(delete(&format!("/instances/9{everywhere}")).await, 204);
    let still = tokio::time::timeout(std::time::Duration::from_millis(200), again.next()).await;
    assert!(still.is_err(), "{still:?}");
}
