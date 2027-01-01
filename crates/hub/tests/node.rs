//! A stand-in for a node's admin API, which does what a test tells it: what the hub asks, and when a node does not answer. The real
//! one is in `crates/client/tests/hub.rs`.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use civbb_hub::NodeConfig;
use serde_json::{Value, json};

/// What it has open and how it behaves.
#[derive(Default)]
pub struct State {
    /// The players of each open instance, by its number.
    pub open: BTreeMap<u64, u32>,
    /// The accounts it was asked to remove, after `<number>/` from one instance.
    pub removed: Vec<String>,
    /// Which accounts are in which instance, by its number; `None`: it is a node from before ADR 0228, which does not say.
    pub who: Option<Vec<(u64, String)>>,
    /// The `muted` of each request to open an instance, by its number.
    pub muted: Vec<(u64, Value)>,
    /// Each list of blocked accounts it was told, with the account's id.
    pub blocks: Vec<(String, Value)>,
    /// It takes requests and closes the connection without an answer.
    pub away: bool,
    /// It takes requests and answers none until this ends.
    pub holds: bool,
    /// What happens before it answers the next request that starts with [`State::before_of`].
    pub before: Option<Box<dyn FnOnce() + Send>>,
    /// `None`: a request to open an instance.
    pub before_of: Option<&'static str>,
    /// Each request as `METHOD path`, in the order they came in.
    pub asked: Vec<String>,
}

/// Runs until the test's process ends.
pub struct Node {
    pub config: NodeConfig,
    state: Arc<Mutex<State>>,
    files: PathBuf,
}

impl Node {
    pub fn start() -> Node {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "civbb-stub-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let files = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&files).unwrap();
        for file in ["token", "der"] {
            std::fs::write(files.join(file), "x").unwrap();
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let config = NodeConfig {
            name: "home".into(),
            address: "127.0.0.1:1".into(),
            admin: listener.local_addr().unwrap(),
            token_file: files.join("token"),
            certificate: files.join("der"),
        };
        let state = Arc::<Mutex<State>>::default();
        let shared = state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let shared = shared.clone();
                std::thread::spawn(move || answer(&mut stream.unwrap(), &shared));
            }
        });
        Node { config, state, files }
    }

    /// The same, for [`State::before`].
    pub fn shared(&self) -> Arc<Mutex<State>> {
        self.state.clone()
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.files);
    }
}

fn answer(stream: &mut TcpStream, state: &Mutex<State>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let (mut first, mut length) = (String::new(), 0);
    reader.read_line(&mut first).unwrap();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() < 3 {
            break;
        }
        if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap();
        }
    }
    let mut asked = vec![0; length];
    reader.read_exact(&mut asked).unwrap();
    let before = {
        let mut state = state.lock().unwrap();
        let request = first.rsplit_once(' ').map_or(&*first, |(request, _)| request);
        state.asked.push(request.into());
        let of = state.before_of.unwrap_or("PUT /instances/");
        state.before.take_if(|_| first.starts_with(of))
    };
    if let Some(before) = before {
        before();
    }
    let mut state = loop {
        let now = state.lock().unwrap();
        if !now.holds {
            break now;
        }
        drop(now);
        std::thread::sleep(Duration::from_millis(5));
    };
    if state.away {
        return;
    }
    let mut words = first.split(' ');
    let (method, path) = (words.next().unwrap(), words.next().unwrap());
    let number = path.strip_prefix("/instances/").and_then(|n| n.parse::<u64>().ok());
    let (status, body) = match (method, number) {
        ("PUT", Some(n)) => {
            state.open.entry(n).or_default();
            let asked: Value = serde_json::from_slice(&asked).unwrap();
            state.muted.push((n, asked["muted"].clone()));
            (200, json!({ "run": 1, "clock": 1 }).to_string())
        }
        ("DELETE", Some(n)) => (if state.open.remove(&n).is_some() { 204 } else { 404 }, String::new()),
        ("DELETE", None) => {
            let who = path.replacen("/instances/", "", 1).replacen("/players/", "/", 1);
            state.removed.push(who.trim_start_matches('/').into());
            (204, String::new())
        }
        ("GET", None) => {
            let all = state.open.iter().map(|(n, players)| {
                let mut one = json!({ "instance": n, "players": players, "max_players": 8, "address": "" });
                if let Some(who) = &state.who {
                    let accounts = who.iter().filter(|(i, _)| i == n).map(|(_, a)| a.as_str());
                    one["accounts"] = accounts.collect();
                }
                one
            });
            (200, all.collect::<serde_json::Value>().to_string())
        }
        ("PUT", None) if path.starts_with("/accounts/") && path.ends_with("/blocks") => {
            let account = path.replacen("/accounts/", "", 1).replacen("/blocks", "", 1);
            state.blocks.push((account, serde_json::from_slice(&asked).unwrap()));
            (204, String::new())
        }
        _ => panic!("{first}"),
    };
    let length = if status == 204 {
        String::new()
    } else {
        format!("Content-Length: {}\r\n", body.len())
    };
    let _ = write!(stream, "HTTP/1.1 {status} X\r\n{length}Connection: close\r\n\r\n{body}");
}
