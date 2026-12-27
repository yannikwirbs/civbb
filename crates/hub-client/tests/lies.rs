//! What a hub answers that is damaged or wants to do harm: the client gives none of it to its caller (#305).

use std::fmt::Debug;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use civbb_hub_client::{Error, Hub, Kind, Presence, Role};
use civbb_protocol::InstanceId;
use ed25519_dalek::SigningKey;
use serde_json::{Value, json};

const ID: &str = "000102030405060708090a0b0c0d0e0f";

/// A client of a hub that signs everybody in and gives this answer to everything else.
fn hub(head: &str, body: String) -> Hub {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let head = head.to_owned();
    // Runs until the test's process ends.
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (head, body) = match asked(&stream).as_str() {
                "/v1/challenges" => ("201 X", r#"{"challenge":"c"}"#),
                "/v1/sessions" => ("201 X", r#"{"token":"t"}"#),
                _ => (head.as_str(), body.as_str()),
            };
            let length = body.len();
            // Fails when the client has read enough.
            let _ = write!(
                stream,
                "HTTP/1.1 {head}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            );
        }
    });
    Hub::new(&url, SigningKey::from_bytes(&[1; 32])).unwrap()
}

/// Reads a request; its path.
fn asked(stream: &TcpStream) -> String {
    let mut reader = BufReader::new(stream);
    let (mut first, mut length) = (String::new(), 0);
    reader.read_line(&mut first).unwrap();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() < 3 {
            break;
        }
        if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap();
        }
    }
    reader.read_exact(&mut vec![0; length]).unwrap();
    first.split(' ').nth(1).unwrap_or_default().to_owned()
}

fn says(answer: Value) -> Hub {
    hub("200 X", answer.to_string())
}

/// Why an answer is none.
fn no_hub<T: Debug>(answer: Result<T, Error>) -> String {
    match answer {
        Err(e @ Error::NoHub(_)) => e.to_string(),
        other => panic!("{other:?}"),
    }
}

/// The answer with what it needs to join instance 7, and one field of it changed.
fn ticket(field: &str, value: Value) -> Hub {
    let mut token = [0; 152];
    token[40] = 7;
    let mut all = json!({
        "token": civbb_protocol::hex::encode(&token), "expires_in": 60, "address": "node.example.org:7777", "certificate": "00ff",
    });
    all[field] = value;
    says(all)
}

#[test]
fn accounts_have_ids_and_plain_names() {
    let account = |id: &str, name: &str| says(json!({ "id": id, "name": name })).account();
    assert_eq!(account(ID, "Anna_9").unwrap().name, "Anna_9");
    for id in ["", "../account", &ID[2..], &ID.to_uppercase()] {
        assert!(no_hub(account(id, "Anna")).contains("id of an account"), "{id}");
    }
    let long = "a".repeat(21);
    for name in ["", "A\u{1b}[2J", "Ann\u{430}", "An\u{202e}na", &long] {
        assert!(no_hub(account(ID, name)).contains("name of an account"), "{name:?}");
    }
}

#[test]
fn lists_and_answers_end() {
    let friend = json!({ "account": { "id": ID, "name": "Anna" }, "state": "friends" });
    let friends = |n| says(json!({ "friends": vec![friend.clone(); n] })).friends();
    assert_eq!(friends(10_000).unwrap().len(), 10_000);
    assert!(no_hub(friends(10_001)).contains("entries"));
    // Longer than what the client reads.
    let long = hub("200 X", format!("{{}}{}", " ".repeat(5 << 20)));
    assert!(no_hub(long.instances()).contains("bytes"));

    // Nor does its text fill the screen or turn it.
    let bad = says(json!({ "friends": [{ "account": { "id": ID, "name": "Anna" }, "state": "\u{1b}".repeat(9999) }] }));
    let error = no_hub(bad.friends());
    assert!(error.len() < 400 && !error.contains('\u{1b}'), "{error}");
}

#[test]
fn instances_have_ids_and_short_names_of_nodes() {
    let instance = |id: &str, node: &str| {
        let owner = json!({ "id": ID, "name": "Anna" });
        let all = json!({ "id": id, "owner": owner, "node": node, "type": "public", "locked": false });
        says(all).open_instance(Kind::Public)
    };
    let good = instance("000000000000000a", &"n\n".repeat(999)).unwrap();
    assert_eq!((good.id, good.node), (InstanceId(10), "n ".repeat(150)));
    assert!(no_hub(instance("a", "home")).contains("id of an instance"));
    for code in ["", "AB\r\nCD", "AB#CD", &"A".repeat(65)] {
        let link = says(json!({ "code": code })).link(InstanceId(7), 1, Duration::from_secs(1));
        assert!(no_hub(link).contains("code of its link"), "{code:?}");
    }
}

#[test]
fn what_a_newer_hub_says_leaves_the_rest_readable_and_damage_is_refused() {
    let account = json!({ "id": ID, "name": "Anna" });
    let instance = |kind: Value| json!({ "id": "000000000000000a", "owner": account, "node": "home", "type": kind, "locked": true });
    let all = says(json!({ "instances": [instance(json!("group")), instance(json!("friends_plus"))] }));
    let kinds: Vec<_> = all.instances().unwrap().iter().map(|i| i.kind).collect();
    assert_eq!(kinds, [None, Some(Kind::FriendsPlus)]);
    let friend = |more: Value| {
        let mut one = json!({ "account": account, "state": "friends" });
        one.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        says(json!({ "friends": [one] })).friends()
    };
    let presence = |more| friend(more).unwrap().remove(0).presence;
    assert_eq!(presence(json!({})), Presence::Unknown);
    assert_eq!(presence(json!({ "presence": "dreaming" })), Presence::Unknown);
    assert_eq!(presence(json!({ "presence": "online" })), Presence::Online(None));
    // An instance is told only of who is online.
    let odd = json!({ "presence": "offline", "instance": instance(json!("public")) });
    assert_eq!(presence(odd), Presence::Offline);

    let mut bad = instance(json!("public"));
    bad["id"] = json!("../x");
    let bad = friend(json!({ "presence": "online", "instance": bad }));
    assert!(no_hub(bad).contains("id of an instance"));
    let code = says(json!({ "code": "AB\u{1b}[2J", "expires_in": 1 })).invite();
    assert!(no_hub(code).contains("invite code"));
    let banned = says(json!({ "accounts": vec![account.clone(); 10_001] })).banned(InstanceId(7));
    assert!(no_hub(banned).contains("entries"));
    let head = format!("403 X\r\nRetry-After: {}", u64::MAX);
    let kicked = hub(&head, r#"{"error":"kicked"}"#.into())
        .ticket(InstanceId(7))
        .unwrap_err();
    assert!(kicked.to_string().ends_with("in 60 min"), "{kicked}");
}

#[test]
fn only_a_role_that_is_known_gives_a_right_and_moderators_are_accounts() {
    let role = |role: Option<Value>| {
        let owner = json!({ "id": ID, "name": "Anna" });
        let mut one =
            json!({ "id": "000000000000000a", "owner": owner, "node": "home", "type": "public", "locked": false });
        if let Some(role) = role {
            one["role"] = role;
        }
        let all = says(json!({ "instances": [one] })).instances();
        all.map(|all| all[0].role)
    };
    for (said, meant) in [
        (Some("owner"), Role::Owner),
        (Some("moderator"), Role::Moderator),
        (Some("visitor"), Role::Visitor),
        // A newer hub's, an older one's.
        (Some("Owner"), Role::Visitor),
        (Some("curator\u{1b}[2J"), Role::Visitor),
        (None, Role::Visitor),
    ] {
        assert_eq!(role(said.map(Value::from)).unwrap(), meant, "{said:?}");
    }
    for odd in [json!(true), json!(null), json!(["owner"]), json!({ "owner": null })] {
        no_hub(role(Some(odd)));
    }

    let moderators = |accounts: Vec<Value>| says(json!({ "accounts": accounts })).moderators(InstanceId(7));
    let anna = json!({ "id": ID, "name": "Anna" });
    assert_eq!(moderators(vec![anna.clone()]).unwrap()[0].name, "Anna");
    assert!(no_hub(moderators(vec![anna; 10_001])).contains("entries"));
    let named = no_hub(moderators(vec![json!({ "id": ID, "name": "A\u{1b}[2J" })]));
    assert!(named.contains("name of an account"), "{named}");
    let id = no_hub(moderators(vec![json!({ "id": "../x", "name": "Anna" })]));
    assert!(id.contains("id of an account"), "{id}");
    let muted = |accounts: Vec<Value>| says(json!({ "accounts": accounts })).muted(InstanceId(7));
    assert_eq!(
        muted(vec![json!({ "id": ID, "name": "Anna" })]).unwrap()[0].name,
        "Anna"
    );
    assert!(no_hub(muted(vec![json!({ "id": ID, "name": "Anna" }); 10_001])).contains("entries"));
    let named = no_hub(muted(vec![json!({ "id": ID, "name": "A\u{1b}[2J" })]));
    assert!(named.contains("name of an account"), "{named}");
    let inside = |accounts: Vec<Value>| says(json!({ "accounts": accounts })).inside(InstanceId(7));
    assert_eq!(
        inside(vec![json!({ "id": ID, "name": "Anna" })]).unwrap()[0].name,
        "Anna"
    );
    assert!(no_hub(inside(vec![json!({ "id": ID, "name": "Anna" }); 10_001])).contains("entries"));
    let named = no_hub(inside(vec![json!({ "id": ID, "name": "A\u{1b}[2J" })]));
    assert!(named.contains("name of an account"), "{named}");
    let names = |accounts: Vec<Value>, who: civbb_protocol::AccountId| {
        says(json!({ "accounts": accounts })).names(InstanceId(7), &[who])
    };
    let asked = civbb_protocol::AccountId(std::array::from_fn(|i| i as u8));
    let anna = json!({ "id": ID, "name": "Anna" });
    assert_eq!(names(vec![anna.clone()], asked).unwrap()[0].name, "Anna");
    // Nobody who was not asked for.
    assert!(
        names(vec![anna], civbb_protocol::AccountId([9; 16]))
            .unwrap()
            .is_empty()
    );
    let named = no_hub(names(vec![json!({ "id": ID, "name": "A\u{1b}[2J" })], asked));
    assert!(named.contains("name of an account"), "{named}");
    let refusal = hub("403 X", r#"{"error":"protected"}"#.into());
    let error = refusal
        .unmute(InstanceId(7), civbb_protocol::AccountId([0; 16]))
        .unwrap_err();
    assert!(error.is("protected"), "{error}");
    let refusal = hub("403 X", r#"{"error":"protected"}"#.into());
    let error = refusal
        .kick(InstanceId(7), civbb_protocol::AccountId([0; 16]))
        .unwrap_err();
    assert!(
        error.is("protected") && error.to_string().contains("only the owner"),
        "{error}"
    );
}

#[test]
fn a_ticket_is_for_the_instance_asked_for_and_a_node() {
    let seven = InstanceId(7);
    let good = ticket("expires_in", json!(60)).ticket(seven).unwrap();
    assert_eq!(
        (good.address.as_str(), good.certificate),
        ("node.example.org:7777", vec![0, 255])
    );
    let good = ticket("address", json!("[::1]:7777")).ticket(seven).unwrap();
    assert_eq!(good.address, "[::1]:7777");
    for (field, value, why) in [
        ("token", "00".repeat(152), "another instance"),
        ("token", "00".repeat(151), "token is none"),
        ("certificate", "0".into(), "certificate"),
        ("certificate", "00".repeat(16 * 1024 + 1), "certificate"),
        ("address", "node.example.org".into(), "address"),
        ("address", "node.example.org:0".into(), "address"),
        ("address", ":7777".into(), "address"),
        ("address", "a b:7777".into(), "address"),
        ("address", format!("{}:7777", "a".repeat(256)), "address"),
    ] {
        let error = no_hub(ticket(field, json!(value)).ticket(seven));
        assert!(error.contains(why), "{field}: {error}");
    }
}

#[test]
fn nobody_is_told_to_wait_for_ever() {
    let head = format!("429 X\r\nRetry-After: {}", u64::MAX);
    let error = hub(&head, r#"{"error":"rate"}"#.into()).account().unwrap_err();
    assert_eq!(error.again(), Some(Duration::from_secs(60 * 60)));
}
