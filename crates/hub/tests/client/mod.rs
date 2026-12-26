//! A client for the hub's tests: raw HTTP over loopback, a device key, and a check of every answer against `openapi.json`.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use civbb_hub::{Config, Hub, PackageConfig};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};

/// The host that the tests' hubs believe to be, whatever port they listen on.
pub const HOST: &str = "hub.test";

static API: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../openapi.json")).expect("the description is JSON"));

/// A hub on a free port with its data in a folder of its own, removed at the end.
pub struct Server {
    pub address: SocketAddr,
    pub data: PathBuf,
    runtime: Option<tokio::runtime::Runtime>,
}

impl Server {
    /// With `host` emptied by `change`, its host is its address, as clients need it that check that.
    pub fn start(change: impl FnOnce(&mut Config)) -> Server {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "civbb-hub-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let data = std::env::temp_dir().join(name);
        // A run that was stopped leaves its accounts to whoever gets its process number next.
        let _ = std::fs::remove_dir_all(&data);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let address = listener.local_addr().unwrap();
        let mut config = Config {
            host: HOST.into(),
            data: data.clone(),
            trusted_proxies: vec!["127.0.0.1".parse().unwrap()],
            invites_per_account: 2,
            nodes: Vec::new(),
            packages: PackageConfig::default(),
            // Only the hub's own tests have it; other crates' upload nothing.
            checker: option_env!("CARGO_BIN_EXE_civbb-hub").unwrap_or_default().into(),
            patience: Duration::from_secs(10),
            tidy: Duration::from_millis(100),
            empty: Duration::from_secs(15 * 60),
        };
        change(&mut config);
        if config.host.is_empty() {
            config.host = address.to_string();
        }
        runtime.spawn(Hub::open(config).unwrap().serve(listener));
        Server {
            address,
            data,
            runtime: Some(runtime),
        }
    }

    pub fn invite(&self) -> String {
        civbb_hub::invite(&self.data, 1).unwrap()
    }

    /// Sends bytes as they are and reads until the hub closes.
    pub fn raw(&self, request: &[u8]) -> String {
        String::from_utf8(self.raw_bytes(request)).unwrap()
    }

    /// [`Server::raw`] for an answer that is no text.
    pub fn raw_bytes(&self, request: &[u8]) -> Vec<u8> {
        let mut stream = TcpStream::connect(self.address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(100))).unwrap();
        stream.write_all(request).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        answer
    }

    /// One request; the answer's status and JSON. `path` is as in the description, with `{id}` filled in from `id`.
    pub fn send(&self, r: Request) -> (u16, Value) {
        let body = match (&r.body, r.file) {
            (Some(body), _) => body.to_string().into_bytes(),
            (None, file) => file.unwrap_or_default().to_vec(),
        };
        let operation = &API["paths"][r.path][r.method.to_lowercase()];
        assert!(operation.is_object(), "{} {} is not described", r.method, r.path);
        let path = r.path.replace("{id}", r.id);
        let mut head = format!("{} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n", r.method);
        if !r.token.is_empty() {
            head += &format!("Authorization: Bearer {}\r\n", r.token);
        }
        if !r.from.is_empty() {
            head += &format!("X-Forwarded-For: {}\r\n", r.from);
        }
        if r.body.is_some() {
            head += "Content-Type: application/json\r\n";
        }
        head += &format!("Content-Length: {}\r\n\r\n", body.len());
        let answer = self.raw(&[head.as_bytes(), &body].concat());
        let (head, text) = answer.split_once("\r\n\r\n").expect("an HTTP answer");
        let status: u16 = head.split(' ').nth(1).unwrap().parse().unwrap();
        let value = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(text).unwrap()
        };

        // The description knows this answer, and an accepted body.
        let responses = &operation["responses"];
        let response = match &responses[status.to_string()] {
            Value::Null => {
                assert!(status >= 400, "{} {}: {status} is not described", r.method, r.path);
                resolve(&responses["default"])
            }
            listed => listed,
        };
        match &response["content"]["application/json"]["schema"] {
            Value::Null => assert_eq!(value, Value::Null, "no body is described"),
            schema => check(schema, &value),
        }
        if status < 400 {
            let described = &operation["requestBody"]["content"]["application/json"]["schema"];
            assert_eq!(described.is_null(), r.body.is_none(), "{} {}: a body", r.method, r.path);
            let described_file = operation["requestBody"]["content"].get("application/octet-stream");
            assert_eq!(
                described_file.is_some(),
                r.file.is_some(),
                "{} {}: a file",
                r.method,
                r.path
            );
            r.body.iter().for_each(|b| check(described, b));
            assert_eq!(
                operation["security"].is_null(),
                r.token.is_empty(),
                "{} {}: a session",
                r.method,
                r.path
            );
        }
        (status, value)
    }

    pub fn challenge(&self) -> String {
        let (status, body) = self.send(Request::new("POST", "/v1/challenges"));
        assert_eq!(status, 201);
        text(&body["challenge"])
    }

    /// Makes an account called `name` with a new code; its device.
    pub fn account(&self, name: &str) -> Device {
        let device = Device::new(name);
        let (status, body) = self.send(device.register(&self.invite(), &self.challenge()));
        assert_eq!(status, 201, "{body}");
        device
    }

    /// Makes an account and signs it in: its id and token.
    pub fn signed_in(&self, name: &str) -> (String, String) {
        let device = self.account(name);
        let (status, body) = self.send(device.sign_in(&self.challenge()));
        assert_eq!(status, 201, "{body}");
        assert_eq!(body["account"]["name"], name);
        (text(&body["account"]["id"]), text(&body["token"]))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Waits for the queries, so that the files are closed.
        drop(self.runtime.take());
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

/// A request under construction.
#[derive(Default)]
pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub id: &'a str,
    pub token: &'a str,
    /// The address a proxy would report.
    pub from: &'a str,
    pub body: Option<Value>,
    /// Bytes as the body.
    pub file: Option<&'a [u8]>,
}

impl<'a> Request<'a> {
    pub fn new(method: &'a str, path: &'a str) -> Self {
        Request {
            method,
            path,
            ..Request::default()
        }
    }

    pub fn body(mut self, body: Value) -> Self {
        self.body = Some(body);
        self
    }

    pub fn file(mut self, file: &'a [u8]) -> Self {
        self.file = Some(file);
        self
    }

    pub fn token(mut self, token: &'a str) -> Self {
        self.token = token;
        self
    }

    pub fn id(mut self, id: &'a str) -> Self {
        self.id = id;
        self
    }

    pub fn from(mut self, address: &'a str) -> Self {
        self.from = address;
        self
    }
}

/// A device and the name of the account it has or wants.
pub struct Device {
    pub name: String,
    key: SigningKey,
}

impl Device {
    /// The key follows from the name.
    pub fn new(name: &str) -> Device {
        let mut seed = [0; 32];
        seed[..name.len()].copy_from_slice(name.as_bytes());
        Device {
            name: name.into(),
            key: SigningKey::from_bytes(&seed),
        }
    }

    pub fn public_key(&self) -> String {
        hex(self.key.verifying_key().as_bytes())
    }

    /// The signature over lines, spelt out here as the description says, not taken from the hub's code.
    pub fn sign(&self, lines: &[&str]) -> String {
        hex(&self.key.sign(lines.join("\n").as_bytes()).to_bytes())
    }

    /// The key itself.
    pub fn key(&self) -> SigningKey {
        self.key.clone()
    }

    pub fn register(&self, invite: &str, challenge: &str) -> Request<'static> {
        self.register_at(HOST, invite, challenge)
    }

    /// Makes an account at the hub with this host.
    pub fn register_at(&self, host: &str, invite: &str, challenge: &str) -> Request<'static> {
        let lines = ["civbb-hub new account v1", host, challenge, &self.name, invite];
        Request::new("POST", "/v1/accounts").body(json!({
            "name": self.name,
            "invite": invite,
            "public_key": self.public_key(),
            "challenge": challenge,
            "signature": self.sign(&lines),
        }))
    }

    /// Asks for a code that adds it to the account called `name`.
    pub fn ask_for<'a>(&self, name: &str, challenge: &str) -> Request<'a> {
        let lines = ["civbb-hub new device v1", HOST, challenge, name];
        Request::new("POST", "/v1/device-codes").body(json!({
            "name": name,
            "public_key": self.public_key(),
            "challenge": challenge,
            "signature": self.sign(&lines),
        }))
    }

    pub fn sign_in(&self, challenge: &str) -> Request<'static> {
        self.sign_in_as(challenge, &["civbb-hub sign in v1", HOST, challenge])
    }

    /// Signs in with a signature over other lines than it should.
    pub fn sign_in_as(&self, challenge: &str, lines: &[&str]) -> Request<'static> {
        Request::new("POST", "/v1/sessions").body(json!({
            "public_key": self.public_key(),
            "challenge": challenge,
            "signature": self.sign(lines),
        }))
    }
}

pub fn text(value: &Value) -> String {
    value.as_str().expect("a text").to_owned()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What a `$ref` points to, or the value itself.
fn resolve(schema: &'static Value) -> &'static Value {
    match schema["$ref"].as_str() {
        Some(path) => API.pointer(path.trim_start_matches('#')).expect("the reference exists"),
        None => schema,
    }
}

/// Checks a value against the part of JSON Schema that the description uses, except patterns.
fn check(schema: &'static Value, value: &Value) {
    let schema = resolve(schema);
    let fits = match schema["type"].as_str().expect("a type") {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "integer" => value.is_i64(),
        "boolean" => value.is_boolean(),
        other => panic!("type {other}: teach this function"),
    };
    assert!(fits, "{value} is no {schema}");
    if let Some(all) = schema["enum"].as_array() {
        assert!(all.contains(value), "{value} is none of {all:?}");
    }
    for name in schema["required"].as_array().into_iter().flatten() {
        assert!(value.get(name.as_str().unwrap()).is_some(), "{value} lacks {name}");
    }
    for (name, field) in value.as_object().into_iter().flatten() {
        match &schema["properties"][name] {
            Value::Null => assert_ne!(schema["additionalProperties"], false, "{name} is not described"),
            property => check(property, field),
        }
    }
    for item in value.as_array().into_iter().flatten() {
        check(&schema["items"], item);
    }
}
