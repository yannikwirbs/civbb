//! The node's manager (#189, ADR 0157): limits on instances, players and egress refuse what is past them, closing an
//! instance tells its players, the admin API wants its token, and the metrics move under a session.

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::client::{Client, WAIT, send_until_acked};
use civbb_node::admin::{self, Instance, Open, Player};
use civbb_node::manager::{Limits, OpenError};
use civbb_node::{Config, Node};
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::{AvatarId, ClientControl, InstanceId, Refusal, ServerControl, VERSION};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

fn node(limits: Limits) -> Node {
    Node::start(Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        limits,
        ..Config::default()
    })
    .expect("node starts")
}

/// Connects, asks to join `instance` and returns the answer.
async fn ask_to_join(node: &Node, instance: u64) -> (Client, ServerControl) {
    let mut c = Client::connect(node).await;
    c.send(ClientControl::Hello {
        version: VERSION,
        build: "test".into(),
    })
    .await;
    c.expect(ServerControl::Welcome { version: VERSION }).await;
    let answer = join(&mut c, instance).await;
    (c, answer)
}

async fn join(c: &mut Client, instance: u64) -> ServerControl {
    let instance = InstanceId(instance);
    c.send(ClientControl::Join { instance, key: c.key }).await;
    c.next().await.expect("an answer to the join")
}

const FULL: ServerControl = ServerControl::Refused { reason: Refusal::Full };

#[tokio::test]
async fn instances_and_players_past_the_limits_are_refused() {
    let node = node(Limits {
        instances: 3,
        players: 2,
        egress: None,
        ..Limits::default()
    });
    let m = &node.manager;
    assert_eq!(m.open(InstanceId(1), None), Err(OpenError::Exists));
    assert_eq!(m.open(InstanceId(2), Some(1)).expect("room").max_players, 1);
    assert_eq!(m.open(InstanceId(3), Some(1000)).expect("room").max_players, 80);
    assert_eq!(m.open(InstanceId(4), None), Err(OpenError::Full));
    assert!(m.close(InstanceId(3)).await);
    assert!(!m.close(InstanceId(3)).await, "closed already");
    m.open(InstanceId(4), None).expect("closing made room");

    // Two players fill the node, whatever room its instances have. A refused client may try again.
    let (mut a, answer) = ask_to_join(&node, 1).await;
    assert!(matches!(answer, ServerControl::Joined { .. }), "{answer:?}");
    let (mut b, answer) = ask_to_join(&node, 2).await;
    assert!(matches!(answer, ServerControl::Joined { .. }), "{answer:?}");
    let (mut c, answer) = ask_to_join(&node, 1).await;
    assert_eq!(answer, FULL);
    assert_eq!(m.open(InstanceId(5), None), Err(OpenError::Full));
    let players = |i: usize| m.instances()[i].players;
    assert_eq!((players(0), players(1), players(2)), (1, 1, 0));

    // B's instance closes: B is told, and its seat is free once its connection ended.
    assert!(m.close(InstanceId(2)).await);
    let reason = Refusal::Closed;
    b.expect(ServerControl::Refused { reason }).await;
    assert_eq!(b.next().await, None);
    let answer = tokio::time::timeout(WAIT, async {
        loop {
            match join(&mut c, 1).await {
                FULL => tokio::time::sleep(Duration::from_millis(20)).await,
                answer => return answer,
            }
        }
    });
    let answer = answer.await.expect("a free seat");
    assert!(matches!(answer, ServerControl::Joined { .. }), "{answer:?}");
    assert!(matches!(a.next().await, Some(ServerControl::PlayerJoined { .. })));
}

#[tokio::test]
async fn nobody_joins_while_more_goes_out_than_the_egress_limit() {
    let node = node(Limits {
        egress: Some(10),
        ..Limits::default()
    });
    let (a, _) = Client::join(&node).await;
    let (mut tx, pose) = (pose::Sender::default(), Pose::default());
    let refused = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            for _ in 0..10 {
                send_until_acked(&a, &mut tx, &pose).await;
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
            if let (_c, FULL) = ask_to_join(&node, 1).await {
                return;
            }
        }
    });
    refused.await.expect("the acknowledgements alone pass 10 B/s");
    assert_eq!(node.manager.open(InstanceId(2), None), Err(OpenError::Full));
}

/// A metric's value in Prometheus text.
fn metric(text: &str, name: &str) -> f64 {
    let line = text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(' '));
    line.and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("no {name} in\n{text}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_admin_api_manages_instances_and_its_metrics_move() {
    let node = node(Limits {
        instances: 2,
        ..Limits::default()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("port");
    let api = listener.local_addr().expect("address");
    let address = "play.example:7777".to_owned();
    tokio::spawn(admin::serve(
        listener,
        node.manager.clone(),
        TOKEN.into(),
        address.clone(),
    ));
    let ask = async |token: &'static str, method: &'static str, path: &'static str, body: Option<Open>| {
        tokio::task::spawn_blocking(move || admin::request(api, token, method, path, body.as_ref()))
            .await
            .expect("no panic")
            .expect("an answer")
    };
    let open = |instance| {
        Some(Open {
            instance,
            max_players: Some(5),
        })
    };

    for token in ["", "0123456789abcdef0123456789abcdeX", "0123456789abcdef"] {
        for path in ["/instances", "/metrics", "/nothing"] {
            assert_eq!(ask(token, "GET", path, None).await, (401, String::new()));
        }
        assert_eq!(ask(token, "POST", "/instances", open(9)).await.0, 401);
        assert_eq!(ask(token, "DELETE", "/instances/1", None).await.0, 401);
    }

    let (status, body) = ask(TOKEN, "POST", "/instances", open(9)).await;
    let want = Instance {
        instance: 9,
        players: 0,
        max_players: 5,
        address,
    };
    assert_eq!((status, serde_json::from_str(&body).ok()), (201, Some(want)));
    assert_eq!(ask(TOKEN, "POST", "/instances", open(9)).await, (409, "exists".into()));
    assert_eq!(ask(TOKEN, "POST", "/instances", open(10)).await, (503, "full".into()));

    // A session: one player with an avatar, poses and a message the node drops.
    let (_, before) = ask(TOKEN, "GET", "/metrics", None).await;
    let (mut a, id) = Client::join(&node).await;
    let avatar = AvatarId([0xab; 32]);
    a.send(ClientControl::Avatar { avatar }).await;
    let mut tx = pose::Sender::default();
    for _ in 0..5 {
        send_until_acked(&a, &mut tx, &Pose::default()).await;
    }
    a.conn.send_datagram(vec![0xff].into()).expect("datagram");
    // Traffic is counted once a second.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (_, after) = ask(TOKEN, "GET", "/metrics", None).await;
    let moved = |name: &str| metric(&after, name) - metric(&before, name);
    assert_eq!(moved("civbb_node_players"), 1.0);
    assert_eq!(metric(&after, "civbb_node_instances"), 2.0);
    assert_eq!(moved("civbb_node_dropped_total{reason=\"malformed\"}"), 1.0);
    assert!(moved("civbb_node_tick_seconds_count") >= 5.0);
    assert!(moved("civbb_node_sent_bytes_total") > 500.0);
    assert!(moved("civbb_node_received_bytes_total") > 500.0);

    let (_, players) = ask(TOKEN, "GET", "/instances/1/players", None).await;
    let players: Vec<Player> = serde_json::from_str(&players).expect("players");
    assert_eq!((players.len(), players[0].player), (1, id.0));
    assert_eq!(players[0].avatar.as_deref(), Some(&*"ab".repeat(32)));

    assert_eq!(ask(TOKEN, "DELETE", "/instances/1", None).await.0, 204);
    let reason = Refusal::Closed;
    a.expect(ServerControl::Refused { reason }).await;
    assert_eq!(ask(TOKEN, "DELETE", "/instances/1", None).await.0, 404);
    assert_eq!(ask(TOKEN, "GET", "/instances/1/players", None).await.0, 404);
}

/// Ends the process it holds when the test does.
struct Running(std::process::Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn the_command_line_manages_a_running_node() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("manager-cli");
    std::fs::create_dir_all(&dir).expect("directory");
    let _ = std::fs::remove_file(dir.join("node.token"));
    // A port that was free a moment ago: the commands read it from the file, so it cannot be 0.
    let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr());
    let admin: SocketAddr = port.expect("a free port");
    let config = format!(
        "listen = \"127.0.0.1:0\"\nidentity = \"node.pem\"\n[limits]\ninstances = 1\n[admin]\nlisten = \"{admin}\"\ntoken_file = \"node.token\"\n"
    );
    std::fs::write(dir.join("node.toml"), config).expect("config");
    let command = |args: &[&str]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_civbb-node"));
        c.args(args).current_dir(&dir);
        c
    };
    let serve = command(&["serve", "--config", "node.toml"])
        .stderr(Stdio::piped())
        .spawn();
    let mut node = Running(serve.expect("the node runs"));
    let mut line = String::new();
    let mut log = BufReader::new(node.0.stderr.take().expect("piped"));
    log.read_line(&mut line).expect("its first line");
    assert!(line.contains("admin API on"), "{line}");

    let run = |args: &[&str]| {
        let out = command(args).output().expect("runs");
        let text = String::from_utf8_lossy(if out.status.success() { &out.stdout } else { &out.stderr });
        (out.status.success(), text.trim().to_owned())
    };
    let (ok, text) = run(&["open", "7", "--max-players", "4"]);
    assert!(ok && text.starts_with("opened instance 7 for 4 players"), "{text}");
    assert_eq!(
        run(&["open", "7"]),
        (false, "civbb-node: the instance exists already".into())
    );
    assert_eq!(run(&["open", "8"]), (false, "civbb-node: the node is full".into()));
    let (ok, text) = run(&["instances"]);
    assert!(ok && text.starts_with("instance 7: 0 of 4 players"), "{text}");
    assert_eq!(run(&["players", "7"]), (true, String::new()));
    assert!(run(&["metrics"]).1.contains("civbb_node_instances 1"));
    assert_eq!(run(&["close", "7"]), (true, String::new()));
    assert_eq!(run(&["close", "7"]), (false, "civbb-node: no such instance".into()));
}
