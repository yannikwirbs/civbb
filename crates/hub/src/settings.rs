//! The binary's settings: the config file (`hub.example.toml` lists every key) and the command line's flags over it.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use civbb_hub::{Config, NodeConfig, PackageConfig};
use serde::Deserialize;

/// Everything a config file may say.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// The TCP address of the API.
    pub listen: SocketAddr,
    /// The host and port clients use, if not `listen`.
    pub host: Option<String>,
    /// The folder with the database.
    pub data: Option<PathBuf>,
    /// Proxies whose `X-Forwarded-For` is believed.
    pub trusted_proxies: Vec<IpAddr>,
    /// Invite codes an account may make in 30 days.
    pub invites_per_account: u32,
    /// The nodes that host instances.
    pub nodes: Vec<NodeConfig>,
    /// What accounts may upload.
    pub packages: PackageConfig,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 7780)),
            host: None,
            data: data(),
            trusted_proxies: vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()],
            invites_per_account: 5,
            nodes: Vec::new(),
            packages: PackageConfig::default(),
        }
    }
}

/// Where the hub keeps its data unless told otherwise: with the user's own, not in the folder it was started from.
fn data() -> Option<PathBuf> {
    let (base, below) = if cfg!(windows) {
        ("LOCALAPPDATA", "CIVBB/hub")
    } else {
        ("HOME", ".local/share/civbb/hub")
    };
    let base = std::env::var_os(base).filter(|v| !v.is_empty())?;
    Some(Path::new(&base).join(below))
}

/// What the command line asks for.
#[derive(Debug)]
pub enum Command {
    Serve(SocketAddr, Config),
    Invite {
        data: PathBuf,
        days: u32,
    },
    Key {
        data: PathBuf,
    },
    Recover {
        data: PathBuf,
        name: String,
        code: String,
    },
    /// What `serve` starts for each upload.
    Check {
        memory: u64,
        seconds: u32,
        bytes: u64,
    },
}

/// Reads the command line; `None` if it names no command there is.
pub fn command(args: &[String]) -> Result<Option<Command>, String> {
    let Some((command, rest)) = args.split_first() else {
        return Ok(None);
    };
    if command == "check" {
        let [memory, seconds, bytes] = rest else {
            return Ok(None);
        };
        return Ok(Some(Command::Check {
            memory: parse("memory", memory)?,
            seconds: parse("seconds", seconds)?,
            bytes: parse("bytes", bytes)?,
        }));
    }
    if !["serve", "invite", "recover", "key"].contains(&command.as_str()) {
        return Ok(None);
    }
    let (serve, recover) = (command == "serve", command == "recover");
    let mut s = Settings::default();
    if let Some(i) = rest.iter().position(|a| a == "--config") {
        let file = rest.get(i + 1).ok_or("--config needs a file")?;
        let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        s = toml::from_str(&text).map_err(|e| format!("{file}: {e}"))?;
    }
    let (mut days, mut name, mut code) = (14, None, None);
    for pair in rest.chunks(2) {
        let flag = pair[0].as_str();
        let value = pair.get(1).ok_or(format!("{flag} needs a value"));
        match flag {
            "--config" => {}
            "--data" => s.data = Some(value?.into()),
            "--listen" if serve => s.listen = parse(flag, value?)?,
            "--host" if serve => s.host = Some(value?.clone()),
            "--days" if command == "invite" => days = parse(flag, value?)?,
            "--name" if recover => name = Some(value?.clone()),
            "--code" if recover => code = Some(value?.clone()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let data = s.data.ok_or("no home folder for the data: name one with --data")?;
    match command.as_str() {
        "invite" => return Ok(Some(Command::Invite { data, days })),
        "key" => return Ok(Some(Command::Key { data })),
        "recover" => {
            let name = name.ok_or("recover needs --name, the account's")?;
            let code = code.ok_or("recover needs --code, which the new device shows")?;
            return Ok(Some(Command::Recover { data, name, code }));
        }
        _ => {}
    }
    if s.host.is_none() && s.listen.ip().is_unspecified() {
        return Err(format!(
            "listening on {} needs a host: the address clients use",
            s.listen
        ));
    }
    let config = Config {
        host: s.host.unwrap_or(s.listen.to_string()),
        data,
        trusted_proxies: s.trusted_proxies,
        invites_per_account: s.invites_per_account,
        nodes: s.nodes,
        packages: s.packages,
        checker: std::env::current_exe().map_err(|e| format!("this program's own path: {e}"))?,
        patience: Duration::from_secs(10),
        tidy: Duration::from_secs(60),
        empty: Duration::from_secs(15 * 60),
    };
    Ok(Some(Command::Serve(s.listen, config)))
}

fn parse<T: FromStr<Err: std::fmt::Display>>(flag: &str, value: &str) -> Result<T, String> {
    value.parse().map_err(|e| format!("{flag} {value}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Option<Command>, String> {
        command(&line.split(' ').map(str::to_owned).collect::<Vec<_>>())
    }

    fn serve(line: &str) -> (SocketAddr, Config) {
        match read(line) {
            Ok(Some(Command::Serve(listen, config))) => (listen, config),
            other => panic!("{line}: {other:?}"),
        }
    }

    #[test]
    fn the_example_file_holds_the_defaults_and_flags_win_over_it() {
        let example = concat!(env!("CARGO_MANIFEST_DIR"), "/hub.example.toml");
        let ((listen, file), (default, none)) = (serve(&format!("serve --config {example}")), serve("serve"));
        assert_eq!(listen, default);
        assert_eq!(format!("{file:?}"), format!("{none:?}"));
        assert_eq!(none.host, "127.0.0.1:7780");

        let (listen, config) = serve(&format!(
            "serve --listen 0.0.0.0:1 --config {example} --host a.b --data d"
        ));
        assert_eq!((listen.port(), config.host.as_str()), (1, "a.b"));
        assert_eq!(config.data, Path::new("d"));
    }

    #[test]
    fn the_example_node_is_a_valid_one() {
        let example = include_str!("../hub.example.toml");
        let (_, node) = example.split_once("# [[nodes]]").unwrap();
        // The comments that are settings, without those that explain them.
        let keys = node
            .lines()
            .filter_map(|l| l.strip_prefix("# ").filter(|l| l.contains(" = ")));
        let node = "[[nodes]]\n".to_owned() + &keys.collect::<Vec<_>>().join("\n");
        let s: Settings = toml::from_str(&node).unwrap();
        assert_eq!((s.nodes.len(), s.nodes[0].admin.port()), (1, 7778));
    }

    #[test]
    fn mistakes_are_named() {
        assert!(read("server").unwrap().is_none());
        for (line, why) in [
            ("serve --listen", "needs a value"),
            ("serve --listen nowhere", "--listen nowhere"),
            ("serve --listen 0.0.0.0:80", "needs a host"),
            ("serve --days 3", "unknown argument --days"),
            ("key --days 3", "unknown argument --days"),
            ("recover --name anna", "--code"),
            ("recover --code ABCD-EFGH", "--name"),
            ("invite --name anna", "unknown argument --name"),
            ("invite --host a.b", "unknown argument --host"),
            ("invite --config /no/such/file", "/no/such/file"),
        ] {
            let error = read(line).unwrap_err();
            assert!(error.contains(why), "{line}: {error}");
        }
        assert!(
            toml::from_str::<Settings>("trusted_proxy = []").is_err(),
            "an unknown key"
        );
    }
}
