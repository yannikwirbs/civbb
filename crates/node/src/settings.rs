//! The binary's settings: the config file (`node.example.toml` lists every key) and the command line's flags over it.

use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use civbb_node::manager::Limits;
use civbb_node::{Config, MAX_PLAYERS, items};
use civbb_protocol::token::VerifyingKey;
use civbb_protocol::{InstanceId, hex};
use serde::Deserialize;

/// The config file the managing commands read unless told otherwise.
const FILE: &str = "node.toml";

/// Everything a config file may say; `serve`'s flags change it.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// The UDP address players connect to.
    pub listen: SocketAddr,
    /// What clients are told to connect to, if not `listen`.
    pub public_address: Option<String>,
    /// The file with the node's certificate and private key, made at the first start.
    pub identity: Option<PathBuf>,
    /// Where to write the certificate alone.
    pub cert: Option<PathBuf>,
    /// The public key of the hub whose join tokens the node takes, as `civbb-hub key` prints it.
    pub hub_key: Option<String>,
    /// Instances opened at start.
    pub instances: Vec<u64>,
    /// Whether players may fly.
    pub flight: bool,
    /// The folder with the packages players may spawn.
    pub items: Option<PathBuf>,
    pub limits: NodeLimits,
    pub admin: Option<Admin>,
}

/// The `[limits]` section.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NodeLimits {
    /// Instances open at once.
    pub instances: usize,
    /// Players in all instances together.
    pub players: usize,
    /// Players in one instance.
    pub players_per_instance: usize,
    /// Mbit/s sent, past which nobody joins and no instance opens.
    pub egress_mbit: Option<u64>,
    /// Processor cores the node uses at most; all by default.
    pub cores: Option<NonZeroUsize>,
    /// Connections from one address at once.
    pub connections_per_address: NonZeroUsize,
}

/// The `[admin]` section; without it a node has no admin API.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Admin {
    /// The TCP address of the admin API.
    pub listen: SocketAddr,
    /// The file with its token, made at the first start.
    pub token_file: PathBuf,
}

/// Where the node keeps its certificate unless told otherwise: with the user's own data, not in the folder it was started
/// from, which people zip, share or commit. `None`, a new certificate every time, for a user without such a place.
fn identity() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) {
        var("LOCALAPPDATA")?.join("CIVBB")
    } else {
        var("HOME")?.join(".local/share/civbb")
    };
    Some(dir.join("node.pem"))
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            listen: Config::default().listen,
            public_address: None,
            identity: identity(),
            cert: None,
            hub_key: None,
            instances: Vec::new(),
            flight: false,
            items: None,
            limits: NodeLimits::default(),
            admin: None,
        }
    }
}

impl Default for NodeLimits {
    fn default() -> Self {
        let limits = Limits::default();
        NodeLimits {
            instances: limits.instances,
            players: limits.players,
            players_per_instance: MAX_PLAYERS,
            egress_mbit: None,
            cores: None,
            connections_per_address: NonZeroUsize::new(limits.connections_per_address).expect("the default is not 0"),
        }
    }
}

impl Settings {
    fn read(path: &Path) -> Result<Settings, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The node's part of the settings.
    pub fn config(&self) -> Result<Config, String> {
        let hub = (self.hub_key.as_deref())
            .map(|text| {
                let key = hex::array(text).and_then(|k| VerifyingKey::from_bytes(&k).ok());
                key.ok_or(format!("hub_key {text:?}: not the key that `civbb-hub key` prints"))
            })
            .transpose()?;
        let (items, left_out) = match &self.items {
            Some(dir) => items::read(dir).map_err(|e| format!("items {}: {e}", dir.display()))?,
            None => Default::default(),
        };
        for line in left_out {
            eprintln!("civbb-node: not an item: {line}");
        }
        Ok(Config {
            listen: self.listen,
            instances: self.instances.iter().map(|&i| InstanceId(i)).collect(),
            max_players: self.limits.players_per_instance,
            flight: self.flight,
            items,
            identity: self.identity.clone(),
            hub,
            limits: Limits {
                instances: self.limits.instances,
                players: self.limits.players,
                egress: self.limits.egress_mbit.map(|m| m.saturating_mul(1_000_000 / 8)),
                connections_per_address: self.limits.connections_per_address.get(),
            },
        })
    }
}

/// The arguments after a flag, one at a time.
struct Values<'a>(std::slice::Iter<'a, String>);

impl Values<'_> {
    fn parse<T: FromStr<Err: std::fmt::Display>>(&mut self, flag: &str) -> Result<T, String> {
        let value = self.0.next().ok_or(format!("{flag} needs a value"))?;
        value.parse().map_err(|e| format!("{flag} {value}: {e}"))
    }
}

/// The settings of `civbb-node serve <args>`.
pub fn serve(args: &[String]) -> Result<Settings, String> {
    let file = args.iter().position(|a| a == "--config");
    let mut s = match file {
        Some(i) => Settings::read(Path::new(args.get(i + 1).ok_or("--config needs a file")?))?,
        None => Settings::default(),
    };
    let mut instances = Vec::new();
    let mut it = Values(args.iter());
    while let Some(flag) = it.0.next() {
        match flag.as_str() {
            "--config" => drop(it.0.next()),
            "--listen" => s.listen = it.parse(flag)?,
            "--instance" => instances.push(it.parse(flag)?),
            "--max-players" => s.limits.players_per_instance = it.parse(flag)?,
            "--identity" => s.identity = Some(it.parse(flag)?),
            "--cert" => s.cert = Some(it.parse(flag)?),
            "--flight" => s.flight = true,
            "--items" => s.items = Some(it.parse(flag)?),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if !instances.is_empty() {
        s.instances = instances;
    } else if file.is_none() {
        s.instances = vec![1];
    }
    Ok(s)
}

/// What a managing command is to do, and with which node.
pub struct Call {
    pub admin: Admin,
    pub instance: Option<u64>,
    pub max_players: Option<usize>,
}

/// The arguments of the managing commands.
pub fn call(args: &[String]) -> Result<Call, String> {
    let (mut file, mut instance, mut max_players) = (PathBuf::from(FILE), None, None);
    let mut it = Values(args.iter());
    while let Some(arg) = it.0.next() {
        match arg.as_str() {
            "--config" => file = it.parse(arg)?,
            "--max-players" => max_players = Some(it.parse(arg)?),
            id if instance.is_none() => instance = Some(id.parse().map_err(|e| format!("instance {id}: {e}"))?),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let admin = (Settings::read(&file)?.admin).ok_or(format!("{} has no [admin] section", file.display()))?;
    Ok(Call {
        admin,
        instance,
        max_players,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn the_example_file_holds_the_defaults_and_flags_win_over_it() {
        let example = concat!(env!("CARGO_MANIFEST_DIR"), "/node.example.toml");
        let s = serve(&args(&format!("--config {example}"))).expect("the example is valid");
        let d = Settings::default();
        assert_eq!((s.listen, s.flight, s.instances), (d.listen, false, vec![1]));
        assert_eq!(s.items, d.items);
        assert_eq!(
            (s.limits.instances, s.limits.players, s.limits.players_per_instance),
            (d.limits.instances, d.limits.players, d.limits.players_per_instance)
        );
        assert_eq!(s.limits.connections_per_address, d.limits.connections_per_address);
        assert!(s.admin.expect("the example has an admin API").listen.ip().is_loopback());

        let flags = format!("--listen 127.0.0.1:1 --instance 5 --config {example} --max-players 7 --flight");
        let s = serve(&args(&flags)).expect("valid");
        assert_eq!((s.listen.port(), s.instances, s.flight), (1, vec![5], true));
        assert_eq!(s.limits.players_per_instance, 7);
        let s = serve(&args("--items no/such/folder")).expect("valid");
        assert!(s.config().is_err_and(|e| e.contains("no/such/folder")));
    }

    #[test]
    fn without_a_file_instance_1_opens_and_mistakes_are_named() {
        assert_eq!(serve(&[]).expect("valid").instances, [1]);
        assert!(serve(&args("--listen nowhere")).is_err());
        assert!(serve(&args("--listen")).is_err());
        assert!(serve(&args("--fly")).is_err());
        assert!(
            toml::from_str::<Settings>("[limits]\nplayer = 3").is_err(),
            "an unknown key"
        );
        assert!(toml::from_str::<Settings>("[limits]\nconnections_per_address = 0").is_err());
        let limits = toml::from_str::<Settings>("[limits]\nconnections_per_address = 100").expect("valid");
        assert!(limits.config().is_ok_and(|c| c.limits.connections_per_address == 100));
        let hub = |key: &str| {
            toml::from_str::<Settings>(&format!("hub_key = \"{key}\""))
                .expect("valid")
                .config()
        };
        assert!(hub("0123").is_err_and(|e| e.contains("hub_key")));
        assert!(hub("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a").is_ok_and(|c| c.hub.is_some()));
    }
}
