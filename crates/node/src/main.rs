//! `civbb-node`: runs a node (`serve`) and manages a running one over its admin API.

mod settings;

use std::fs;
use std::io;
use std::path::Path;
use std::process::ExitCode;

use civbb_node::admin::{self, Instance, Open, Player};
use civbb_node::{Node, secret};
use settings::{Admin, Settings};

const USAGE: &str = "usage:
  civbb-node serve [--config <node.toml>] [--listen <addr:port>] [--instance <id>]... [--max-players N] [--flight]
                   [--items <folder>] [--identity <file.pem>] [--cert <out.der>]
  civbb-node instances                     [--config <node.toml>]
  civbb-node players <instance>            [--config <node.toml>]
  civbb-node open <instance> [--max-players N] [--config <node.toml>]
  civbb-node close <instance>              [--config <node.toml>]
  civbb-node metrics                       [--config <node.toml>]

serve listens on --listen (default 0.0.0.0:7777) with the self-signed certificate in --identity, which it makes at the first
start (default: node.pem in %LOCALAPPDATA%\\CIVBB, on other systems in ~/.local/share/civbb). That file also holds the
private key: give it to nobody. --cert writes the certificate alone, as DER, for clients to trust. The node opens each
--instance for up to --max-players (default 80); without a config file and --instance it opens instance 1. --flight lets
players fly (the client's test world allows it); without it the node drops flying movement. --items is a folder of
item packages (.civpkg), read at the start, which players may spawn; whoever plays on this PC may clear them all. Flags win over
the config file, whose settings crates/node/node.example.toml lists.

The other commands talk to the running node whose config file (default node.toml) has an [admin] section.";

type Error = Box<dyn std::error::Error>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("civbb-node: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), Error> {
    let Some((command, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    if command == "serve" {
        return serve(settings::serve(rest)?);
    }
    let call = settings::call(rest)?;
    let id = || call.instance.ok_or("which instance?");
    match command.as_str() {
        "instances" => {
            for i in json::<Vec<Instance>>(&ask(&call.admin, "GET", "/instances", None)?)? {
                println!(
                    "instance {}: {} of {} players, {}",
                    i.instance, i.players, i.max_players, i.address
                );
            }
        }
        "players" => {
            let path = format!("/instances/{}/players", id()?);
            for p in json::<Vec<Player>>(&ask(&call.admin, "GET", &path, None)?)? {
                let avatar = p.avatar.as_deref().unwrap_or("none");
                let account = p.account.map_or(String::new(), |a| format!(", account {a}"));
                println!(
                    "player {}: {}, {:.1} ms, avatar {avatar}{account}",
                    p.player, p.address, p.rtt_ms
                );
            }
        }
        "open" => {
            let open = Open {
                instance: id()?,
                max_players: call.max_players,
            };
            let i: Instance = json(&ask(&call.admin, "POST", "/instances", Some(&open))?)?;
            println!(
                "opened instance {} for {} players at {}",
                i.instance, i.max_players, i.address
            );
        }
        "close" => {
            ask(&call.admin, "DELETE", &format!("/instances/{}", id()?), None)?;
        }
        "metrics" => print!("{}", ask(&call.admin, "GET", "/metrics", None)?),
        other => return Err(format!("unknown command {other}\n{USAGE}").into()),
    }
    Ok(())
}

fn json<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, Error> {
    Ok(serde_json::from_str(text)?)
}

/// One request to the running node; an error unless it succeeds.
fn ask(admin: &Admin, method: &str, path: &str, body: Option<&Open>) -> Result<String, Error> {
    let file = admin.token_file.display();
    let token = fs::read_to_string(&admin.token_file).map_err(|e| format!("{file}: {e}"))?;
    let (status, body) = admin::request(admin.listen, token.trim(), method, path, body)
        .map_err(|e| format!("no answer from {}: {e}", admin.listen))?;
    match status {
        200..=299 => Ok(body),
        401 => Err(format!("the node does not take the token in {file}").into()),
        404 => Err("no such instance".into()),
        409 => Err("the instance exists already".into()),
        503 => Err("the node is full".into()),
        _ => Err(format!("the node answered {status}: {body}").into()),
    }
}

/// The admin token in `path`: 32 random bytes as hex, made at the first start and readable by its owner only.
fn token(path: &Path) -> io::Result<String> {
    let text = secret::kept(path, || {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(io::Error::other)?;
        Ok(civbb_protocol::hex::encode(&bytes))
    })?;
    match text.trim() {
        short if short.len() < 32 => Err(io::Error::other("a token needs at least 32 characters")),
        token => Ok(token.to_owned()),
    }
}

/// Waits for a signal that asks the program to stop: Ctrl-C, and on Unix SIGTERM, which `docker stop` sends. The handlers
/// are in place when this returns, not only once it is awaited. As process 1 of a container a program without them ignores
/// both signals.
#[cfg(unix)]
fn stop_signal() -> io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    })
}

/// Waits for Ctrl-C; the handler is in place when this returns.
#[cfg(windows)]
fn stop_signal() -> io::Result<impl Future<Output = ()>> {
    let mut interrupt = tokio::signal::windows::ctrl_c()?;
    Ok(async move {
        interrupt.recv().await;
    })
}

/// Runs a node until a signal stops it or its admin API fails.
fn serve(settings: Settings) -> Result<(), Error> {
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    if let Some(cores) = settings.limits.cores {
        runtime.worker_threads(cores.get());
    }
    runtime.enable_all().build()?.block_on(async {
        let ids = settings.instances.clone();
        let node = Node::start(settings.config()?)?;
        if let Some(path) = &settings.cert {
            fs::write(path, node.certificate.as_ref()).map_err(|e| format!("writing {}: {e}", path.display()))?;
        }
        // Before the line that says the node is ready, after which it may be stopped at any moment.
        let stop = stop_signal()?;
        let serving = async {
            let Some(admin) = &settings.admin else {
                eprintln!("civbb-node: listening on {}, instances {ids:?}", node.addr);
                return std::future::pending::<Result<(), Error>>().await;
            };
            let file = admin.token_file.display();
            let token = token(&admin.token_file).map_err(|e| format!("{file}: {e}"))?;
            let listener = (tokio::net::TcpListener::bind(admin.listen).await)
                .map_err(|e| format!("admin address {}: {e}", admin.listen))?;
            eprintln!(
                "civbb-node: listening on {}, instances {ids:?}, admin API on {} with the token in {file}",
                node.addr,
                listener.local_addr()?
            );
            let address = settings.public_address.clone().unwrap_or(node.addr.to_string());
            Ok(admin::serve(listener, node.manager.clone(), token, address).await?)
        };
        tokio::select! {
            end = serving => end,
            () = stop => {
                eprintln!("civbb-node: stopping");
                node.stop().await;
                Ok(())
            }
        }
    })
}
