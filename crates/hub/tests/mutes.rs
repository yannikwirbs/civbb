//! That a node hears whom the hub has muted (#313, ADR 0233): with each token, when it was away, and when a mute comes while it is being
//! asked. What it does then: `crates/node/tests/muted.rs`; both together: `crates/client/tests/hub.rs`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde_json::{Value, json};

use crate::client::{Request, Server};
use crate::node::Node;
use crate::owners::open;
use crate::removal::{ask, error, until};

fn change(hub: &Server, token: &str, method: &str, id: &str, account: &str) -> (u16, Value) {
    let mut request = Request::new(method, "/v1/instances/{id}/mutes/{account}")
        .token(token)
        .id(id);
    request.account = account;
    hub.send(request)
}

/// What a node is told.
fn mutes(changes: u32, accounts: &[&str]) -> Value {
    json!({ "changes": changes, "accounts": accounts })
}

#[test]
fn a_node_learns_who_is_muted_at_once_with_each_token_and_after_it_was_away() {
    let node = Node::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (own, anna) = hub.signed_in("Anna");
    let (who, ben) = hub.signed_in("Ben");
    let id = open(&hub, &anna, "public");
    let last = || node.state().muted.last().map(|(_, m)| m.clone());
    assert_eq!(ask(&hub, &ben, &id).0, 201);
    // A node from before this would refuse to open anything.
    assert_eq!(last(), Some(Value::Null), "nothing is said as long as nobody is muted");

    assert_eq!(change(&hub, &ben, "PUT", &id, &own), (404, error("not_found")));
    assert_eq!(change(&hub, &anna, "PUT", &id, &own), (400, error("yourself")));
    assert_eq!(change(&hub, &anna, "PUT", &id, &who).0, 204);
    until("told", || last() == Some(mutes(1, &[&who])));
    // Again: nothing new, and nobody is told over and over.
    let told = node.state().muted.len();
    assert_eq!(change(&hub, &anna, "PUT", &id, &who).0, 204);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(node.state().muted.len(), told);
    // It started anew: whoever comes first brings it back with who is muted.
    node.state().open.clear();
    assert_eq!(ask(&hub, &ben, &id).0, 201);
    assert_eq!(last(), Some(mutes(1, &[&who])));

    node.state().away = true;
    assert_eq!(change(&hub, &anna, "DELETE", &id, &who).0, 204);
    let muted = Request::new("GET", "/v1/instances/{id}/mutes").token(&anna);
    assert_eq!(hub.send(muted.id(&id)), (200, json!({ "accounts": [] })));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(last(), Some(mutes(1, &[&who])));
    node.state().away = false;
    until("told later", || last() == Some(mutes(2, &[])));
}

#[test]
fn a_mute_while_a_node_opens_the_instance_is_not_lost() {
    let node = Node::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (_, anna) = hub.signed_in("Anna");
    let (who, _) = hub.signed_in("Ben");
    let id = open(&hub, &anna, "public");
    let mute = format!(
        "PUT /v1/instances/{id}/mutes/{who} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {anna}\r\nContent-Length: 0\r\n\r\n"
    );
    let address = hub.address;
    node.state().before = Some(Box::new(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(mute.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 204"), "{answer}");
    }));
    assert_eq!(ask(&hub, &anna, &id).0, 201);
    let news = mutes(1, &[&who]);
    until("told", || node.state().muted.iter().any(|(_, m)| *m == news));
}
