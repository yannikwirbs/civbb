//! Who gets the names of the players in an instance (#322, ADR 0242).

use serde_json::{Value, json};

use crate::client::{Request, Server};
use crate::node::Node;
use crate::owners::open;
use crate::removal::error;

fn names(hub: &Server, token: &str, id: &str, who: &[&str]) -> (u16, Value) {
    let request = Request::new("POST", "/v1/instances/{id}/names").token(token);
    hub.send(request.id(id).body(json!({ "accounts": who })))
}

#[test]
fn who_may_join_an_instance_hears_the_names_of_the_accounts_asked_for() {
    let node = Node::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (own, anna) = hub.signed_in("Anna");
    let (who, ben) = hub.signed_in("Ben");
    let id = open(&hub, &anna, "public");
    let known = |name: &str, account: &str| json!({ "id": account, "name": name });

    // Unknown ids and ones that are none are left out; nobody has to be inside.
    let unknown = "0".repeat(32);
    let (status, answer) = names(&hub, &anna, &id, &[&who, &unknown, "x", ""]);
    assert_eq!((status, answer), (200, json!({ "accounts": [known("Ben", &who)] })));
    let (status, answer) = names(&hub, &ben, &id, &[&own]);
    assert_eq!((status, answer), (200, json!({ "accounts": [known("Anna", &own)] })));

    let body = (400, error("body"));
    assert_eq!(names(&hub, &ben, &id, &[]), body);
    assert_eq!(names(&hub, &ben, &id, &[own.as_str(); 101]), body);
    let (status, answer) = names(&hub, &ben, &id, &[own.as_str(); 100]);
    assert_eq!((status, answer["accounts"].as_array().unwrap().len()), (200, 100));

    assert_eq!(names(&hub, "", &id, &[&own]), (401, error("session")));
    let private = open(&hub, &anna, "invite_only");
    assert_eq!(names(&hub, &ben, &private, &[&own]), (404, error("not_found")));
    let mut ban = Request::new("PUT", "/v1/instances/{id}/bans/{account}")
        .token(&anna)
        .id(&id);
    ban.account = &who;
    assert_eq!(hub.send(ban).0, 204);
    assert_eq!(names(&hub, &ben, &id, &[&own]), (403, error("banned")));
}
