//! The hub over HTTP on loopback: accounts, sign-in and friends as clients see them, and what it refuses (#273).

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use crate::client::{self, Device, HOST, Request, Server};
use serde_json::{Value, json};

fn error(code: &str) -> Value {
    json!({ "error": code })
}

fn friends(hub: &Server, token: &str) -> Vec<(String, String)> {
    let (status, body) = hub.send(Request::new("GET", "/v1/friends").token(token));
    assert_eq!(status, 200);
    let all = body["friends"].as_array().unwrap().iter();
    all.map(|f| (client::text(&f["account"]["name"]), client::text(&f["state"])))
        .collect()
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|&(a, b)| (a.into(), b.into())).collect()
}

#[test]
fn two_invited_accounts_become_friends() {
    let hub = Server::start(|_| ());
    let (anna_id, anna) = hub.signed_in("Anna");
    let (ben_id, ben) = hub.signed_in("Ben");
    let me = hub.send(Request::new("GET", "/v1/account").token(&anna));
    assert_eq!(me, (200, json!({ "id": anna_id, "name": "Anna", "hidden": false })));

    let ask = |token, name| {
        hub.send(
            Request::new("POST", "/v1/friends")
                .token(token)
                .body(json!({ "name": name })),
        )
    };
    let accept = |token, id| hub.send(Request::new("PUT", "/v1/friends/{id}").token(token).id(id));
    let remove = |token, id| hub.send(Request::new("DELETE", "/v1/friends/{id}").token(token).id(id));
    assert_eq!(ask(&anna, "ben").1["state"], "asked");
    assert_eq!(friends(&hub, &anna), pairs(&[("Ben", "asked")]));
    assert_eq!(friends(&hub, &ben), pairs(&[("Anna", "asking")]));
    assert_eq!(accept(&anna, &ben_id), (404, error("not_found")), "one's own question");
    assert_eq!(accept(&ben, &anna_id).1["state"], "friends");
    assert_eq!(friends(&hub, &anna), pairs(&[("Ben", "friends")]));
    assert_eq!(friends(&hub, &ben), pairs(&[("Anna", "friends")]));

    assert_eq!(remove(&anna, &ben_id), (204, Value::Null));
    assert_eq!(remove(&anna, &ben_id), (404, error("not_found")));
    assert_eq!(friends(&hub, &ben), []);

    // Asking each other is agreeing.
    ask(&ben, "Anna");
    assert_eq!(ask(&anna, "Ben").1["state"], "friends");
    assert_eq!(ask(&anna, "Anna"), (400, error("yourself")));
    assert_eq!(ask(&anna, "Nobody"), (404, error("not_found")));
}

#[test]
fn a_code_from_an_account_works_once() {
    let hub = Server::start(|_| ());
    let (_, anna) = hub.signed_in("Anna");
    let invite = || hub.send(Request::new("POST", "/v1/invite-codes").token(&anna));
    let code = client::text(&invite().1["code"]);
    let register = |name: &str, code: &str| hub.send(Device::new(name).register(code, &hub.challenge()));
    assert_eq!(register("Ben", &code.to_lowercase().replace('-', " ")).0, 201);
    assert_eq!(register("Cem", &code), (403, error("invite")), "used");
    assert_eq!(
        register("Cem", "0000-0000-0000-0000"),
        (403, error("invite")),
        "made up"
    );
    // Without a code nobody learns which names exist.
    assert_eq!(register("Anna2", ""), (403, error("invite")));

    let code = client::text(&invite().1["code"]);
    assert_eq!(register("BEN", &code), (409, error("name_taken")));
    assert_eq!(register("B n", &code), (400, error("name")));
    let mut again = Device::new("Ben");
    again.name = "Ben2".into();
    assert_eq!(
        hub.send(again.register(&code, &hub.challenge())),
        (409, error("device_taken"))
    );
    assert_eq!(register("Cem", &code).0, 201, "still unused");
    assert_eq!(invite(), (409, error("too_many")));
}

#[test]
fn only_a_fresh_signature_for_this_hub_signs_in() {
    let hub = Server::start(|_| ());
    let anna = hub.account("Anna");
    let purpose = "civbb-hub sign in v1";

    let challenge = hub.challenge();
    let wrong = [
        ("another key's", {
            let mut r = Device::new("Ben").sign_in(&challenge);
            r.body.as_mut().unwrap()["public_key"] = anna.public_key().into();
            r
        }),
        (
            "another hub's",
            anna.sign_in_as(&challenge, &[purpose, "evil.test", &challenge]),
        ),
        (
            "another purpose",
            anna.sign_in_as(&challenge, &["civbb-hub new account v1", HOST, &challenge]),
        ),
        ("no text", anna.sign_in_as(&challenge, &[])),
    ];
    for (what, request) in wrong {
        assert_eq!(hub.send(request), (401, error("signature")), "{what}");
    }
    // None of these used the challenge up; signing in does.
    assert_eq!(hub.send(anna.sign_in(&challenge)).0, 201);
    assert_eq!(
        hub.send(anna.sign_in(&challenge)),
        (401, error("challenge")),
        "replayed"
    );

    let foreign = Server::start(|_| ()).challenge();
    assert_eq!(
        hub.send(anna.sign_in(&foreign)),
        (401, error("challenge")),
        "not issued here"
    );
    assert_eq!(hub.send(anna.sign_in("")), (401, error("challenge")));
    let stranger = Device::new("Ben").sign_in(&hub.challenge());
    assert_eq!(hub.send(stranger), (403, error("unknown_device")));
}

#[test]
fn a_session_is_needed_and_ends() {
    let hub = Server::start(|_| ());
    let (_, token) = hub.signed_in("Anna");
    let account = |token| hub.send(Request::new("GET", "/v1/account").token(token));
    assert_eq!(account(&token).0, 200);
    let shouted = token.to_uppercase();
    for bad in ["", "x", &token[1..], &shouted] {
        assert_eq!(account(bad), (401, error("session")), "{bad}");
    }
    for (method, path) in [
        ("DELETE", "/v1/account"),
        ("PATCH", "/v1/account"),
        ("GET", "/v1/devices"),
        ("POST", "/v1/devices"),
        ("DELETE", "/v1/devices/{id}"),
        ("GET", "/v1/friends"),
        ("DELETE", "/v1/guests/{id}"),
        ("POST", "/v1/friends"),
        ("PUT", "/v1/friends/{id}"),
        ("DELETE", "/v1/friends/{id}"),
        ("POST", "/v1/invite-codes"),
        ("DELETE", "/v1/session"),
        ("GET", "/v1/instances"),
        ("POST", "/v1/instances"),
        ("DELETE", "/v1/instances/{id}"),
        ("PATCH", "/v1/instances/{id}"),
        ("DELETE", "/v1/instances/{id}/players/{account}"),
        ("GET", "/v1/instances/{id}/bans"),
        ("PUT", "/v1/instances/{id}/bans/{account}"),
        ("DELETE", "/v1/instances/{id}/bans/{account}"),
        ("GET", "/v1/instances/{id}/moderators"),
        ("PUT", "/v1/instances/{id}/moderators/{account}"),
        ("DELETE", "/v1/instances/{id}/moderators/{account}"),
        ("POST", "/v1/instances/{id}/links"),
        ("POST", "/v1/instances/{id}/tokens"),
        ("POST", "/v1/guests"),
        ("GET", "/v1/packages"),
        ("POST", "/v1/packages"),
        ("GET", "/v1/packages/{id}"),
        ("DELETE", "/v1/packages/{id}"),
    ] {
        let mut request = Request::new(method, path).id("x");
        request.account = "x";
        assert_eq!(hub.send(request), (401, error("session")), "{method} {path}");
    }
    assert_eq!(hub.send(Request::new("DELETE", "/v1/session").token(&token)).0, 204);
    assert_eq!(account(&token), (401, error("session")));
}

#[test]
fn data_outlives_the_hub_and_holds_no_secret() {
    let first = Server::start(|_| ());
    let anna = first.account("Anna");
    let code = first.invite();
    let (_, session) = first.send(anna.sign_in(&first.challenge()));
    let token = client::text(&session["token"]);

    // A second hub on the same data stands for a restart.
    let second = Server::start(|c| c.data = first.data.clone());
    assert_eq!(second.send(Request::new("GET", "/v1/account").token(&token)).0, 200);
    let old = first.challenge();
    assert_eq!(
        second.send(anna.sign_in(&old)),
        (401, error("challenge")),
        "from before"
    );

    let mut stored = Vec::new();
    for file in std::fs::read_dir(&first.data).unwrap() {
        stored.extend(std::fs::read(file.unwrap().path()).unwrap_or_default());
    }
    let holds = |text: &str| stored.windows(text.len()).any(|w| w == text.as_bytes());
    assert!(holds(&anna.public_key()), "the search works");
    assert!(!holds(&token) && !holds(&code) && !holds(&code.replace('-', "")));
}

#[test]
fn malformed_and_oversized_requests_are_refused() {
    let hub = Server::start(|_| ());
    let sign_in = |body| hub.send(Request::new("POST", "/v1/sessions").body(body));
    // One byte over the limit: the hub reads it all, so its answer is not lost to a reset connection.
    let empty = json!({ "public_key": "" }).to_string().len();
    let body = |bytes: usize| json!({ "public_key": "x".repeat(bytes - empty) });
    assert_eq!(sign_in(body(4097)), (413, error("too_large")));
    assert_eq!(sign_in(body(4096)), (400, error("body")), "a field is missing");
    assert_eq!(sign_in(json!([])), (400, error("body")));
    let mut extra = Device::new("Anna").sign_in(&hub.challenge());
    extra.body.as_mut().unwrap()["admin"] = true.into();
    assert_eq!(hub.send(extra), (400, error("body")), "an unknown field");

    let raw = |request: &str| hub.raw(format!("{request}Host: x\r\nConnection: close\r\n\r\n").as_bytes());
    assert!(raw("GET /v1/nothing HTTP/1.1\r\n").ends_with("{\"error\":\"route\"}"));
    assert!(raw("PATCH /v1/friends HTTP/1.1\r\n").ends_with("{\"error\":\"method\"}"));
    let head = raw("GET /openapi.json HTTP/1.1\r\n").to_lowercase();
    assert!(head.contains("cache-control: no-store") && head.contains("application/json"));
    let long = format!("GET / HTTP/1.1\r\nX: {}", "x".repeat(16 * 1024));
    assert!(
        hub.raw(long.as_bytes()).starts_with("HTTP/1.1 431"),
        "a head without end"
    );
}

#[test]
fn a_link_has_bounds_and_an_instance_needs_a_node() {
    let hub = Server::start(|_| ());
    let (_, anna) = hub.signed_in("Anna");
    let open = |body| hub.send(Request::new("POST", "/v1/instances").token(&anna).body(body));
    assert_eq!(open(json!({})), (502, error("node_unreachable")), "none is configured");
    assert_eq!(open(json!({ "max_players": 0 })), (400, error("body")));
    let link = |uses: i64, expires_in: i64| {
        let body = json!({ "uses": uses, "expires_in": expires_in });
        let path = "/v1/instances/{id}/links";
        hub.send(
            Request::new("POST", path)
                .token(&anna)
                .id("0123456789abcdef")
                .body(body),
        )
    };
    for (uses, expires_in) in [(0, 60), (101, 60), (-1, 60), (1, 0), (1, 7 * 24 * 60 * 60 + 1)] {
        assert_eq!(link(uses, expires_in), (400, error("body")), "{uses}, {expires_in}");
    }
    assert_eq!(
        link(100, 7 * 24 * 60 * 60),
        (404, error("not_found")),
        "within the bounds"
    );
}

#[test]
fn slow_requests_end() {
    let hub = Server::start(|c| c.patience = Duration::from_millis(300));
    let start = Instant::now();
    let head = "POST /v1/sessions HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 9\r\n\r\n";
    let answer = hub.raw(format!("{head}{{").as_bytes());
    assert!(
        answer.starts_with("HTTP/1.1 408") && answer.ends_with("{\"error\":\"slow\"}"),
        "{answer}"
    );
    // A head that never ends, and a connection that says nothing. How they are closed does not matter.
    for begun in ["GET / HTTP/1.1\r\nHost", ""] {
        let mut stream = TcpStream::connect(hub.address).unwrap();
        stream.write_all(begun.as_bytes()).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let end = stream.read_to_end(&mut Vec::new());
        let waited = end.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::TimedOut);
        assert!(!waited, "{begun:?}: {end:?}");
    }
    assert!(start.elapsed() < Duration::from_secs(15));
}

#[test]
fn rates_count_per_address_behind_a_proxy() {
    let hub = Server::start(|_| ());
    let anna = hub.account("Anna");
    let guess = |from| {
        let mut r = Device::new("Ben").sign_in("");
        r.from = from;
        hub.send(r)
    };
    for _ in 0..10 {
        assert_eq!(guess("1.2.3.4").0, 401);
    }
    assert_eq!(guess("1.2.3.4"), (429, error("rate")));
    assert_eq!(guess("9.9.9.9, 1.2.3.4").0, 429, "a claim in front changes nothing");
    assert_eq!(hub.send(anna.sign_in(&hub.challenge()).from("1.2.3.5")).0, 201);

    let open = Server::start(|c| c.trusted_proxies.clear());
    for i in 0..10 {
        let from = format!("1.2.3.{i}");
        assert_eq!(open.send(Device::new("Ben").sign_in("").from(&from)).0, 401);
    }
    assert_eq!(
        open.send(Device::new("Ben").sign_in("").from("1.2.3.99")).0,
        429,
        "nobody's proxy"
    );
}

#[test]
fn an_account_can_ask_only_so_often() {
    let hub = Server::start(|_| ());
    let (_, anna) = hub.signed_in("Anna");
    let ask = || {
        hub.send(
            Request::new("POST", "/v1/friends")
                .token(&anna)
                .body(json!({ "name": "Nobody" })),
        )
    };
    for _ in 0..20 {
        assert_eq!(ask().0, 404);
    }
    assert_eq!(ask(), (429, error("rate")));
}
