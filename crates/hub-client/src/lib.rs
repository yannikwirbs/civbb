//! The other end of the hub's API: signing in with a device key, an account's devices and packages (ADRs 0201, 0210, 0215), its friends
//! and instances. Blocking: callers have threads for it. An answer is a stranger's until checked: sizes are bounded, and packages verified
//! by whoever asked.

use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use civbb_protocol::hex;
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use ureq::http::{Request, Response};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Body};

mod friends;
mod instances;

pub use friends::{Account, Friend, InviteCode, Presence, State};
pub use instances::{Instance, Kind, Link, NAMES, Role, Ticket};

/// Bytes of a package at most.
pub const PACKAGE: u64 = 256 << 20;
/// Bytes of any other answer at most.
const ANSWER: u64 = 4 << 20;
/// Entries of a list at most: more than any hub has for one account.
const ENTRIES: usize = 10_000;
/// Letters of a hub's text that are shown.
const LINE: usize = 300;
/// The longest a hub can tell anybody to wait.
const LONGEST: Duration = Duration::from_secs(60 * 60);
/// How long a small request may take.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long a download may take, the slowest that is worth waiting for.
const DOWNLOAD: Duration = Duration::from_secs(10 * 60);
/// How long the hub may take to check an upload, beyond the time to send it.
const CHECK: Duration = Duration::from_secs(5 * 60);
/// Bytes a second below which the hub gives an upload up.
const SLOWEST: u64 = 128 * 1024;

/// Why something was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The hub refused it.
    Refused {
        /// Why, as `openapi.json` calls it.
        code: String,
        /// More about it, for people: what is wrong with a package.
        reason: Option<String>,
        /// When to ask again, if the hub said so.
        after: Option<Duration>,
    },
    /// No answer.
    Unreachable(String),
    /// An answer that no hub gives.
    NoHub(String),
}

impl Error {
    /// How long to wait before trying the same again, if that may help. Not after `kicked`: whether to come back is for the player to say.
    pub fn again(&self) -> Option<Duration> {
        let a_little = Duration::from_secs(2);
        match self {
            Error::Refused { code, after, .. } => match code.as_str() {
                "rate" => Some(after.unwrap_or(a_little)),
                // A node that starts anew is back in a moment.
                "slow" | "internal" | "node_unreachable" => Some(a_little),
                _ => None,
            },
            Error::Unreachable(_) => Some(a_little),
            Error::NoHub(_) => None,
        }
    }

    /// Whether the hub refused with this code.
    pub fn is(&self, what: &str) -> bool {
        matches!(self, Error::Refused { code, .. } if code == what)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Refused { code, reason, after } => {
                let why = match code.as_str() {
                    "invite" => "the invite code is wrong, used, or too old",
                    "name" => "a name has 3 to 20 letters, digits and underscores, without accents or spaces",
                    "name_taken" => "somebody else has this name, or had it until lately",
                    "signature" => "the hub goes by another address than this one",
                    "link" => "the link leads to no open instance, has let in as many as it may, or is too old",
                    "node_full" => "there is no room for another instance now",
                    "node_unreachable" => "the server for instances does not answer",
                    "yourself" => "this is your own account",
                    "blocked" => "you have blocked this account: lift that first",
                    "banned" => "the owner or a moderator of the instance keeps you out",
                    "kicked" => "the owner or a moderator of the instance had you leave",
                    "locked" => "the instance is locked: only its owner and moderators get in now",
                    "protected" => "nobody can do this to the owner of the instance, and only the owner to a moderator",
                    "too_many" => "there are as many already as the hub allows",
                    "too_large" => "the package is larger than the hub takes",
                    "full" => "the account has as many packages, or as large ones, as it may: remove one first",
                    "package" => "the package did not pass the hub's checks",
                    "device_code" => "no new device shows this code for this account: ask for another one there",
                    "last_device" => "it is the account's only device",
                    "device_taken" => "this device has an account already",
                    "unknown_device" => "no account at this hub has this key",
                    "not_found" => "the hub does not have it",
                    "rate" => "too often: wait a little",
                    _ => "",
                };
                match why {
                    "" => write!(f, "the hub refuses: {}", plain(code))?,
                    why => f.write_str(why)?,
                }
                if let ("kicked", Some(after)) = (code.as_str(), after) {
                    write!(f, ": you can come back in {} min", after.as_secs().div_ceil(60))?;
                }
                reason.iter().try_for_each(|r| write!(f, ": {}", plain(r)))
            }
            Error::Unreachable(why) => write!(f, "the hub does not answer: {}", plain(why)),
            Error::NoHub(why) => write!(f, "this is no hub, or a newer one: {}", plain(why)),
        }
    }
}

impl std::error::Error for Error {}

/// The start of a hub's text, without what could turn the terminal it is printed on.
fn plain(text: &str) -> String {
    let start = text.chars().take(LINE);
    start.map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// Whether it is a code as hubs make them, which people read and pass on.
fn is_code(code: &str) -> bool {
    (1..=64).contains(&code.len()) && code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

/// The refusal with this code.
fn refused(code: &str, reason: Option<String>) -> Error {
    Error::Refused {
        code: code.into(),
        reason,
        after: None,
    }
}

/// A package of the account.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Package {
    /// Its content id, as hex.
    pub id: String,
    /// The avatar's name: any text.
    pub name: String,
    /// What it was compiled for: `desktop` or `quest`.
    pub platform: String,
    /// The size of its file.
    pub bytes: u64,
    /// What it costs, as the hub counted (`civbb_format::cost::CostProfile`).
    pub cost: Value,
    /// When it was uploaded, in seconds since 1970.
    pub created: i64,
    /// Compiled for another format version than the hub's: no client reads it (ADR 0269). Older hubs don't say.
    #[serde(default)]
    pub outdated: bool,
}

/// What a new device shows, to be typed on one that the account has.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DeviceCode {
    /// As `XXXX-XXXX`.
    pub code: String,
    /// Seconds in which it counts.
    pub expires_in: u64,
}

/// A device of the account.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Device {
    /// Its id.
    pub id: String,
    /// When it was added, in seconds since 1970.
    pub created: i64,
    /// When it last signed in, or was added.
    pub signed_in: i64,
    /// Whether it is this one.
    pub current: bool,
}

/// A hub and an account there.
pub struct Hub {
    agent: Agent,
    /// `https://hub.example.org`
    base: String,
    /// What the account's key signs as the hub it means.
    host: String,
    device: SigningKey,
    session: Mutex<Option<String>>,
    package_key: OnceLock<VerifyingKey>,
}

impl Hub {
    /// The hub at `url`, as `https://hub.example.org`, for the account of `device`. Nothing is sent yet.
    pub fn new(url: &str, device: SigningKey) -> Result<Hub, String> {
        let (base, host) = address(url)?;
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        let config = Agent::config_builder()
            .tls_config(tls)
            // A session is for this address and no other.
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .build();
        Ok(Hub {
            agent: config.new_agent(),
            base,
            host,
            device,
            session: Mutex::new(None),
            package_key: OnceLock::new(),
        })
    }

    /// Where it is, as [`Link::hub`] and [`Hub::new`] have it.
    pub fn address(&self) -> &str {
        &self.base
    }

    /// Asks for a code that adds this device, whose key has no account yet, to the account called `name`. Once that was typed on a
    /// device of the account, this one can sign in.
    pub fn ask_to_be_added(&self, name: &str) -> Result<DeviceCode, Error> {
        let mut new = self.proof("civbb-hub new device v1", &[name])?;
        new["name"] = name.into();
        read(self.post("/v1/device-codes", Some(&new), "")?)
    }

    /// Adds the device that shows `code` to the account: it can do all that this one can.
    pub fn add_device(&self, code: &str) -> Result<Device, Error> {
        let code = json!({ "code": code });
        self.signed_in(|token| read(self.post("/v1/devices", Some(&code), token)?))
    }

    /// The account's devices, oldest first.
    pub fn devices(&self) -> Result<Vec<Device>, Error> {
        #[derive(Deserialize)]
        struct Devices {
            devices: Vec<Device>,
        }
        let all: Devices = self.signed_in(|token| read(self.ask("GET", "/v1/devices", token)?))?;
        Ok(all.devices)
    }

    /// Removes the device `id` from the account. The last one stays.
    pub fn remove_device(&self, id: &str) -> Result<(), Error> {
        let path = path::<16>("devices", id)?;
        self.signed_in(|token| self.ask("DELETE", &path, token).map(|_| ()))
    }

    /// Deletes the account for good, with everything it has at the hub.
    pub fn delete_account(&self) -> Result<(), Error> {
        self.signed_in(|token| self.ask("DELETE", "/v1/account", token).map(|_| ()))
    }

    /// Ends the session at the hub, if there is one. The next call that needs one makes a new one. If the hub does not answer, the session
    /// is forgotten here and ends there by itself within the hour.
    pub fn sign_out(&self) -> Result<(), Error> {
        let session = self.session.lock().unwrap_or_else(PoisonError::into_inner).take();
        let Some(token) = session else { return Ok(()) };
        match self.ask("DELETE", "/v1/session", &token) {
            Err(e) if !e.is("session") => Err(e),
            _ => Ok(()),
        }
    }

    /// The account's packages, newest first.
    pub fn packages(&self) -> Result<Vec<Package>, Error> {
        #[derive(Deserialize)]
        struct Packages {
            packages: Vec<Package>,
        }
        let all: Packages = self.signed_in(|token| read(self.ask("GET", "/v1/packages", token)?))?;
        Ok(all.packages)
    }

    /// Uploads the package in `file`. The hub checks it, which can take a minute, and keeps it under its content id.
    pub fn upload(&self, file: &[u8]) -> Result<Package, Error> {
        let time = PATIENCE + CHECK + Duration::from_secs(file.len() as u64 / SLOWEST);
        self.signed_in(|token| {
            let request = self
                .request("POST", "/v1/packages", token)
                .header("Content-Type", "application/octet-stream")
                // So that a refusal comes before all of the file is sent.
                .header("Expect", "100-continue");
            read(self.send(request, Some(file), time)?)
        })
    }

    /// Takes the package `id` from the account.
    pub fn remove(&self, id: &str) -> Result<(), Error> {
        let path = path::<32>("packages", id)?;
        self.signed_in(|token| self.ask("DELETE", &path, token).map(|_| ()))
    }

    /// The bytes of the package `id`, whoever uploaded it. Nothing about them is checked but their number.
    pub fn download(&self, id: &str) -> Result<Vec<u8>, Error> {
        let path = path::<32>("packages", id)?;
        self.signed_in(|token| {
            let request = self.request("GET", &path, token);
            body(self.send(request, None, DOWNLOAD)?, PACKAGE)
        })
    }

    /// The key with which this hub signs packages, asked for once.
    pub fn package_key(&self) -> Result<VerifyingKey, Error> {
        #[derive(Deserialize)]
        struct Key {
            public_key: String,
        }
        if let Some(key) = self.package_key.get() {
            return Ok(*key);
        }
        let answer: Key = read(self.ask("GET", "/v1/package-key", "")?)?;
        let key = hex::array(&answer.public_key).and_then(|k| VerifyingKey::from_bytes(&k).ok());
        let key = key.ok_or_else(|| Error::NoHub("its package key is none".into()))?;
        Ok(*self.package_key.get_or_init(|| key))
    }

    /// Does `ask` with a session's token, and once more with a new one if that has ended.
    fn signed_in<T>(&self, ask: impl Fn(&str) -> Result<T, Error>) -> Result<T, Error> {
        let token = self.token("")?;
        match ask(&token) {
            Err(e) if e.is("session") => ask(&self.token(&token)?),
            done => done,
        }
    }

    /// The session's token, of a new session if there is none but `ended`.
    fn token(&self, ended: &str) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct Session {
            token: String,
        }
        // Held while signing in, so that several threads do it once.
        let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(token) = session.as_ref().filter(|t| *t != ended) {
            return Ok(token.clone());
        }
        let proof = self.proof("civbb-hub sign in v1", &[])?;
        let Session { token } = read(self.post("/v1/sessions", Some(&proof), "")?)?;
        // It goes into a header.
        if !token.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(Error::NoHub("its session is none".into()));
        }
        Ok(session.insert(token).clone())
    }

    /// What proves the device's key to this hub for one `purpose`: a signature over that, the host, a new challenge and `more`.
    fn proof(&self, purpose: &str, more: &[&str]) -> Result<Value, Error> {
        #[derive(Deserialize)]
        struct Challenge {
            challenge: String,
        }
        let Challenge { challenge } = read(self.post("/v1/challenges", None, "")?)?;
        let text = [&[purpose, &self.host, &challenge], more].concat().join("\n");
        Ok(json!({
            "public_key": hex::encode(self.device.verifying_key().as_bytes()),
            "challenge": challenge,
            "signature": hex::encode(&self.device.sign(text.as_bytes()).to_bytes()),
        }))
    }

    fn post(&self, path: &str, json: Option<&Value>, token: &str) -> Result<Response<Body>, Error> {
        self.send_json("POST", path, json.unwrap_or(&Value::Null), token)
    }

    /// Sends `json`, or nothing instead of a null.
    fn send_json(&self, method: &str, path: &str, json: &Value, token: &str) -> Result<Response<Body>, Error> {
        let request = (self.request(method, path, token)).header("Content-Type", "application/json");
        let body = if json.is_null() {
            String::new()
        } else {
            json.to_string()
        };
        self.send(request, Some(body.as_bytes()), PATIENCE)
    }

    fn ask(&self, method: &str, path: &str, token: &str) -> Result<Response<Body>, Error> {
        self.send(self.request(method, path, token), None, PATIENCE)
    }

    /// A request, with the session's `token` unless that is empty.
    fn request(&self, method: &str, path: &str, token: &str) -> ureq::http::request::Builder {
        let request = Request::builder().method(method).uri(format!("{}{path}", self.base));
        match token {
            "" => request,
            token => request.header("Authorization", format!("Bearer {token}")),
        }
    }

    /// The answer to `request` within `time`, its body not read yet, unless it is a refusal.
    fn send(
        &self,
        request: ureq::http::request::Builder,
        body: Option<&[u8]>,
        time: Duration,
    ) -> Result<Response<Body>, Error> {
        let wrong = |e: ureq::http::Error| Error::NoHub(e.to_string());
        let answer = match body {
            Some(body) => {
                let request = self.agent.configure_request(request.body(body).map_err(wrong)?);
                self.agent.run(request.timeout_global(Some(time)).build())
            }
            None => {
                let request = self.agent.configure_request(request.body(()).map_err(wrong)?);
                self.agent.run(request.timeout_global(Some(time)).build())
            }
        };
        let answer = answer.map_err(|e| Error::Unreachable(e.to_string()))?;
        if answer.status().is_success() {
            return Ok(answer);
        }
        #[derive(Deserialize)]
        struct Refusal {
            error: String,
            reason: Option<String>,
        }
        let status = answer.status();
        let after = answer
            .headers()
            .get("Retry-After")
            .and_then(|v| v.to_str().ok()?.parse().ok());
        match serde_json::from_slice(&self::body(answer, ANSWER)?) {
            Ok(Refusal { error, reason }) => Err(Error::Refused {
                code: error,
                reason,
                after: after.map(|s| Duration::from_secs(s).min(LONGEST)),
            }),
            // A proxy whose hub is away.
            Err(_) if status.is_server_error() => Err(Error::Unreachable(status.to_string())),
            Err(_) => Err(Error::NoHub(status.to_string())),
        }
    }
}

/// An answer's body, of at most `most` bytes.
fn body(answer: Response<Body>, most: u64) -> Result<Vec<u8>, Error> {
    let read = answer.into_body().into_with_config().limit(most).read_to_vec();
    read.map_err(|e| match e {
        ureq::Error::BodyExceedsLimit(_) => Error::NoHub(format!("more than {most} bytes")),
        e => Error::Unreachable(e.to_string()),
    })
}

fn read<T: DeserializeOwned>(answer: Response<Body>) -> Result<T, Error> {
    serde_json::from_slice(&body(answer, ANSWER)?).map_err(|e| Error::NoHub(e.to_string()))
}

/// A hub's list, if it is one that people can have.
fn few<T>(list: Vec<T>) -> Result<Vec<T>, Error> {
    match list.len() <= ENTRIES {
        true => Ok(list),
        false => Err(Error::NoHub(format!("more than {ENTRIES} entries"))),
    }
}

/// The path of the one of `all` with this `id`, if that is an id of `N` bytes.
fn path<const N: usize>(all: &str, id: &str) -> Result<String, Error> {
    let id = hex::encode(&hex::array::<N>(id).ok_or_else(|| refused("not_found", None))?);
    Ok(format!("/v1/{all}/{id}"))
}

/// The start of every request's URL, and the host that a device signs, from what people write: `https://hub.example.org`.
fn address(url: &str) -> Result<(String, String), String> {
    let wrong = |why: &str| Err(format!("{url:?}: {why}"));
    let lower = url.to_ascii_lowercase();
    let (scheme, host) = lower.split_once("://").unwrap_or(("", &lower));
    let host = host.strip_suffix('/').unwrap_or(host);
    if host.is_empty() || !host.bytes().all(|c| c.is_ascii_alphanumeric() || b".-:[]".contains(&c)) {
        return wrong("only the address of a hub, as in https://hub.example.org");
    }
    // The port, unless the colon is one of an IPv6 address.
    let port = host.rsplit_once(':').filter(|(_, port)| !port.ends_with(']'));
    let name = port.map_or(host, |(name, _)| name).trim_matches(['[', ']']);
    match scheme {
        "https" => {
            let host = host.strip_suffix(":443").unwrap_or(host);
            Ok((format!("https://{host}"), host.into()))
        }
        "http" if name == "localhost" || name.parse().is_ok_and(|ip: IpAddr| ip.is_loopback()) => match port {
            Some(_) => Ok((format!("http://{host}"), host.into())),
            None => wrong("which port?"),
        },
        "http" => wrong("without encryption only to a hub on this PC: use https"),
        _ => wrong("as in https://hub.example.org"),
    }
}

/// The key of an account in the file `path`: its 32 bytes as hex.
pub fn device_key(path: &Path) -> Result<SigningKey, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() == 32 {
        let why = "this is a key that signs packages; an account's is another";
        return Err(format!("{}: {why}", path.display()));
    }
    let seed = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| hex::array(text.trim()));
    let seed = seed.ok_or_else(|| format!("{}: not an account's key", path.display()))?;
    Ok(SigningKey::from_bytes(&seed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_the_one_a_client_connects_to() {
        for (url, base, host) in [
            ("https://Hub.example.org/", "https://hub.example.org", "hub.example.org"),
            (
                "https://hub.example.org:443",
                "https://hub.example.org",
                "hub.example.org",
            ),
            (
                "https://hub.example.org:8443",
                "https://hub.example.org:8443",
                "hub.example.org:8443",
            ),
            ("http://127.0.0.1:7780", "http://127.0.0.1:7780", "127.0.0.1:7780"),
            ("http://[::1]:7780", "http://[::1]:7780", "[::1]:7780"),
            ("http://localhost:7780", "http://localhost:7780", "localhost:7780"),
        ] {
            assert_eq!(address(url), Ok((base.into(), host.into())), "{url}");
        }
        for (url, why) in [
            ("hub.example.org", "as in https://"),
            ("ftp://hub.example.org", "as in https://"),
            ("http://hub.example.org", "use https"),
            ("http://127.0.0.1.example.org:80", "use https"),
            ("http://127.0.0.1", "which port"),
            ("http://[::1]", "which port"),
            ("https://", "only the address"),
            ("https://hub.example.org/v1", "only the address"),
            ("https://127.0.0.1@example.org", "only the address"),
            ("https://hub.example.org\r\nX: y", "only the address"),
        ] {
            let error = address(url).unwrap_err();
            assert!(error.contains(why), "{url}: {error}");
        }
    }

    #[test]
    fn only_what_may_pass_is_tried_again() {
        let refused = |code: &str, after| Error::Refused {
            code: code.into(),
            reason: None,
            after,
        };
        let later = Some(Duration::from_secs(9));
        assert_eq!(refused("rate", later).again(), later);
        assert!(refused("internal", None).again().is_some());
        assert_eq!(refused("not_found", None).again(), None);
        let e = Error::Refused {
            code: "package".into(),
            reason: Some("texture\u{1b}[2J".into()),
            after: None,
        };
        assert_eq!(e.to_string(), "the package did not pass the hub's checks: texture [2J");
    }

    #[test]
    fn a_signing_key_is_no_account() {
        let file = std::env::temp_dir().join(format!("civbb-device-{}", std::process::id()));
        let read = |content: &[u8]| {
            std::fs::write(&file, content).unwrap();
            device_key(&file)
        };
        assert_eq!(read("07".repeat(32).as_bytes()).unwrap().to_bytes(), [7; 32]);
        assert!(read(&[7; 32]).unwrap_err().contains("signs packages"));
        assert!(read(b"07").unwrap_err().contains("not an account's key"));
        std::fs::remove_file(&file).unwrap();
    }
}
