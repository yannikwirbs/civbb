//! Who loses a device or deletes the account is out of others' instances too (#295, ADR 0223): at once, with whatever tokens there still
//! are, and later when the node was away. With a real node and the game's network thread.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use civbb_client::net::{Connect, Event, Link, ticket};
use civbb_hub::NodeConfig;
use civbb_node::{Config, admin};
use civbb_protocol::hex;
use civbb_protocol::token::VerifyingKey;
use serde_json::{Value, json};

use crate::client::{Device, Request, Server, text};
use crate::node::Node as Stub;

const ADMIN: &str = "0123456789abcdef0123456789abcdef";
const WAIT: Duration = Duration::from_secs(20);

/// A node for the hub that is started with the settings which `start` returns.
pub struct Home {
    files: PathBuf,
    node: civbb_node::Node,
    _runtime: tokio::runtime::Runtime,
}

impl Home {
    pub fn start(hub_key: &str) -> (Home, NodeConfig) {
        let files = std::env::temp_dir().join(format!("civbb-removal-{}-{}", std::process::id(), &hub_key[..8]));
        std::fs::create_dir_all(&files).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (node, admin) = runtime.block_on(async {
            let node = civbb_node::Node::start(Config {
                listen: "127.0.0.1:0".parse().unwrap(),
                hub: Some(VerifyingKey::from_bytes(&hex::array(hub_key).unwrap()).unwrap()),
                ..Config::default()
            })
            .unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            tokio::spawn(admin::serve(
                listener,
                node.manager.clone(),
                ADMIN.into(),
                String::new(),
            ));
            (node, address)
        });
        std::fs::write(files.join("token"), ADMIN).unwrap();
        std::fs::write(files.join("der"), &node.certificate).unwrap();
        let settings = NodeConfig {
            name: "home".into(),
            address: node.addr.to_string(),
            admin,
            token_file: files.join("token"),
            certificate: files.join("der"),
        };
        let home = Home {
            files,
            node,
            _runtime: runtime,
        };
        (home, settings)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        self.node.close();
        let _ = std::fs::remove_dir_all(&self.files);
    }
}

pub fn error(code: &str) -> Value {
    json!({ "error": code })
}

/// A new instance of the account with this session.
fn opened(hub: &Server, token: &str) -> String {
    let open = Request::new("POST", "/v1/instances").token(token).body(json!({}));
    let (status, instance) = hub.send(open);
    assert_eq!(status, 201, "{instance}");
    text(&instance["id"])
}

pub fn ask(hub: &Server, token: &str, id: &str) -> (u16, Value) {
    hub.send(Request::new("POST", "/v1/instances/{id}/tokens").token(token).id(id))
}

pub fn ticket(hub: &Server, token: &str, id: &str) -> Connect {
    let (status, answer) = ask(hub, token, id);
    assert_eq!(status, 201, "{answer}");
    ticket::parse(&answer.to_string()).unwrap()
}

/// Adds a device to the account called `name`: its session.
fn second_device(hub: &Server, token: &str, name: &str) -> String {
    let device = Device::new("second");
    let (status, shown) = hub.send(device.ask_for(name, &hub.challenge()));
    assert_eq!(status, 201, "{shown}");
    let add = Request::new("POST", "/v1/devices").token(token);
    assert_eq!(hub.send(add.body(json!({ "code": shown["code"] }))).0, 201);
    text(&hub.send(device.sign_in(&hub.challenge())).1["token"])
}

/// The id of the account's other device.
fn other_device(hub: &Server, token: &str) -> String {
    let all = hub.send(Request::new("GET", "/v1/devices").token(token)).1;
    let all = all["devices"].as_array().unwrap();
    text(&all.iter().find(|d| d["current"] == false).unwrap()["id"])
}

pub fn wait_for(link: &mut Link, until: impl Fn(&Event) -> bool) -> Event {
    let start = Instant::now();
    loop {
        match link.poll() {
            Some(e) if until(&e) => return e,
            Some(Event::Ended(why)) => panic!("ended: {why}"),
            _ => assert!(start.elapsed() < WAIT, "nothing in time"),
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub fn joined(to: Connect) -> Link {
    let mut link = Link::connect(to).unwrap();
    wait_for(&mut link, |e| matches!(e, Event::Joined { .. }));
    link
}

/// Why it is over. The hub's tokens and none else would let it in again.
pub fn refused(link: &mut Link) {
    let Event::Ended(why) = wait_for(link, |e| matches!(e, Event::Ended(_))) else {
        unreachable!()
    };
    assert!(why.contains("new join token"), "{why}");
}

pub fn until(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < WAIT, "{what}: not in time");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_removed_device_leaves_anothers_instance_and_stays_out() {
    let mut home = None;
    let hub = Server::start(|c| {
        let (node, settings) = Home::start(&civbb_hub::key(&c.data).unwrap());
        home = Some(node);
        c.nodes.push(settings);
    });
    let (_, anna) = hub.signed_in("Anna");
    let (_, stolen) = hub.signed_in("Ben");
    let id = opened(&hub, &anna);
    let link = Request::new("POST", "/v1/instances/{id}/links").token(&anna).id(&id);
    let link = hub.send(link.body(json!({ "uses": 1, "expires_in": 60 }))).1;
    let enter = Request::new("POST", "/v1/guests").token(&stolen);
    assert_eq!(hub.send(enter.body(json!({ "code": link["code"] }))).0, 200);
    let left = |e: &Event| matches!(e, Event::PlayerLeft { .. });

    let mut host = joined(ticket(&hub, &anna, &id));
    let mut thief = joined(ticket(&hub, &stolen, &id));
    let unused = ticket(&hub, &stolen, &id);
    let kept = second_device(&hub, &stolen, "Ben");
    let remove = Request::new("DELETE", "/v1/devices/{id}").token(&kept);
    assert_eq!(hub.send(remove.id(&other_device(&hub, &kept))).0, 204);
    refused(&mut thief);
    wait_for(&mut host, left);
    refused(&mut Link::connect(unused).unwrap());
    assert_eq!(ask(&hub, &stolen, &id), (401, error("session")));

    // The device that is left gets in and is left alone.
    let mut ben = joined(ticket(&hub, &kept, &id));
    std::thread::sleep(Duration::from_millis(500));
    let gone = std::iter::from_fn(|| ben.poll()).find(|e| matches!(e, Event::Lost(_) | Event::Ended(_)));
    assert!(gone.is_none(), "{gone:?}");
    let unused = ticket(&hub, &kept, &id);
    assert_eq!(hub.send(Request::new("DELETE", "/v1/account").token(&kept)).0, 204);
    refused(&mut ben);
    wait_for(&mut host, left);
    refused(&mut Link::connect(unused).unwrap());
}

#[test]
fn a_node_that_was_away_removes_an_account_when_it_is_back() {
    let node = Stub::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (_, anna) = hub.signed_in("Anna");
    let (id, ben) = hub.signed_in("Ben");
    opened(&hub, &anna);
    let wanted = |n: usize| node.state().removed.iter().filter(|a| **a == id).count() == n;

    node.state().away = true;
    let kept = second_device(&hub, &ben, "Ben");
    let remove = Request::new("DELETE", "/v1/devices/{id}").token(&kept);
    assert_eq!(hub.send(remove.id(&other_device(&hub, &kept))).0, 204);
    std::thread::sleep(Duration::from_millis(300));
    node.state().away = false;
    until("removed", || wanted(1));
    std::thread::sleep(Duration::from_millis(300));
    assert!(wanted(1), "once is enough");

    // The operator's command runs beside the hub.
    let device = Device::new("third");
    let shown = hub.send(device.ask_for("Ben", &hub.challenge())).1;
    civbb_hub::recover(&hub.data, "Ben", &text(&shown["code"])).unwrap();
    until("removed again", || wanted(2));
}

#[test]
fn a_device_that_is_removed_while_it_asks_gets_no_token() {
    let node = Stub::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (_, first) = hub.signed_in("Anna");
    let id = opened(&hub, &first);
    let kept = second_device(&hub, &first, "Anna");
    let other = other_device(&hub, &kept);
    let remove = format!(
        "DELETE /v1/devices/{other} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {kept}\r\n\r\n"
    );
    let address = hub.address;
    node.state().before = Some(Box::new(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(remove.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 204"), "{answer}");
    }));
    // The node's clock is read after it was told, so a token would count.
    assert_eq!(ask(&hub, &first, &id), (401, error("session")));
    assert_eq!(ask(&hub, &kept, &id).0, 201);
}
