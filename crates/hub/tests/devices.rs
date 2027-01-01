//! Devices of an account and its end (#277, ADR 0215): a code adds a device, removing one ends its sessions, the operator helps who
//! lost the only one, and what a deleted account leaves behind.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use civbb_hub::Error;
use serde_json::{Value, json};

use crate::client::{Device, HOST, Request, Server, text};
use crate::node::Node;
use crate::packages::{built, files, png};

fn error(code: &str) -> Value {
    json!({ "error": code })
}

/// The session's token of a device.
fn sign_in(hub: &Server, device: &Device) -> Result<String, Value> {
    match hub.send(device.sign_in(&hub.challenge())) {
        (201, session) => Ok(text(&session["token"])),
        (_, error) => Err(error),
    }
}

/// The code that `device` gets for the account called `name`.
fn code(hub: &Server, device: &Device, name: &str) -> String {
    // From an address of its own: each has only ten tries a minute.
    let from = format!("1.1.1.{}", device.name.len());
    let (status, answer) = hub.send(device.ask_for(name, &hub.challenge()).from(&from));
    assert_eq!(status, 201, "{answer}");
    text(&answer["code"])
}

fn add(hub: &Server, token: &str, code: &str) -> (u16, Value) {
    hub.send(
        Request::new("POST", "/v1/devices")
            .token(token)
            .body(json!({ "code": code })),
    )
}

fn list(hub: &Server, token: &str) -> Vec<Value> {
    let (status, all) = hub.send(Request::new("GET", "/v1/devices").token(token));
    assert_eq!(status, 200, "{all}");
    all["devices"].as_array().unwrap().clone()
}

fn remove(hub: &Server, token: &str, id: &Value) -> (u16, Value) {
    let id = text(id);
    hub.send(Request::new("DELETE", "/v1/devices/{id}").token(token).id(&id))
}

fn delete_account(hub: &Server, token: &str) -> (u16, Value) {
    hub.send(Request::new("DELETE", "/v1/account").token(token))
}

fn account(hub: &Server, token: &str) -> (u16, Value) {
    hub.send(Request::new("GET", "/v1/account").token(token))
}

/// Waits for what the hub does by itself.
fn until(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}: not in time");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_second_device_is_added_and_the_first_one_removed() {
    let hub = Server::start(|_| ());
    let (anna_id, first) = hub.signed_in("Anna");
    let new = Device::new("new");
    assert_eq!(sign_in(&hub, &new), Err(error("unknown_device")));
    let code = code(&hub, &new, "anna");
    assert_eq!(
        sign_in(&hub, &new),
        Err(error("unknown_device")),
        "a code alone is nothing"
    );
    let (status, added) = add(&hub, &first, &code);
    assert_eq!((status, &added["current"]), (201, &json!(false)), "{added}");
    assert_eq!(add(&hub, &first, &code), (403, error("device_code")), "used");

    let second = sign_in(&hub, &new).unwrap();
    assert_eq!(
        account(&hub, &second),
        (200, json!({ "id": anna_id, "name": "Anna", "hidden": false }))
    );
    let all = list(&hub, &second);
    let (mine, others): (Vec<_>, Vec<_>) = all.into_iter().partition(|d| d["current"] == true);
    assert_eq!((mine.len(), others.len(), &mine[0]["id"]), (1, 1, &added["id"]));

    // The first one's session ends with it, and its key signs nobody in.
    assert_eq!(remove(&hub, &second, &others[0]["id"]).0, 204);
    assert_eq!(account(&hub, &first), (401, error("session")));
    assert_eq!(sign_in(&hub, &Device::new("Anna")), Err(error("unknown_device")));
    assert_eq!(remove(&hub, &second, &others[0]["id"]), (404, error("not_found")));
    assert_eq!(remove(&hub, &second, &added["id"]), (409, error("last_device")));
    assert_eq!(list(&hub, &second).len(), 1);
}

#[test]
fn a_device_joins_only_the_account_it_named_with_its_own_key() {
    let hub = Server::start(|_| ());
    let (_, anna) = hub.signed_in("Anna");
    let (_, ben) = hub.signed_in("Ben");
    let new = Device::new("new");

    // Who reads the code off somebody's screen gets nothing by it, and others' devices are not there for him.
    let shown = code(&hub, &new, "Anna");
    assert_eq!(add(&hub, &ben, &shown), (403, error("device_code")));
    let hers = list(&hub, &anna)[0]["id"].clone();
    assert_eq!(remove(&hub, &ben, &hers), (404, error("not_found")));
    // No key without its owner's signature, over this purpose and this name.
    let challenge = hub.challenge();
    let mut others = new.ask_for("Anna", &challenge);
    others.body.as_mut().unwrap()["public_key"] = Device::new("Cem").public_key().into();
    let mut renamed = new.ask_for("Anna", &challenge);
    renamed.body.as_mut().unwrap()["name"] = "Ben".into();
    let mut login = new.ask_for("Anna", &challenge);
    login.body.as_mut().unwrap()["signature"] = new.sign(&["civbb-hub sign in v1", HOST, &challenge]).into();
    for request in [others, renamed, login] {
        assert_eq!(hub.send(request), (401, error("signature")));
    }
    assert_eq!(hub.send(new.ask_for("Anna", "")), (401, error("challenge")));
    assert_eq!(hub.send(new.ask_for("A\nb", &challenge)), (400, error("name")));
    // It is not told that there is no such account.
    code(&hub, &Device::new("Cem"), "Nobody");
    let has_one = Device::new("Ben").ask_for("Anna", &hub.challenge());
    assert_eq!(hub.send(has_one), (409, error("device_taken")));

    // Guessing ends soon, for everybody with a session of the account.
    for _ in 0..10 {
        assert_eq!(add(&hub, &anna, "0000-0000"), (403, error("device_code")));
    }
    assert_eq!(add(&hub, &anna, &shown), (429, error("rate")));
}

#[test]
fn the_operator_gives_a_lost_account_to_a_new_device() {
    let hub = Server::start(|_| ());
    let (anna_id, old) = hub.signed_in("Anna");
    let new = Device::new("new");
    let shown = code(&hub, &new, "Anna");
    for (name, code) in [("Ann", shown.as_str()), ("Anna", "0000-0000")] {
        let wrong = civbb_hub::recover(&hub.data, name, code);
        assert!(matches!(wrong, Err(Error::NotFound | Error::DeviceCode)), "{wrong:?}");
    }
    assert_eq!(account(&hub, &old).0, 200);
    civbb_hub::recover(&hub.data, "anna", &shown).unwrap();
    assert_eq!(account(&hub, &old), (401, error("session")));
    assert_eq!(sign_in(&hub, &Device::new("Anna")), Err(error("unknown_device")));
    let token = sign_in(&hub, &new).unwrap();
    assert_eq!(account(&hub, &token).1["id"], anna_id);
    assert_eq!(list(&hub, &token).len(), 1);
}

#[test]
fn a_deleted_account_takes_its_friends_and_packages_along() {
    let hub = Server::start(|_| ());
    let (_, anna) = hub.signed_in("Anna");
    let (_, ben) = hub.signed_in("Ben");
    let ask = |token, name| {
        let ask = Request::new("POST", "/v1/friends").token(token);
        hub.send(ask.body(json!({ "name": name })))
    };
    ask(&anna, "Ben");
    assert_eq!(ask(&ben, "Anna").1["state"], "friends");
    let (hers, both) = (built(&[png(16, 1)]), built(&[png(16, 2)]));
    for (token, file) in [(&anna, &hers), (&anna, &both), (&ben, &both)] {
        let (status, stored) = hub.send(Request::new("POST", "/v1/packages").token(token).file(file));
        assert_eq!(status, 201, "{stored}");
    }
    assert_eq!(files(&hub), (2, 0));

    // One more is on its way: it ends as the session does, and leaves nothing.
    let late = built(&[png(16, 3)]);
    let mut half = TcpStream::connect(hub.address).unwrap();
    let head = format!(
        "POST /v1/packages HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {anna}\r\n\
         Content-Length: {}\r\n\r\n",
        late.len()
    );
    half.write_all(head.as_bytes()).unwrap();
    half.write_all(&late[..late.len() / 2]).unwrap();
    until("the upload begins", || files(&hub).1 == 1);

    assert_eq!(delete_account(&hub, &anna), (204, Value::Null));
    assert_eq!(files(&hub).0, 1, "Ben has the other");
    half.write_all(&late[late.len() / 2..]).unwrap();
    let mut answer = String::new();
    half.read_to_string(&mut answer).unwrap();
    assert!(answer.ends_with("{\"error\":\"session\"}"), "{answer}");
    assert_eq!(files(&hub), (1, 0));

    for refused in [account(&hub, &anna), delete_account(&hub, &anna)] {
        assert_eq!(refused, (401, error("session")));
    }
    assert_eq!(sign_in(&hub, &Device::new("Anna")), Err(error("unknown_device")));
    let friends = hub.send(Request::new("GET", "/v1/friends").token(&ben)).1;
    assert_eq!(friends["friends"], json!([]));
    // Nobody passes for her.
    assert_eq!(ask(&ben, "Anna"), (404, error("not_found")));
    let eve = Device::new("ANNA").register(&hub.invite(), &hub.challenge());
    assert_eq!(hub.send(eve), (409, error("name_taken")));
}

#[test]
fn deleting_an_account_waits_for_no_node() {
    let node = Node::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let tokens = ["Anna", "Ben", "Cem"].map(|name| hub.signed_in(name).1);
    for token in &tokens {
        let open = Request::new("POST", "/v1/instances").token(token);
        assert_eq!(hub.send(open.body(json!({}))).0, 201);
    }
    node.state().holds = true;
    // The hub gives a node 3 s: if it waited, none of these would be faster. One alone may be slow for other reasons.
    let took = tokens.each_ref().map(|token| {
        let start = Instant::now();
        assert_eq!(delete_account(&hub, token).0, 204);
        start.elapsed()
    });
    assert!(took.iter().any(|t| *t < Duration::from_secs(3)), "{took:?}");
    assert_eq!(node.state().open.len(), 3, "it has answered nothing");
    node.state().holds = false;
    until("all are closed", || node.state().open.is_empty());
}

#[test]
fn a_node_that_is_away_closes_a_deleted_accounts_instances_when_it_is_back() {
    let node = Node::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (_, anna) = hub.signed_in("Anna");
    let (_, ben) = hub.signed_in("Ben");
    for token in [&anna, &anna, &ben] {
        let open = Request::new("POST", "/v1/instances").token(token);
        assert_eq!(hub.send(open.body(json!({}))).0, 201);
    }
    assert_eq!(node.state().open.len(), 3);
    node.state().away = true;
    assert_eq!(delete_account(&hub, &anna).0, 204);
    // A hub that starts anew in between knows it still.
    let data = hub.data.clone();
    let second = Server::start(|c| {
        c.data = data;
        c.nodes.push(node.config.clone());
    });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(node.state().open.len(), 3);
    node.state().away = false;
    until("two are closed", || node.state().open.len() == 1);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(node.state().open.len(), 1, "Ben's stays");
    drop(second);
}

#[test]
fn who_deletes_an_account_while_the_hub_closes_another_instance_has_its_own_closed_first() {
    let node = Node::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (id, anna) = hub.signed_in("Anna");
    let (_, ben) = hub.signed_in("Ben");
    let [hers, _] = [&anna, &ben].map(|token| {
        let open = Request::new("POST", "/v1/instances").token(token);
        let (status, body) = hub.send(open.body(json!({})));
        assert_eq!(status, 201);
        text(&body["id"])
    });
    // The hub has read what is to close when it asks the node, and reads whom to remove after the answer.
    let delete =
        format!("DELETE /v1/account HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {anna}\r\n\r\n");
    let address = hub.address;
    let mut state = node.state();
    state.before_of = Some("DELETE /instances/");
    state.before = Some(Box::new(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(delete.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 204"), "{answer}");
    }));
    drop(state);
    // Ben's goes with his account, which leaves its closing to the hub.
    assert_eq!(delete_account(&hub, &ben).0, 204);
    until("Anna is removed", || node.state().removed.contains(&id));
    let asked = node.state().asked.clone();
    let place = |start: &str, end: &str| asked.iter().position(|a| a.starts_with(start) && a.ends_with(end));
    let hers = u64::from_str_radix(&hers, 16).unwrap();
    let closed = place("DELETE /instances/", &format!("/instances/{hers}"));
    let removed = place("DELETE /players/", &id);
    assert!(closed.is_some() && closed < removed, "{asked:?}");
}
