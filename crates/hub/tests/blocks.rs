//! That a node hears whom an account has blocked (#325, ADR 0245), and the client library's part of it. What the hub does with a
//! block itself: `src/db/blocks.rs`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use civbb_client::net::{Event, Link};
use civbb_protocol::{Identity, hex};
use serde_json::{Value, json};

use crate::client::{Request, Server};
use crate::fetch::{device, refused, start};
use crate::node::Node;
use crate::owners::open;
use crate::presence::befriend;
use crate::removal::{Home, ask, error, joined, ticket, until, wait_for};

fn change(hub: &Server, token: &str, method: &str, account: &str) -> (u16, Value) {
    hub.send(Request::new(method, "/v1/blocks/{id}").token(token).id(account))
}

/// What a node is told of one account.
fn told(account: &str, changes: u32, blocked: &[&str]) -> (String, Value) {
    (account.to_owned(), json!({ "changes": changes, "accounts": blocked }))
}

#[test]
fn a_node_learns_whom_an_account_has_blocked() {
    let node = Node::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (own, anna) = hub.signed_in("Anna");
    let (who, ben) = hub.signed_in("Ben");
    let id = open(&hub, &anna, "public");
    let last = || node.state().blocks.last().cloned();
    befriend(&hub, (&anna, "Anna"), (&ben, "Ben"));
    assert_eq!(ask(&hub, &anna, &id).0, 201);
    assert_eq!(last(), None, "nothing is said of who has blocked nobody");

    assert_eq!(change(&hub, &anna, "PUT", &own), (400, error("yourself")));
    assert_eq!(change(&hub, &anna, "DELETE", &who), (404, error("not_found")));
    assert_eq!(change(&hub, &anna, "PUT", &who).0, 204);
    until("told", || last() == Some(told(&own, 1, &[&who])));
    // The blocked one is removed, and the instance is gone to him.
    until("removed", || node.state().removed.iter().any(|r| r.ends_with(&who)));
    assert_eq!(ask(&hub, &ben, &id), (404, error("not_found")));
    let list = Request::new("GET", "/v1/blocks").token(&anna);
    let blocked = json!({ "accounts": [{ "id": who, "name": "Ben" }] });
    assert_eq!(hub.send(list), (200, blocked));
    // Again: nothing new, and nobody is told over and over.
    let so_far = node.state().blocks.len();
    assert_eq!(change(&hub, &anna, "PUT", &who).0, 204);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(node.state().blocks.len(), so_far);
    // With each token, before the instance is opened.
    let opened = node.state().muted.len();
    node.state().blocks.clear();
    node.state().before = Some(Box::new({
        let state = node.shared();
        move || {
            assert!(
                !state.lock().unwrap().blocks.is_empty(),
                "told before the instance is opened"
            )
        }
    }));
    assert_eq!(ask(&hub, &anna, &id).0, 201);
    assert_eq!(last(), Some(told(&own, 1, &[&who])));
    assert_eq!(node.state().muted.len(), opened + 1);

    node.state().away = true;
    assert_eq!(change(&hub, &anna, "DELETE", &who).0, 204);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(last(), Some(told(&own, 1, &[&who])));
    node.state().away = false;
    until("told later", || last() == Some(told(&own, 2, &[])));
}

#[test]
fn a_block_while_a_node_opens_the_instance_is_not_lost() {
    let node = Node::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (own, anna) = hub.signed_in("Anna");
    let (who, _) = hub.signed_in("Ben");
    let id = open(&hub, &anna, "public");
    let block = format!(
        "PUT /v1/blocks/{who} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {anna}\r\nContent-Length: 0\r\n\r\n"
    );
    let address = hub.address;
    node.state().before = Some(Box::new(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(block.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 204"), "{answer}");
    }));
    assert_eq!(ask(&hub, &anna, &id).0, 201);
    let news = told(&own, 1, &[&who]);
    until("told", || node.state().blocks.contains(&news));
}

#[test]
fn the_library_blocks_lists_and_lifts() {
    let server = start();
    let (anna, ben) = (device(&server, "Anna"), device(&server, "Ben"));
    anna.register("Anna", &server.invite()).unwrap();
    let his = ben.register("Ben", &server.invite()).unwrap();
    assert_eq!(anna.blocked().unwrap(), []);
    assert_eq!(refused(anna.unblock(his.id)), "not_found");
    anna.block(his.id).unwrap();
    assert_eq!(anna.blocked().unwrap(), std::slice::from_ref(&his));
    let asked = anna.ask_friend("Ben").unwrap_err();
    assert_eq!(asked.to_string(), "you have blocked this account: lift that first");
    assert_eq!(refused(ben.ask_friend("Anna")), "not_found");
    anna.unblock(his.id).unwrap();
    assert_eq!(anna.blocked().unwrap(), []);
    ben.ask_friend("Anna").unwrap();
}

#[test]
fn a_real_node_keeps_the_two_apart_until_the_block_is_lifted() {
    let mut home = None;
    let hub = Server::start(|c| {
        let (node, settings) = Home::start(&civbb_hub::key(&c.data).unwrap());
        home = Some(node);
        c.nodes.push(settings);
    });
    let (own, anna) = hub.signed_in("Anna");
    let (his, ben) = hub.signed_in("Ben");
    let (_, cem) = hub.signed_in("Cem");
    let id = open(&hub, &cem, "public");
    let who = |id: &str| Identity(hex::array(id).unwrap());
    let meets = |link: &mut Link, other: &str| {
        let is = |e: &Event| matches!(e, Event::PlayerJoined { who: w, .. } if *w == who(other));
        wait_for(link, is);
    };
    let left = |e: &Event| matches!(e, Event::PlayerLeft(_));

    let mut a = joined(ticket(&hub, &anna, &id));
    let mut b = joined(ticket(&hub, &ben, &id));
    meets(&mut a, &his);
    meets(&mut b, &own);
    assert_eq!(change(&hub, &anna, "PUT", &his).0, 204);
    wait_for(&mut a, left);
    wait_for(&mut b, left);

    // He comes anew, then she does: the third player meets each of them, and they don't meet.
    drop(b);
    let mut b = joined(ticket(&hub, &ben, &id));
    drop(a);
    let mut a = joined(ticket(&hub, &anna, &id));
    let mut c = joined(ticket(&hub, &cem, &id));
    meets(&mut c, &his);
    meets(&mut c, &own);
    for (link, other) in [(&mut a, &his), (&mut b, &own)] {
        std::thread::sleep(Duration::from_millis(300));
        let met = std::iter::from_fn(|| link.poll())
            .find(|e| matches!(e, Event::PlayerJoined { who: w, .. } if *w == who(other)));
        assert!(met.is_none(), "{met:?}");
    }

    assert_eq!(change(&hub, &anna, "DELETE", &his).0, 204);
    meets(&mut a, &his);
    meets(&mut b, &own);
}
