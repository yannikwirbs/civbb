//! What an instance's type lets in, and how its owner kicks, bans and locks (#191, ADR 0226): refused by the hub, and out of the node, with
//! a real one and the game's network thread.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use civbb_client::net::{Event, Link};
use serde_json::{Value, json};

use crate::client::{Request, Server, text};
use crate::node::Node as Stub;
use crate::removal::{Home, ask, error, joined, refused, ticket, until, wait_for};

/// A new instance of that type.
pub fn open(hub: &Server, token: &str, kind: &str) -> String {
    let open = Request::new("POST", "/v1/instances").token(token);
    let (status, instance) = hub.send(open.body(json!({ "type": kind })));
    assert_eq!((status, &instance["type"]), (201, &json!(kind)), "{instance}");
    text(&instance["id"])
}

/// The ids of the instances that the session may join, sorted: those of one second come in any order.
fn listed(hub: &Server, token: &str) -> Vec<String> {
    let all = hub.send(Request::new("GET", "/v1/instances").token(token)).1;
    let mut ids: Vec<_> = (all["instances"].as_array().unwrap().iter())
        .map(|i| text(&i["id"]))
        .collect();
    ids.sort();
    ids
}

/// What the owner's session does to `account` at `path`.
fn rule(hub: &Server, token: &str, method: &str, path: &str, id: &str, account: &str) -> (u16, Value) {
    let mut request = Request::new(method, path).token(token).id(id);
    request.account = account;
    hub.send(request)
}

const PLAYER: &str = "/v1/instances/{id}/players/{account}";
const BAN: &str = "/v1/instances/{id}/bans/{account}";

/// Locks the instance, or unlocks it.
fn lock(hub: &Server, token: &str, id: &str, locked: bool) -> (u16, Value) {
    let change = Request::new("PATCH", "/v1/instances/{id}").token(token).id(id);
    hub.send(change.body(json!({ "locked": locked })))
}

#[test]
fn an_instance_is_only_there_for_whom_its_type_lets_in() {
    let node = Stub::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (_, anna) = hub.signed_in("Anna");
    let (friend, ben) = hub.signed_in("Ben");
    let (_, cem) = hub.signed_in("Cem");
    let befriend = |token: &str, name: &str| {
        let ask = Request::new("POST", "/v1/friends").token(token);
        assert_eq!(hub.send(ask.body(json!({ "name": name }))).0, 200);
    };
    befriend(&anna, "Ben");
    // A question is no friendship.
    let only = open(&hub, &anna, "friends_only");
    assert_eq!(ask(&hub, &ben, &only), (404, error("not_found")));
    befriend(&ben, "Anna");
    befriend(&ben, "Cem");
    befriend(&cem, "Ben");
    let plus = open(&hub, &anna, "friends_plus");
    // Without a type it is what every instance was before.
    let (_, invite) = hub.send(Request::new("POST", "/v1/instances").token(&anna).body(json!({})));
    assert_eq!(
        (&invite["type"], &invite["locked"]),
        (&json!("invite_only"), &json!(false))
    );
    let odd = Request::new("POST", "/v1/instances").token(&ben);
    assert_eq!(hub.send(odd.body(json!({ "type": "group" }))), (400, error("body")));

    let mut both = [only.clone(), plus.clone()];
    both.sort();
    assert_eq!(listed(&hub, &ben), both);
    assert_eq!(listed(&hub, &cem), [plus.as_str()]);
    for (token, id, status) in [
        (&ben, &only, 201),
        (&ben, &plus, 201),
        (&cem, &plus, 201),
        (&cem, &only, 404),
        (&ben, &text(&invite["id"]), 404),
    ] {
        assert_eq!(ask(&hub, token, id).0, status);
    }
    // Who may join does not own it, and who may not learns nothing by trying.
    let foreign = |id: &str| {
        [
            lock(&hub, &cem, id, true),
            rule(&hub, &cem, "DELETE", PLAYER, id, &friend),
            rule(&hub, &cem, "PUT", BAN, id, &friend),
            rule(&hub, &cem, "DELETE", BAN, id, &friend),
            hub.send(Request::new("GET", "/v1/instances/{id}/bans").token(&cem).id(id)),
        ]
    };
    for id in [&plus, &only, "0123456789abcdef"] {
        for answer in foreign(id) {
            assert_eq!(answer, (404, error("not_found")), "{id}");
        }
    }

    let public = open(&hub, &cem, "public");
    assert_eq!(ask(&hub, &anna, &public).0, 201);
    assert_eq!(ask(&hub, "", &public).0, 401, "without an account");
}

#[test]
fn who_is_kicked_or_banned_is_out_and_hears_why() {
    let (mut home, mut there) = (None, None);
    let hub = Server::start(|c| {
        let (node, settings) = Home::start(&civbb_hub::key(&c.data).unwrap());
        (home, there) = (Some(node), Some(settings.clone()));
        c.nodes.push(settings);
    });
    let (own, anna) = hub.signed_in("Anna");
    let (who, ben) = hub.signed_in("Ben");
    let (_, cem) = hub.signed_in("Cem");
    let (id, other) = (open(&hub, &anna, "public"), open(&hub, &anna, "public"));
    let left = |e: &Event| matches!(e, Event::PlayerLeft { .. });
    let mut host = joined(ticket(&hub, &anna, &id));
    let mut guest = joined(ticket(&hub, &ben, &id));
    let mut elsewhere = joined(ticket(&hub, &ben, &other));

    let unused = ticket(&hub, &ben, &id);
    assert_eq!(rule(&hub, &anna, "DELETE", PLAYER, &id, &who).0, 204);
    refused(&mut guest);
    wait_for(&mut host, left);
    refused(&mut Link::connect(unused).unwrap());
    assert_eq!(ask(&hub, &ben, &id), (403, error("kicked")));
    let raw = hub.raw(
        format!(
            "POST /v1/instances/{id}/tokens HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {ben}\r\nContent-Length: 0\r\n\r\n"
        )
        .as_bytes(),
    );
    let after = raw
        .to_lowercase()
        .split_once("retry-after: ")
        .expect("a time")
        .1
        .lines()
        .next()
        .unwrap()
        .parse::<u32>();
    assert!((250..=300).contains(&after.unwrap()));
    assert_eq!(listed(&hub, &ben), [other.as_str()]);
    // Kicked is not banned, and there is a way back before the time is over.
    let bans = |id: &str| {
        hub.send(Request::new("GET", "/v1/instances/{id}/bans").token(&anna).id(id))
            .1
    };
    assert_eq!(bans(&id), json!({ "accounts": [] }));
    assert_eq!(rule(&hub, &anna, "DELETE", BAN, &id, &who).0, 204);
    assert_eq!(rule(&hub, &anna, "DELETE", BAN, &id, &who), (404, error("not_found")));
    let mut guest = joined(ticket(&hub, &ben, &id));

    let unused = ticket(&hub, &ben, &id);
    assert_eq!(rule(&hub, &anna, "PUT", BAN, &id, &who).0, 204);
    refused(&mut guest);
    wait_for(&mut host, left);
    refused(&mut Link::connect(unused).unwrap());
    let link = Request::new("POST", "/v1/instances/{id}/links").token(&anna).id(&id);
    let link = hub.send(link.body(json!({ "uses": 1, "expires_in": 60 }))).1;
    let enter = Request::new("POST", "/v1/guests").token(&ben);
    assert_eq!(
        hub.send(enter.body(json!({ "code": link["code"] }))),
        (403, error("banned"))
    );
    assert_eq!(bans(&id), json!({ "accounts": [{ "id": who, "name": "Ben" }] }));
    assert_eq!(rule(&hub, &anna, "PUT", BAN, &id, &own), (400, error("yourself")));

    // A second hub on the same data stands for a restart.
    let again = Server::start(|c| {
        c.data = hub.data.clone();
        c.nodes.push(there.unwrap());
    });
    assert_eq!(ask(&again, &ben, &id), (403, error("banned")));

    // Locked: who is in stays, nobody else comes, and the owner does.
    assert_eq!(lock(&hub, &anna, &other, true).1["locked"], true);
    assert_eq!(ask(&hub, &cem, &other), (403, error("locked")));
    assert_eq!(ask(&hub, &anna, &other).0, 201);
    std::thread::sleep(Duration::from_millis(300));
    let gone = std::iter::from_fn(|| elsewhere.poll()).find(|e| matches!(e, Event::Lost(_) | Event::Ended(_)));
    assert!(gone.is_none(), "{gone:?}");
    assert_eq!(lock(&hub, &anna, &other, false).0, 200);
    drop(joined(ticket(&hub, &cem, &other)));
    drop(home);
}

#[test]
fn a_ban_reaches_a_node_that_was_away_and_a_token_under_way() {
    let node = Stub::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (_, anna) = hub.signed_in("Anna");
    let (who, ben) = hub.signed_in("Ben");
    let id = open(&hub, &anna, "public");
    let there = format!("{}/{who}", u64::from_str_radix(&id, 16).unwrap());
    let told = || node.state().removed.iter().filter(|r| **r == there).count();

    // Banned while his node is being asked: its clock is read after it was told, so a token would count.
    let ban = format!(
        "PUT /v1/instances/{id}/bans/{who} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {anna}\r\n\r\n"
    );
    let address = hub.address;
    node.state().before = Some(Box::new(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(ban.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 204"), "{answer}");
    }));
    assert_eq!(ask(&hub, &ben, &id), (403, error("banned")));
    until("removed", || told() == 1);
    assert_eq!(rule(&hub, &anna, "DELETE", BAN, &id, &who).0, 204);
    assert_eq!(ask(&hub, &ben, &id).0, 201);

    node.state().away = true;
    assert_eq!(rule(&hub, &anna, "PUT", BAN, &id, &who).0, 204);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(told(), 1);
    node.state().away = false;
    until("removed again", || told() == 2);
}
