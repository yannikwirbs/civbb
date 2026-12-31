//! Hub, node and clients together (#274, ADR 0204): an instance opened over the hub's API, an account let in by a link, joins
//! with the hub's tokens, and every other way in refused; nodes that are full, away, restarted or set up wrongly; who is muted (ADR 0233).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use civbb_client::net::{Connect, Event, Line, Link, Place, ticket};
use civbb_hub::NodeConfig;
use civbb_node::manager::Limits;
use civbb_node::{Config, Node, admin};
use civbb_protocol::pose::Pose;
use civbb_protocol::token::{Claims, SigningKey, VerifyingKey};
use civbb_protocol::{Token, hex};
use serde_json::{Value, json};
use server::{Request, Server, text};

#[path = "../../hub/tests/client/mod.rs"]
#[allow(dead_code, reason = "the hub's own tests use the rest")]
pub(crate) mod server;

const WAIT: Duration = Duration::from_secs(20);
const ADMIN: &str = "0123456789abcdef0123456789abcdef";

/// A PC with a node for a hub: the addresses, the certificate and the files stay when the node starts anew.
pub(crate) struct Home {
    dir: PathBuf,
    listen: SocketAddr,
    admin: SocketAddr,
    /// The hub's public key, in its settings.
    hub: String,
    running: Option<(tokio::runtime::Runtime, Node)>,
}

impl Home {
    /// Starts a node of the hub with this key that takes `instances`.
    fn new(name: &str, hub: &str, instances: usize) -> Home {
        let dir = std::env::temp_dir().join(format!("civbb-home-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let mut home = Home {
            dir,
            listen: "127.0.0.1:0".parse().expect("an address"),
            admin: "127.0.0.1:0".parse().expect("an address"),
            hub: hub.into(),
            running: None,
        };
        home.start(instances);
        let certificate = home.running.as_ref().expect("started").1.certificate.clone();
        std::fs::write(home.dir.join("node.der"), certificate).expect("written");
        std::fs::write(home.dir.join("node.token"), format!("{ADMIN}\n")).expect("written");
        home
    }

    pub(crate) fn start(&mut self, instances: usize) {
        let runtime = tokio::runtime::Runtime::new().expect("tokio");
        let node = runtime.block_on(async {
            let key = hex::array(&self.hub).and_then(|k| VerifyingKey::from_bytes(&k).ok());
            let start = Instant::now();
            let node = loop {
                let config = Config {
                    listen: self.listen,
                    identity: Some(self.dir.join("node.pem")),
                    hub: Some(key.expect("a key")),
                    limits: Limits {
                        instances,
                        ..Limits::default()
                    },
                    ..Config::default()
                };
                match Node::start(config) {
                    Ok(node) => break node,
                    // The one before still says goodbye on its socket.
                    Err(e) => assert!(start.elapsed() < WAIT, "{e}"),
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            };
            // A port of its own at first, the same one for a node that starts again.
            let start = Instant::now();
            let listener = loop {
                match tokio::net::TcpListener::bind(self.admin).await {
                    Ok(listener) => break listener,
                    Err(e) => assert!(start.elapsed() < WAIT, "the admin port: {e}"),
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            };
            self.admin = listener.local_addr().expect("the admin port");
            tokio::spawn(admin::serve(
                listener,
                node.manager.clone(),
                ADMIN.into(),
                String::new(),
            ));
            node
        });
        self.listen = node.addr;
        self.running = Some((runtime, node));
    }

    pub(crate) fn stop(&mut self) {
        if let Some((_runtime, node)) = self.running.take() {
            node.close();
        }
    }

    fn open(&self) -> usize {
        self.running.as_ref().expect("running").1.manager.instances().len()
    }

    /// What the hub's settings say about it.
    fn settings(&self, name: &str) -> NodeConfig {
        NodeConfig {
            name: name.into(),
            address: self.listen.to_string(),
            admin: self.admin,
            token_file: self.dir.join("node.token"),
            certificate: self.dir.join("node.der"),
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        self.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A hub with nodes that take so many instances each.
fn start(test: &str, instances: &[usize]) -> (Server, Vec<Home>) {
    start_with(test, instances, |_| ())
}

pub(crate) fn start_with(
    test: &str,
    instances: &[usize],
    change: impl FnOnce(&mut civbb_hub::Config),
) -> (Server, Vec<Home>) {
    let mut homes = Vec::new();
    let hub = Server::start(|config| {
        change(config);
        let key = civbb_hub::key(&config.data).expect("a key");
        for (i, &n) in instances.iter().enumerate() {
            homes.push(Home::new(&format!("{test}-{i}"), &key, n));
            config.nodes.push(homes[i].settings(&format!("node {i}")));
        }
    });
    (hub, homes)
}

fn open(hub: &Server, token: &str) -> (u16, Value) {
    hub.send(
        Request::new("POST", "/v1/instances")
            .token(token)
            .body(json!({ "max_players": 9 })),
    )
}

fn opened(hub: &Server, token: &str) -> String {
    let (status, instance) = open(hub, token);
    assert_eq!(status, 201, "{instance}");
    text(&instance["id"])
}

/// What the hub answers to who wants to join.
fn ask(hub: &Server, token: &str, id: &str) -> (u16, Value) {
    hub.send(Request::new("POST", "/v1/instances/{id}/tokens").token(token).id(id))
}

fn ticket(hub: &Server, token: &str, id: &str) -> Connect {
    let (status, answer) = ask(hub, token, id);
    assert_eq!(status, 201, "{answer}");
    ticket::parse(&answer.to_string()).expect("a ticket")
}

fn token(to: &Connect) -> Token {
    match to.place {
        Place::Token(token) => token,
        Place::Instance(_) => panic!("no token"),
    }
}

fn wait_for(link: &mut Link, until: impl Fn(&Event) -> bool) -> Event {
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

fn joined(to: Connect) -> Link {
    let mut link = Link::connect(to).expect("a network thread");
    wait_for(&mut link, |e| matches!(e, Event::Joined { .. }));
    link
}

fn ended(link: &mut Link) -> String {
    match wait_for(link, |e| matches!(e, Event::Ended(_))) {
        Event::Ended(why) => why,
        other => panic!("{other:?}"),
    }
}

fn error(code: &str) -> Value {
    json!({ "error": code })
}

#[test]
fn two_accounts_join_with_tokens_and_every_other_token_is_refused() {
    let (hub, homes) = start("tokens", &[2, 2]);
    let (_, anna) = hub.signed_in("Anna");
    let (_, ben) = hub.signed_in("Ben");
    let id = opened(&hub, &anna);

    // To Ben the instance does not exist until a link brings him in.
    assert_eq!(ask(&hub, &ben, &id), (404, error("not_found")));
    let link = Request::new("POST", "/v1/instances/{id}/links").token(&anna).id(&id);
    let (status, link) = hub.send(link.body(json!({ "uses": 1, "expires_in": 60 })));
    assert_eq!(status, 201, "{link}");
    let enter = |code: &str| {
        let body = json!({ "code": code });
        hub.send(Request::new("POST", "/v1/guests").token(&ben).body(body))
    };
    assert_eq!(enter("0000-0000-0000-0000"), (403, error("link")));
    let (status, instance) = enter(&text(&link["code"]));
    assert_eq!((status, &instance["owner"]["name"]), (200, &json!("Anna")));
    let list = hub.send(Request::new("GET", "/v1/instances").token(&ben)).1;
    assert_eq!(list["instances"], json!([instance]));

    let (first, second) = (ticket(&hub, &anna, &id), ticket(&hub, &ben, &id));
    let mut a = joined(first.clone());
    let mut b = joined(second.clone());
    wait_for(&mut a, |e| matches!(e, Event::PlayerJoined { .. }));
    wait_for(&mut b, |e| matches!(e, Event::PlayerJoined { .. }));

    // The hub's own key, from its file, for tokens that the hub would not sign.
    let key = std::fs::read_to_string(hub.data.join("join.key")).expect("the key's file");
    let key = SigningKey::from_bytes(&hex::array(&key).expect("a key"));
    let claims = |to: &Connect| token(to).verify(&key.verifying_key()).expect("the hub's");
    let with = |token: Token| Connect {
        place: Place::Token(token),
        ..first.clone()
    };
    let fresh = ticket(&hub, &anna, &id);
    let mut altered = token(&fresh);
    altered.0[50] ^= 1;
    let expired = Claims {
        expires: 1,
        ..claims(&ticket(&hub, &anna, &id))
    };
    let elsewhere = Connect {
        addr: homes[1].listen,
        certificate: std::fs::read(homes[1].dir.join("node.der")).expect("a certificate"),
        ..ticket(&hub, &anna, &id)
    };
    let number = claims(&fresh).instance;
    for (what, to) in [
        ("used", second),
        ("altered", with(altered)),
        ("expired", with(expired.sign(&key))),
        ("for the other node", elsewhere),
        (
            "none at all",
            Connect {
                place: number.into(),
                ..first.clone()
            },
        ),
    ] {
        let why = ended(&mut Link::connect(to).expect("a network thread"));
        assert!(why.contains("new join token"), "{what}: {why}");
    }
    // It takes over from Anna's first.
    let mut a = joined(fresh);

    // Only the owner closes it. Who is in it is told, and nobody comes back.
    let close = |token| hub.send(Request::new("DELETE", "/v1/instances/{id}").token(token).id(&id));
    assert_eq!(close(&ben), (404, error("not_found")));
    assert_eq!(close(&anna).0, 204);
    for link in [&mut a, &mut b] {
        let why = ended(link);
        assert!(why.contains("closed"), "{why}");
    }
    assert_eq!(ask(&hub, &ben, &id), (404, error("not_found")));
    assert_eq!(homes[0].open(), 0);
}

#[test]
fn a_lost_connection_comes_back_without_a_token_until_the_account_joins_elsewhere() {
    let (hub, homes) = start("back", &[1]);
    let (_, anna) = hub.signed_in("Anna");
    let id = opened(&hub, &anna);
    let you = |link: &mut Link| match wait_for(link, |e| matches!(e, Event::Joined { .. })) {
        Event::Joined { you } => you,
        other => panic!("{other:?}"),
    };
    let cut = Arc::new(AtomicBool::new(false));
    let to = Connect {
        addr: crate::reconnect::line(homes[0].listen, cut.clone()),
        ..ticket(&hub, &anna, &id)
    };
    let mut first = Link::connect(to).expect("a network thread");
    let was = you(&mut first);
    cut.store(true, Relaxed);
    wait_for(&mut first, |e| matches!(e, Event::Lost(_)));
    cut.store(false, Relaxed);
    assert_eq!(you(&mut first), was);

    // Another PC of hers takes the player over; the first stays out, or each would throw the other out for ever.
    let mut second = Link::connect(ticket(&hub, &anna, &id)).expect("a network thread");
    assert_eq!(you(&mut second), was);
    let why = ended(&mut first);
    assert!(why.contains("somewhere else"), "{why}");
}

#[test]
fn a_node_that_starts_anew_takes_no_old_token_and_gets_its_instances_back() {
    let (hub, mut homes) = start("restart", &[2]);
    let (_, anna) = hub.signed_in("Anna");
    let id = opened(&hub, &anna);
    let mut inside = joined(ticket(&hub, &anna, &id));
    let unused = ticket(&hub, &anna, &id);
    homes[0].stop();
    wait_for(&mut inside, |e| matches!(e, Event::Lost(_)));
    assert_eq!(ask(&hub, &anna, &id), (502, error("node_unreachable")));

    homes[0].start(2);
    assert_eq!(homes[0].open(), 0);
    // Its seat is gone with the node that was, and its token is used up.
    let why = ended(&mut inside);
    assert!(why.contains("new join token"), "{why}");
    let why = ended(&mut Link::connect(unused).expect("a network thread"));
    assert!(why.contains("new join token"), "{why}");
    joined(ticket(&hub, &anna, &id));
    let instances = homes[0].running.as_ref().expect("running").1.manager.instances();
    assert_eq!((instances.len(), instances[0].max_players), (1, 9));
}

#[test]
fn why_no_node_takes_an_instance_reaches_the_caller() {
    let (hub, mut homes) = start("full", &[1, 1]);
    let (_, anna) = hub.signed_in("Anna");
    let (_, ben) = hub.signed_in("Ben");
    let ids = [opened(&hub, &anna), opened(&hub, &anna)];
    assert_eq!(
        (homes[0].open(), homes[1].open()),
        (1, 1),
        "the next node when the first is full"
    );
    assert_eq!(open(&hub, &anna), (503, error("node_full")));
    // An open instance is joined on a full node as well.
    assert_eq!(ask(&hub, &anna, &ids[0]).0, 201);

    // Of the refused ones nothing is left that would count.
    let close = |id| {
        hub.send(Request::new("DELETE", "/v1/instances/{id}").token(&anna).id(id))
            .0
    };
    assert_eq!((close(&ids[0]), close(&ids[1])), (204, 204));
    opened(&hub, &ben);
    opened(&hub, &ben);
    homes.iter_mut().for_each(Home::stop);
    assert_eq!(open(&hub, &anna), (502, error("node_unreachable")));
    let list = hub.send(Request::new("GET", "/v1/instances").token(&anna)).1;
    assert_eq!(list["instances"], json!([]));
}

#[test]
fn a_deleted_accounts_instance_closes_with_everybody_in_it() {
    let (hub, homes) = start("deleted", &[2]);
    let (_, anna) = hub.signed_in("Anna");
    let (_, ben) = hub.signed_in("Ben");
    let (hers, his) = (opened(&hub, &anna), opened(&hub, &ben));
    let mut inside = joined(ticket(&hub, &anna, &hers));
    let unused = ticket(&hub, &anna, &hers);
    let _stays = joined(ticket(&hub, &ben, &his));
    assert_eq!(hub.send(Request::new("DELETE", "/v1/account").token(&anna)).0, 204);
    let why = ended(&mut inside);
    assert!(why.contains("closed"), "{why}");
    ended(&mut Link::connect(unused).expect("a network thread"));
    let instances = homes[0].running.as_ref().expect("running").1.manager.instances();
    assert_eq!((instances.len(), instances[0].players), (1, 1), "Ben's stays");
}

#[test]
fn an_instance_closes_when_everybody_has_left() {
    let (hub, homes) = start_with("empty", &[2], |c| c.empty = Duration::from_secs(2));
    let (_, anna) = hub.signed_in("Anna");
    let id = opened(&hub, &anna);
    opened(&hub, &anna);
    let inside = joined(ticket(&hub, &anna, &id));
    let gone = |left: usize| {
        let start = Instant::now();
        while homes[0].open() > left {
            assert!(start.elapsed() < WAIT, "still open");
            std::thread::sleep(Duration::from_millis(20));
        }
        let list = hub.send(Request::new("GET", "/v1/instances").token(&anna)).1;
        assert_eq!(list["instances"].as_array().map(Vec::len), Some(left));
    };
    // Nobody ever joined the other one. This one stays for as long as somebody is there.
    gone(1);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(homes[0].open(), 1);
    drop(inside);
    gone(0);
    assert_eq!(ask(&hub, &anna, &id), (404, error("not_found")));
}

#[test]
fn a_node_that_takes_another_hubs_tokens_gets_no_instance() {
    let mut homes = Vec::new();
    let hub = Server::start(|config| {
        let other = SigningKey::from_bytes(&[9; 32]).verifying_key();
        homes.push(Home::new("wrong", &hex::encode(other.as_bytes()), 2));
        config.nodes.push(homes[0].settings("node"));
    });
    let (_, anna) = hub.signed_in("Anna");
    assert_eq!(open(&hub, &anna), (500, error("internal")));
    assert_eq!(homes[0].open(), 0);
}

/// Has `speaker` talk for a second, both standing in the same place: the frames `listener` got.
fn heard(listener: (&mut Link, &mut Line), speaker: (&mut Link, &mut Line)) -> usize {
    while listener.1.poll().is_some() {}
    let mut heard = 0;
    for seq in 0..50 {
        for link in [&*listener.0, &*speaker.0] {
            link.send(Pose::default());
        }
        speaker.1.send(seq, speaker.1.server_time(), vec![0x78; 80]);
        std::thread::sleep(Duration::from_millis(20));
        while listener.1.poll().is_some() {
            heard += 1;
        }
    }
    heard
}

/// The hub's word, by the owner, on whether anybody hears `account`.
fn mute(hub: &Server, method: &str, token: &str, id: &str, account: &str) {
    let mut request = Request::new(method, "/v1/instances/{id}/mutes/{account}")
        .token(token)
        .id(id);
    request.account = account;
    assert_eq!(hub.send(request).0, 204);
}

#[test]
fn a_muted_account_is_heard_by_nobody_after_a_rejoin_and_a_restart_too() {
    let (hub, mut homes) = start("muted", &[2]);
    let (_, anna) = hub.signed_in("Anna");
    let (who, ben) = hub.signed_in("Ben");
    let open = Request::new("POST", "/v1/instances")
        .token(&anna)
        .body(json!({ "type": "public" }));
    let id = text(&hub.send(open).1["id"]);
    // What this client sends it sends whether or not it is muted.
    let enter = |token: &str| {
        let mut link = joined(ticket(&hub, token, &id));
        let line = link.voice().expect("a line");
        (link, line)
    };
    let told = |link: &mut Link, muted| {
        wait_for(link, |e| matches!(e, Event::Muted(m) if *m == muted));
    };
    let (mut owner, mut ears) = enter(&anna);
    let (mut guest, mut mouth) = enter(&ben);
    assert!(heard((&mut owner, &mut ears), (&mut guest, &mut mouth)) > 25);
    mute(&hub, "PUT", &anna, &id, &who);
    told(&mut guest, true);
    assert_eq!(heard((&mut owner, &mut ears), (&mut guest, &mut mouth)), 0);

    drop((guest, mouth));
    let (mut guest, mut mouth) = enter(&ben);
    told(&mut guest, true);
    assert_eq!(heard((&mut owner, &mut ears), (&mut guest, &mut mouth)), 0);

    homes[0].stop();
    drop((guest, mouth, owner, ears));
    homes[0].start(2);
    let (mut guest, mut mouth) = enter(&ben);
    told(&mut guest, true);
    let (mut owner, mut ears) = enter(&anna);
    assert_eq!(heard((&mut owner, &mut ears), (&mut guest, &mut mouth)), 0);
    mute(&hub, "DELETE", &anna, &id, &who);
    told(&mut guest, false);
    assert!(heard((&mut owner, &mut ears), (&mut guest, &mut mouth)) > 25);
}
