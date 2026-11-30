//! `civbb-node`: runs a node with the instances named on the command line until the process is stopped.

use std::process::ExitCode;

use civbb_node::{Config, MAX_PLAYERS, Node};
use civbb_protocol::InstanceId;

const USAGE: &str = "usage:
  civbb-node serve [--listen <addr:port>] [--instance <id>]... [--max-players N] [--flight] [--cert <out.der>]

Listens on --listen (default 0.0.0.0:7777) with a fresh self-signed development certificate, written as DER to
--cert so clients can trust it, and opens each --instance (default 1) for up to --max-players (default 80).
--flight lets players fly (the client's test world allows it); without it the node drops flying movement.";

fn parse(args: &[String]) -> Result<(Config, Option<String>), String> {
    let mut config = Config {
        listen: "0.0.0.0:7777".parse().expect("a valid literal address"),
        instances: Vec::new(),
        max_players: MAX_PLAYERS,
        flight: false,
    };
    let mut cert = None;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--listen" => config.listen = value()?.parse().map_err(|e| format!("--listen: {e}"))?,
            "--instance" => config
                .instances
                .push(InstanceId(value()?.parse().map_err(|e| format!("--instance: {e}"))?)),
            "--max-players" => config.max_players = value()?.parse().map_err(|e| format!("--max-players: {e}"))?,
            "--cert" => cert = Some(value()?.clone()),
            "--flight" => config.flight = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if config.instances.is_empty() {
        config.instances.push(InstanceId(1));
    }
    Ok((config, cert))
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("serve") {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    }
    let (config, cert) = match parse(&args[1..]) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("civbb-node: {e}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let instances = config.instances.clone();
    let node = match Node::start(config) {
        Ok(node) => node,
        Err(e) => {
            eprintln!("civbb-node: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(path) = cert
        && let Err(e) = std::fs::write(&path, node.certificate.as_ref())
    {
        eprintln!("civbb-node: writing {path}: {e}");
        return ExitCode::FAILURE;
    }
    let ids: Vec<u64> = instances.iter().map(|i| i.0).collect();
    eprintln!("civbb-node: listening on {}, instances {ids:?}", node.addr);
    std::future::pending::<()>().await;
    ExitCode::SUCCESS
}
