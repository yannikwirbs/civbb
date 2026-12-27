//! That those who rule an instance are told who is in it, also whom a block keeps apart from them (#330, ADR 0249).

use serde_json::{Value, json};

use crate::client::{Request, Server, text};
use crate::node::Node;
use crate::owners::open;
use crate::presence::befriend;
use crate::removal::{error, until};

const PLAYERS: &str = "/v1/instances/{id}/players";

fn players(hub: &Server, token: &str, id: &str) -> (u16, Value) {
    hub.send(Request::new("GET", PLAYERS).token(token).id(id).from("1.1.1.9"))
}

/// Those listed, as `token` is told.
fn names(hub: &Server, token: &str, id: &str) -> Vec<String> {
    let (status, all) = players(hub, token, id);
    assert_eq!(status, 200, "{all}");
    let all = all["accounts"].as_array().unwrap().iter();
    all.map(|a| text(&a["name"])).collect()
}

#[test]
fn owner_and_moderators_are_told_everybody_inside() {
    let node = Node::start();
    let hub = Server::start(|c| c.nodes.push(node.config.clone()));
    let (anna_id, anna) = hub.signed_in("Anna");
    let (ben_id, ben) = hub.signed_in("ben");
    let (cem_id, cem) = hub.signed_in("Cem");
    let (dora_id, dora) = hub.signed_in("Dora");
    let (_, emil) = hub.signed_in("Emil");
    befriend(&hub, (&anna, "Anna"), (&ben, "ben"));
    let id = open(&hub, &anna, "public");
    let moderator = Request::new("PUT", "/v1/instances/{id}/moderators/{account}");
    let mut moderator = moderator.token(&anna).id(&id);
    moderator.account = &ben_id;
    assert_eq!(hub.send(moderator).0, 204);
    let hide = Request::new("PATCH", "/v1/account").token(&dora);
    assert_eq!(hub.send(hide.body(json!({ "hidden": true }))).0, 200);

    let number = u64::from_str_radix(&id, 16).unwrap();
    let inside = [&dora_id, &cem_id, &ben_id, &anna_id];
    node.state().who = Some(inside.map(|who| (number, who.clone())).to_vec());
    until("the node was asked", || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        names(&hub, &anna, &id).len() == 4
    });
    for token in [&anna, &ben] {
        assert_eq!(names(&hub, token, &id), ["Anna", "ben", "Cem", "Dora"]);
    }
    for token in [&cem, &emil] {
        assert_eq!(players(&hub, token, &id), (404, error("not_found")));
    }

    // Who has blocked the owner is named all the same, and can be kicked.
    let block = Request::new("PUT", "/v1/blocks/{id}").token(&cem).id(&anna_id);
    assert_eq!(hub.send(block).0, 204);
    assert_eq!(names(&hub, &anna, &id), ["Anna", "ben", "Cem", "Dora"]);
    let mut kick = Request::new("DELETE", "/v1/instances/{id}/players/{account}")
        .token(&anna)
        .id(&id);
    kick.account = &cem_id;
    assert_eq!(hub.send(kick).0, 204);
    // At once, though the node still has him.
    assert_eq!(names(&hub, &anna, &id), ["Anna", "ben", "Dora"]);
    let mut ban = Request::new("PUT", "/v1/instances/{id}/bans/{account}")
        .token(&anna)
        .id(&id);
    ban.account = &dora_id;
    assert_eq!(hub.send(ban).0, 204);
    assert_eq!(names(&hub, &anna, &id), ["Anna", "ben"]);

    // A kicked moderator is told why they hear nothing.
    let mut kick = Request::new("DELETE", "/v1/instances/{id}/players/{account}")
        .token(&anna)
        .id(&id);
    kick.account = &ben_id;
    assert_eq!(hub.send(kick).0, 204);
    assert_eq!(players(&hub, &ben, &id), (403, error("kicked")));
}
