//! Which friends are online and where one can join them (#311, ADR 0228): with a real node and the game's network thread, and with nodes
//! that are away or from before.

use std::time::Duration;

use civbb_client::net::Event;
use serde_json::{Value, json};

use crate::client::{Request, Server, text};
use crate::node::Node as Stub;
use crate::owners::open;
use crate::removal::{Home, ask, joined, refused, ticket, until};

/// What `GET /v1/friends` says about the one called `name`, without who it is.
fn told(hub: &Server, token: &str, name: &str) -> Value {
    let (status, all) = hub.send(Request::new("GET", "/v1/friends").token(token).from("1.1.1.9"));
    assert_eq!(status, 200, "{all}");
    let mut all = all["friends"].as_array().unwrap().clone();
    all.retain(|f| f["account"]["name"] == name);
    let mut one = all.remove(0);
    one.as_object_mut().unwrap().remove("account");
    one
}

/// [`until`], as seldom as an account may ask for long.
fn wait(what: &str, done: impl Fn() -> bool) {
    until(what, || {
        std::thread::sleep(Duration::from_millis(150));
        done()
    });
}

fn is(presence: &str) -> Value {
    json!({ "state": "friends", "presence": presence })
}

/// Makes the session a friend of the one called `name`, who has the session `other`.
pub fn befriend(hub: &Server, (token, own): (&str, &str), (other, name): (&str, &str)) {
    for (token, name) in [(token, name), (other, own)] {
        let ask = Request::new("POST", "/v1/friends").token(token);
        assert_eq!(hub.send(ask.body(json!({ "name": name }))).0, 200);
    }
}

fn hide(hub: &Server, token: &str, hidden: bool) {
    let change = Request::new("PATCH", "/v1/account").token(token);
    let (status, own) = hub.send(change.body(json!({ "hidden": hidden })));
    assert_eq!((status, &own["hidden"]), (200, &json!(hidden)));
    assert_eq!(hub.send(Request::new("GET", "/v1/account").token(token)).1, own);
}

#[test]
fn a_friend_is_joined_where_the_hub_says_and_who_hides_is_offline() {
    let mut home = None;
    let hub = Server::start(|c| {
        let (node, settings) = Home::start(&civbb_hub::key(&c.data).unwrap());
        home = Some(node);
        c.nodes.push(settings);
    });
    let (_, anna) = hub.signed_in("Anna");
    let (ben_id, ben) = hub.signed_in("Ben");
    let (_, cem) = hub.signed_in("Cem");
    let (_, dora) = hub.signed_in("Dora");
    let (_, emil) = hub.signed_in("Emil");
    befriend(&hub, (&anna, "Anna"), (&ben, "Ben"));
    befriend(&hub, (&anna, "Anna"), (&dora, "Dora"));
    befriend(&hub, (&anna, "Anna"), (&emil, "Emil"));
    hide(&hub, &dora, true);
    wait("the node was asked", || told(&hub, &anna, "Ben") == is("offline"));

    // Cem has only asked, and Emil is never anywhere.
    let ask_her = Request::new("POST", "/v1/friends").token(&cem);
    assert_eq!(hub.send(ask_her.body(json!({ "name": "Anna" }))).0, 200);
    let id = open(&hub, &ben, "public");
    let mut inside = joined(ticket(&hub, &ben, &id));
    let (hidden, stranger) = (joined(ticket(&hub, &dora, &id)), joined(ticket(&hub, &cem, &id)));
    let quiet = || {
        assert_eq!(told(&hub, &anna, "Dora"), told(&hub, &anna, "Emil"));
        assert_eq!(told(&hub, &anna, "Dora"), is("offline"));
        assert_eq!(told(&hub, &anna, "Cem"), json!({ "state": "asking" }));
        assert_eq!(told(&hub, &cem, "Anna"), json!({ "state": "asked" }));
    };
    let seen = told(&hub, &anna, "Ben");
    assert_eq!(seen["presence"], "online", "at once, by the token");
    assert_eq!(
        (&seen["instance"]["id"], &seen["instance"]["type"]),
        (&json!(id), &json!("public"))
    );
    quiet();
    // Later too, by what the node says.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(told(&hub, &anna, "Ben"), seen);
    quiet();
    // She goes there by nothing but this answer.
    let to = text(&seen["instance"]["id"]);
    let mut her = joined(ticket(&hub, &anna, &to));
    let mut his = seen["instance"].clone();
    his["role"] = json!("owner");
    assert_eq!(told(&hub, &ben, "Anna")["instance"], his);
    // Dora shows herself again.
    hide(&hub, &dora, false);
    assert_eq!(told(&hub, &anna, "Dora"), seen);
    hide(&hub, &dora, true);
    quiet();

    // Whom the instance keeps out is told no more than of one that she never could join.
    let mut ban = Request::new("DELETE", "/v1/instances/{id}/players/{account}")
        .token(&ben)
        .id(&id);
    let anna_id = text(&hub.send(Request::new("GET", "/v1/account").token(&anna)).1["id"]);
    ban.account = &anna_id;
    assert_eq!(hub.send(ban).0, 204);
    refused(&mut her);
    assert_eq!(told(&hub, &anna, "Ben"), is("online"));
    wait("she is out", || told(&hub, &ben, "Anna") == is("offline"));

    // He leaves for one that is nobody's business.
    drop(inside);
    wait("he left", || told(&hub, &anna, "Ben") == is("offline"));
    let private = open(&hub, &ben, "invite_only");
    inside = joined(ticket(&hub, &ben, &private));
    assert_eq!(told(&hub, &anna, "Ben"), is("online"));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(told(&hub, &anna, "Ben"), is("online"));
    assert_eq!(ask(&hub, &anna, &private).0, 404);
    // No friend any more.
    let end = Request::new("DELETE", "/v1/friends/{id}").token(&anna);
    assert_eq!(hub.send(end.id(&ben_id)).0, 204);
    let all = hub.send(Request::new("GET", "/v1/friends").token(&anna)).1.to_string();
    assert!(!all.contains("Ben") && !all.contains(&private), "{all}");
    let gone = std::iter::from_fn(|| inside.poll()).find(|e| matches!(e, Event::Lost(_) | Event::Ended(_)));
    assert!(gone.is_none(), "{gone:?}");
    drop((hidden, stranger, home));
}

#[test]
fn where_a_node_does_not_say_who_is_there_nobody_is_called_offline_who_may_be() {
    let node = Stub::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (_, anna) = hub.signed_in("Anna");
    let (ben_id, ben) = hub.signed_in("Ben");
    let (dora_id, dora) = hub.signed_in("Dora");
    let (_, emil) = hub.signed_in("Emil");
    for (other, name) in [(&ben, "Ben"), (&dora, "Dora"), (&emil, "Emil")] {
        befriend(&hub, (&anna, "Anna"), (other, name));
    }
    hide(&hub, &dora, true);
    let id = open(&hub, &ben, "public");
    let number = u64::from_str_radix(&id, 16).unwrap();
    // A node from before it told accounts, in which there are two.
    node.state().open.insert(number, 2);
    std::thread::sleep(Duration::from_millis(300));
    let all = |presence: [&str; 3]| ["Ben", "Dora", "Emil"].map(|n| told(&hub, &anna, n)) == presence.map(is);
    assert!(all(["unknown"; 3]));

    let there = vec![(number, ben_id), (number, dora_id)];
    node.state().who = Some(there);
    wait("it says who", || {
        told(&hub, &anna, "Ben")["instance"]["id"] == json!(id)
    });
    assert_eq!(told(&hub, &anna, "Dora"), told(&hub, &anna, "Emil"));
    // Away: he may still be there, and of who hides nothing is said that is not said of others.
    node.state().away = true;
    wait("it is missed", || all(["unknown", "offline", "offline"]));
    // A hub that starts now knows nothing about anybody.
    let again = Server::start(|c| {
        c.data = hub.data.clone();
        c.nodes.push(node.config.clone());
    });
    std::thread::sleep(Duration::from_millis(300));
    for name in ["Ben", "Dora", "Emil"] {
        assert_eq!(told(&again, &anna, name), is("unknown"));
    }
    node.state().away = false;
    wait("it is back", || told(&hub, &anna, "Ben")["presence"] == "online");
    node.state().who = Some(Vec::new());
    wait("he left", || all(["offline"; 3]));
}
