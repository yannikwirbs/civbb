//! `civbb-hub`: runs the hub (`serve`) and makes invite codes for it (`invite`).

mod settings;

use std::process::ExitCode;

use civbb_hub::Hub;
use settings::Command;

const USAGE: &str = "usage:
  civbb-hub serve  [--config <hub.toml>] [--listen <addr:port>] [--host <name>] [--data <folder>]
  civbb-hub invite [--config <hub.toml>] [--data <folder>] [--days N]

serve answers the API on --listen (default 127.0.0.1:7780) in plain HTTP: put a proxy with TLS before it (README.md). --host is
the host, with its port unless 443, of the address clients use. The database lies in --data (default: hub in
%LOCALAPPDATA%\\CIVBB, on other systems in ~/.local/share/civbb). crates/hub/hub.example.toml lists the config file's settings;
flags win over them.

invite prints a new code that makes one account within --days (default 14). The hub may be running; both need the same --data.";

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
