//! Instances that nobody is in (#279, ADR 0216): the hub closes them after a while, unless their node does not say who is there. With
//! a real node: `crates/client/tests/hub.rs`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::client::{Request, Server, text};
use crate::node::Node;

fn start(node: &Node) -> Server {
    Server::start(|c| {
        c.nodes.push(node.config.clone());
        c.empty = Duration::from_secs(2);
    })
}

/// Opens an instance: its id, and its number on the node.
fn open(hub: &Server, token: &str) -> (String, u64) {
    let open = Request::new("POST", "/v1/instances").token(token).body(json!({}));
    let (status, instance) = hub.send(open);
    assert_eq!(status, 201, "{instance}");
    let id = text(&instance["id"]);
    let number = u64::from_str_radix(&id, 16).unwrap();
    (id, number)
}

fn list(hub: &Server, token: &str) -> Vec<String> {
    let all = hub.send(Request::new("GET", "/v1/instances").token(token)).1;
    let all = all["instances"].as_array().unwrap().iter();
    all.map(|i| text(&i["id"])).collect()
}

fn error(code: &str) -> Value {
    json!({ "error": code })
}

#[test]
fn an_empty_instance_goes_with_its_links_and_one_with_a_player_stays() {
    let node = Node::start();
    let hub = start(&node);
    let (_, anna) = hub.signed_in("Anna");
    let (_, ben) = hub.signed_in("Ben");
    let (busy, number) = open(&hub, &anna);
    node.state().open.insert(number, 1);
    let (empty, _) = open(&hub, &anna);
    let link = Request::new("POST", "/v1/instances/{id}/links").token(&anna).id(&empty);
    let (_, link) = hub.send(link.body(json!({ "uses": 1, "expires_in": 60 })));
    assert_eq!(list(&hub, &anna).len(), 2);

    let start = Instant::now();
    while node.state().open.len() > 1 {
        assert!(start.elapsed() < Duration::from_secs(20), "still open");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        start.elapsed() > Duration::from_millis(500),
        "not right after it was opened"
    );
    assert_eq!(list(&hub, &anna), std::slice::from_ref(&busy));
    let enter = Request::new("POST", "/v1/guests").token(&ben);
    assert_eq!(
        hub.send(enter.body(json!({ "code": link["code"] }))),
        (403, error("link"))
    );
    let join = Request::new("POST", "/v1/instances/{id}/tokens")
        .token(&anna)
        .id(&empty);
    assert_eq!(hub.send(join), (404, error("not_found")));
    assert!(node.state().open.contains_key(&number), "it is not opened again");
}

#[test]
fn an_instance_on_a_node_that_is_away_is_not_empty() {
    let node = Node::start();
    let hub = start(&node);
    let (_, anna) = hub.signed_in("Anna");
    let (id, _) = open(&hub, &anna);
    node.state().away = true;
    std::thread::sleep(Duration::from_millis(3500));
    assert_eq!(list(&hub, &anna), std::slice::from_ref(&id));
    node.state().away = false;
    // Nor is one while people are on the way to it.
    for _ in 0..7 {
        let join = Request::new("POST", "/v1/instances/{id}/tokens").token(&anna).id(&id);
        assert_eq!(hub.send(join).0, 201);
        std::thread::sleep(Duration::from_millis(500));
    }
    let start = Instant::now();
    while !list(&hub, &anna).is_empty() {
        assert!(start.elapsed() < Duration::from_secs(20), "still there");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(start.elapsed() > Duration::from_millis(500), "it counts from anew");
}

#[test]
fn an_instance_that_opens_after_its_owner_is_gone_closes() {
    let node = Node::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (_, anna) = hub.signed_in("Anna");
    let delete =
        format!("DELETE /v1/account HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {anna}\r\n\r\n");
    let address = hub.address;
    node.state().before = Some(Box::new(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(delete.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 204"), "{answer}");
        // The hub asks for it to be closed now, which is too early.
        std::thread::sleep(Duration::from_millis(500));
    }));
    let open = Request::new("POST", "/v1/instances").token(&anna).body(json!({}));
    assert_eq!(hub.send(open), (404, error("not_found")));
    let start = Instant::now();
    while !node.state().open.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(20), "it stays open");
        std::thread::sleep(Duration::from_millis(10));
    }
}
