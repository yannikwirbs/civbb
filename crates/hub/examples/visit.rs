//! Stands in for the client's front end (#276) when trying a hub by hand: makes an account or signs in, opens an instance or
//! follows a link to one, and writes what `civbb-client view --ticket` needs to join.
//!
//! Speaks plain HTTP, so only with a hub on this PC.

use std::error::Error;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::Path;

use civbb_protocol::hex;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};

const USAGE: &str = "usage: visit <name> [--invite <code for a new account>] [--link <code of a link>] [--hub <host:port>]

Without --link it takes the first instance that <name> may join, or opens one. Keeps the account's key in out/<name>.key and
writes out/<name>.ticket, which lets one client join within a minute.";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Hub {
    address: String,
    session: String,
}

impl Hub {
    fn ask(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let body = body.map_or(String::new(), |b| b.to_string());
        let mut stream = TcpStream::connect(&self.address).map_err(|e| format!("{}: {e}", self.address))?;
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAuthorization: Bearer {}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            self.address,
            self.session,
            body.len()
        );
        stream.write_all(request.as_bytes())?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        let (_, body) = answer.split_once("\r\n\r\n").ok_or("no HTTP answer")?;
        let value: Value = serde_json::from_str(body)?;
        match value["error"].as_str() {
            Some(error) => Err(format!("{method} {path}: {error}").into()),
            None => Ok(value),
        }
    }

    /// The fields that prove `key` for a request whose signed text is `purpose`, the host, a challenge and `more`.
    fn proof(&self, key: &SigningKey, purpose: &str, more: &[&str]) -> Result<Value> {
        let challenge = text(&self.ask("POST", "/v1/challenges", None)?["challenge"])?;
        let lines = [&[purpose, &self.address, &challenge], more].concat().join("\n");
        Ok(json!({
            "public_key": hex::encode(key.verifying_key().as_bytes()),
            "challenge": challenge,
            "signature": hex::encode(&key.sign(lines.as_bytes()).to_bytes()),
        }))
    }
}

fn text(value: &Value) -> Result<String> {
    Ok(value.as_str().ok_or("the hub's answer lacks a text")?.to_owned())
}

/// The device key in `path`, made if there is none.
fn device(path: &Path) -> Result<SigningKey> {
    let seed = match fs::read_to_string(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let mut seed = [0; 32];
            getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
            fs::write(path, hex::encode(&seed))?;
            seed
        }
        read => hex::array(&read?).ok_or("the key file is damaged")?,
    };
    Ok(SigningKey::from_bytes(&seed))
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((name, flags)) = args.split_first().filter(|(name, _)| !name.starts_with('-')) else {
        return Err(USAGE.into());
    };
    let (mut invite, mut link, mut address) = (None, None, "127.0.0.1:7780".to_owned());
    for pair in flags.chunks(2) {
        match pair {
            [flag, value] if flag == "--invite" => invite = Some(value),
            [flag, value] if flag == "--link" => link = Some(value),
            [flag, value] if flag == "--hub" => address = value.clone(),
            _ => return Err(USAGE.into()),
        }
    }
    let out = Path::new("out");
    fs::create_dir_all(out)?;
    let key = device(&out.join(format!("{name}.key")))?;
    let mut hub = Hub {
        address,
        session: String::new(),
    };
    if let Some(invite) = invite {
        let mut new = hub.proof(&key, "civbb-hub new account v1", &[name, invite])?;
        (new["name"], new["invite"]) = (name.as_str().into(), invite.as_str().into());
        hub.ask("POST", "/v1/accounts", Some(new))?;
    }
    let session = hub.ask(
        "POST",
        "/v1/sessions",
        Some(hub.proof(&key, "civbb-hub sign in v1", &[])?),
    )?;
    hub.session = text(&session["token"])?;

    let instance = match link {
        Some(code) => hub.ask("POST", "/v1/guests", Some(json!({ "code": code })))?,
        None => match &hub.ask("GET", "/v1/instances", None)?["instances"][0] {
            Value::Null => hub.ask("POST", "/v1/instances", Some(json!({})))?,
            first => first.clone(),
        },
    };
    let path = format!("/v1/instances/{}", text(&instance["id"])?);
    println!("instance of {} on {}", instance["owner"]["name"], instance["node"]);
    if instance["owner"] == session["account"] {
        let link = json!({ "uses": 10, "expires_in": 24 * 60 * 60 });
        let link = hub.ask("POST", &format!("{path}/links"), Some(link))?;
        println!("code of a link for ten others, for a day: {}", text(&link["code"])?);
    }
    let ticket = out.join(format!("{name}.ticket"));
    fs::write(&ticket, hub.ask("POST", &format!("{path}/tokens"), None)?.to_string())?;
    println!("within a minute: civbb-client view ... --ticket {}", ticket.display());
    Ok(())
}
