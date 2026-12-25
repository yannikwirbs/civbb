//! `civbb-hub`: runs the hub (`serve`), makes invite codes for it (`invite`), gives an account to a new
//! device (`recover`) and shows its nodes whose tokens to take (`key`).

mod settings;

use std::process::ExitCode;

use civbb_hub::Hub;
use settings::Command;

const USAGE: &str = "usage:
  civbb-hub serve  [--config <hub.toml>] [--listen <addr:port>] [--host <name>] [--data <folder>]
  civbb-hub invite [--config <hub.toml>] [--data <folder>] [--days N]
  civbb-hub recover --name <account> --code <code> [--config <hub.toml>] [--data <folder>]
  civbb-hub key    [--config <hub.toml>] [--data <folder>]

serve answers the API on --listen (default 127.0.0.1:7780) in plain HTTP: put a proxy with TLS before it (README.md). --host is
the host, with its port unless 443, of the address clients use. The database lies in --data (default: hub in
%LOCALAPPDATA%\\CIVBB, on other systems in ~/.local/share/civbb). crates/hub/hub.example.toml lists the config file's settings;
flags win over them.

invite prints a new code that makes one account within --days (default 14). The hub may be running; both need the same --data.

recover helps somebody who lost the only device: it gives the account to the new device, which shows the code after asking for the
account by name, and removes all its other devices. Whoever says to have lost the account may lie: be sure who it is.

key prints the public key of the hub's join tokens, which its nodes need as hub_key in their settings.

serve starts this program once more for each uploaded package, as `civbb-hub check <memory> <seconds> <bytes>`: it reads the package
from its standard input.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("civbb-hub: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    match settings::command(args)?.ok_or(USAGE)? {
        Command::Invite { data, days } => println!("{}", civbb_hub::invite(&data, days)?),
        Command::Recover { data, name, code } => {
            civbb_hub::recover(&data, &name, &code).map_err(|e| match e {
                civbb_hub::Error::NotFound => format!("there is no account called {name:?}"),
                civbb_hub::Error::DeviceCode => {
                    format!("no device that asked for {name:?} shows this code, or its 15 minutes are over")
                }
                other => other.to_string(),
            })?;
            println!("{name} now has the device with this code and no other: it can sign in");
        }
        Command::Check { memory, seconds, bytes } => {
            println!("{}", civbb_hub::check(memory, seconds, bytes, std::io::stdin().lock()));
        }
        Command::Key { data } => println!("{}", civbb_hub::key(&data)?),
        Command::Serve(listen, config) => {
            let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
            runtime.block_on(async {
                let listener = tokio::net::TcpListener::bind(listen).await;
                let listener = listener.map_err(|e| format!("address {listen}: {e}"))?;
                if !listen.ip().is_loopback() {
                    eprintln!(
                        "civbb-hub: {listen} is no local address: tokens cross it unencrypted unless a proxy adds TLS"
                    );
                }
                for node in config.nodes.iter().filter(|n| !n.admin.ip().is_loopback()) {
                    eprintln!(
                        "civbb-hub: node {:?}: its admin token crosses the way to {} unencrypted",
                        node.name, node.admin
                    );
                }
                eprintln!(
                    "civbb-hub: listening on {}, clients use {}, data in {}",
                    listener.local_addr()?,
                    config.host,
                    config.data.display()
                );
                Hub::open(config)?.serve(listener).await?;
                Ok::<_, Box<dyn std::error::Error>>(())
            })?;
        }
    }
    Ok(())
}
