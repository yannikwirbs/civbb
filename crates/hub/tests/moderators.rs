//! What a moderator does to others in an instance, and the owner to a moderator (#312, ADR 0231), over HTTP and with a real node.

use std::io::{Read, Write};
use std::net::TcpStream;

use civbb_client::net::{Event, Link};
use serde_json::{Value, json};

use crate::client::{Request, Server};
use crate::node::Node as Stub;
use crate::owners::open;
use crate::removal::{Home, ask, error, joined, refused, ticket, wait_for};

const PLAYER: &str = "/v1/instances/{id}/players/{account}";
const BAN: &str = "/v1/instances/{id}/bans/{account}";
const MODERATOR: &str = "/v1/instances/{id}/moderators/{account}";

fn rule(hub: &Server, token: &str, method: &str, path: &str, id: &str, account: &str) -> (u16, Value) {
    let mut request = Request::new(method, path).token(token).id(id);
    request.account = account;
    hub.send(request)
}

fn befriend(hub: &Server, (one, name): (&str, &str), (other, other_name): (&str, &str)) {
    for (token, name) in [(one, other_name), (other, name)] {
        let ask = Request::new("POST", "/v1/friends").token(token);
        assert_eq!(hub.send(ask.body(json!({ "name": name }))).0, 200);
    }
}

#[test]
fn a_moderators_kick_and_ban_reach_the_node_and_an_owners_reaches_a_moderator() {
    let mut home = None;
    let hub = Server::start(|c| {
        let (node, settings) = Home::start(&civbb_hub::key(&c.data).unwrap());
        home = Some(node);
        c.nodes.push(settings);
    });
    let (own, anna) = hub.signed_in("Anna");
    let (his, ben) = hub.signed_in("Ben");
    let (who, cem) = hub.signed_in("Cem");
    befriend(&hub, (&anna, "Anna"), (&ben, "Ben"));
    let id = open(&hub, &anna, "public");
    let left = |e: &Event| matches!(e, Event::PlayerLeft { .. });
    let mut host = joined(ticket(&hub, &anna, &id));
    let mut guest = joined(ticket(&hub, &cem, &id));
    assert_eq!(rule(&hub, &ben, "DELETE", PLAYER, &id, &who), (404, error("not_found")));
    assert_eq!(rule(&hub, &anna, "PUT", MODERATOR, &id, &his).0, 204);

    assert_eq!(rule(&hub, &ben, "DELETE", PLAYER, &id, &who).0, 204);
    refused(&mut guest);
    wait_for(&mut host, left);
    assert_eq!(ask(&hub, &cem, &id), (403, error("kicked")));
    assert_eq!(rule(&hub, &ben, "DELETE", BAN, &id, &who).0, 204);
    let mut guest = joined(ticket(&hub, &cem, &id));
    assert_eq!(rule(&hub, &ben, "PUT", BAN, &id, &who).0, 204);
    refused(&mut guest);
    wait_for(&mut host, left);
    assert_eq!(ask(&hub, &cem, &id), (403, error("banned")));
    for (method, path) in [("DELETE", PLAYER), ("PUT", BAN)] {
        assert_eq!(rule(&hub, &ben, method, path, &id, &own), (403, error("protected")));
    }

    let mut moderator = joined(ticket(&hub, &ben, &id));
    let unused = ticket(&hub, &ben, &id);
    assert_eq!(rule(&hub, &anna, "PUT", BAN, &id, &his).0, 204);
    refused(&mut moderator);
    refused(&mut Link::connect(unused).unwrap());
    assert_eq!(rule(&hub, &ben, "DELETE", BAN, &id, &his), (404, error("not_found")));
    assert_eq!(ask(&hub, &ben, &id), (403, error("banned")));
}

#[test]
fn a_right_that_ends_during_a_request_gives_no_token_and_strangers_look_like_nobody() {
    let node = Stub::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (_, anna) = hub.signed_in("Anna");
    let (his, ben) = hub.signed_in("Ben");
    let (stranger, _) = hub.signed_in("Cem");
    befriend(&hub, (&anna, "Anna"), (&ben, "Ben"));
    let id = open(&hub, &anna, "invite_only");
    let nobody = "000102030405060708090a0b0c0d0e0f";
    for method in ["PUT", "DELETE"] {
        for whom in [stranger.as_str(), nobody, "x"] {
            let answer = rule(&hub, &anna, method, MODERATOR, &id, whom);
            assert_eq!(answer, (404, error("not_found")), "{method} {whom}");
        }
    }

    // It is what lets him in here, and it ends while his node is being asked.
    assert_eq!(rule(&hub, &anna, "PUT", MODERATOR, &id, &his).0, 204);
    assert_eq!(ask(&hub, &ben, &id).0, 201);
    let remove = format!(
        "DELETE /v1/instances/{id}/moderators/{his} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {anna}\r\n\r\n"
    );
    let address = hub.address;
    node.state().before = Some(Box::new(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(remove.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 204"), "{answer}");
    }));
    assert_eq!(ask(&hub, &ben, &id), (404, error("not_found")));
}
