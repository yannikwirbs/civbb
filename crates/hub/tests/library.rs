//! The hub's client library against a hub (#305): from invite codes to a token each for the same instance, and to being friends.

use std::time::Duration;

use civbb_hub_client::{Account, Friend, Instance, Kind, Link, Presence, Role, State};
use civbb_protocol::token::{Claims, VerifyingKey};
use civbb_protocol::{Token, hex};

use crate::client::Server;
use crate::fetch::{device, refused, start};
use crate::node::Node;

const HOUR: Duration = Duration::from_secs(60 * 60);

/// What a node reads in a token of this hub.
fn claims(hub: &Server, token: &Token) -> Claims {
    let key = hex::array(&civbb_hub::key(&hub.data).unwrap()).unwrap();
    token.verify(&VerifyingKey::from_bytes(&key).unwrap()).unwrap()
}

/// The owner's instance, as those see it who may only join.
fn to_visitor(instance: &Instance) -> Instance {
    Instance {
        role: Role::Visitor,
        ..instance.clone()
    }
}

#[test]
fn two_accounts_get_from_invite_codes_into_one_instance() {
    let node = Node::start();
    let server = Server::start(|c| {
        c.host.clear();
        c.nodes.push(node.config.clone());
    });
    let (anna, ben) = (device(&server, "Anna"), device(&server, "Ben"));
    let her = anna.register("Anna", &server.invite()).unwrap();
    let his = ben.register("Ben", &server.invite()).unwrap();
    assert_eq!((anna.account().unwrap(), her.name.as_str()), (her.clone(), "Anna"));

    let instance = anna.open_instance(Kind::InviteOnly).unwrap();
    assert_eq!((&instance.owner, instance.node.as_str()), (&her, "home"));
    assert_eq!((instance.kind, instance.locked), (Some(Kind::InviteOnly), false));
    assert_eq!(node.state().open.keys().collect::<Vec<_>>(), [&instance.id.0]);
    assert_eq!(refused(ben.ticket(instance.id)), "not_found");
    // Passed on as text.
    let link = anna.link(instance.id, 1, HOUR).unwrap().to_string();
    let link: Link = link.parse().unwrap();
    assert_eq!(instance.role, Role::Owner);
    let to_ben = to_visitor(&instance);
    assert_eq!(ben.enter(&link).unwrap(), to_ben);
    assert_eq!(ben.instances().unwrap(), [to_ben]);
    assert_eq!(refused(ben.link(instance.id, 1, HOUR)), "not_found", "a guest's");

    for (hub, who) in [(&anna, &her), (&ben, &his)] {
        let ticket = hub.ticket(instance.id).unwrap();
        assert_eq!(
            (ticket.address.as_str(), ticket.certificate),
            ("127.0.0.1:1", b"x".to_vec())
        );
        let first = claims(&server, &ticket.token);
        assert_eq!((first.instance, first.account), (instance.id, who.id));
        // After a lost connection.
        let second = claims(&server, &hub.ticket(instance.id).unwrap().token);
        assert_eq!((second.instance, second.account), (instance.id, who.id));
        assert_ne!(first.id, second.id);
    }
    // The node starts anew: away for a moment, and then without its instances.
    node.state().away = true;
    let away = ben.ticket(instance.id).unwrap_err();
    assert!(away.is("node_unreachable") && away.again().is_some(), "{away}");
    *node.state() = Default::default();
    ben.ticket(instance.id).unwrap();
    assert_eq!(node.state().open.len(), 1);

    assert_eq!(refused(ben.close_instance(instance.id)), "not_found");
    anna.close_instance(instance.id).unwrap();
    assert_eq!(ben.instances().unwrap(), []);
    assert_eq!(refused(ben.ticket(instance.id)), "not_found");
    assert_eq!(refused(ben.enter(&link)), "link");
    // Its code is not sent to a hub that it is not of.
    let others: Link = "https://hub.example.org/join#ABCD-EFGH".parse().unwrap();
    let error = ben.enter(&others).unwrap_err();
    assert!(
        error.is("link") && error.to_string().contains("hub.example.org"),
        "{error}"
    );
}

#[test]
fn friends_are_asked_and_answered() {
    let server = start();
    let (anna, ben) = (device(&server, "Anna"), device(&server, "Ben"));
    let her = anna.register("Anna", &server.invite()).unwrap();
    let his = ben.register("Ben", &server.invite()).unwrap();
    let friend = |account: &Account, state| Friend {
        account: account.clone(),
        state,
        presence: Presence::Unknown,
    };
    assert_eq!(anna.friends().unwrap(), []);
    assert_eq!(anna.ask_friend("ben").unwrap(), friend(&his, State::Asked));
    assert_eq!(anna.friends().unwrap(), [friend(&his, State::Asked)]);
    assert_eq!(ben.friends().unwrap(), [friend(&her, State::Asking)]);
    assert_eq!(refused(anna.accept_friend(his.id)), "not_found", "her own question");
    assert_eq!(ben.accept_friend(her.id).unwrap(), friend(&her, State::Friends));
    let offline = Friend {
        presence: Presence::Offline,
        ..friend(&his, State::Friends)
    };
    assert_eq!(anna.friends().unwrap(), [offline], "this hub has no nodes");
    anna.remove_friend(his.id).unwrap();
    assert_eq!(refused(anna.remove_friend(his.id)), "not_found");
    assert_eq!(ben.friends().unwrap(), []);
    assert_eq!(refused(ben.ask_friend("Ben")), "yourself");
    assert_eq!(refused(ben.ask_friend("Nobody")), "not_found");
}

#[test]
fn an_owner_rules_and_a_friend_hides_leaves_and_signs_out() {
    let node = Node::start();
    let server = Server::start(|c| {
        c.host.clear();
        c.nodes.push(node.config.clone());
    });
    node.state().who = Some(Vec::new());
    let (anna, ben) = (device(&server, "Anna"), device(&server, "Ben"));
    let her = anna.register("Anna", &server.invite()).unwrap();
    // By a code of hers.
    let code = anna.invite().unwrap();
    assert_eq!(code.expires_in, 14 * 24 * 60 * 60);
    let his = ben.register("Ben", &code.code).unwrap();
    ben.ask_friend("Anna").unwrap();
    anna.accept_friend(his.id).unwrap();
    let instance = anna.open_instance(Kind::FriendsOnly).unwrap();
    let id = instance.id;
    assert_eq!(instance.kind, Some(Kind::FriendsOnly));
    let to_ben = to_visitor(&instance);
    assert_eq!(ben.instances().unwrap(), std::slice::from_ref(&to_ben));

    // Online by the ticket, there for whom the instance is, and offline to everybody once hidden.
    let presence = |hub: &civbb_hub_client::Hub| hub.friends().unwrap().remove(0).presence;
    anna.ticket(id).unwrap();
    assert_eq!(presence(&ben), Presence::Online(Some(to_ben.clone())));
    anna.hide(true).unwrap();
    assert!(anna.hidden().unwrap() && !ben.hidden().unwrap());
    assert_eq!(presence(&ben), Presence::Offline);
    anna.hide(false).unwrap();

    assert!(anna.lock(id, true).unwrap().locked);
    let Presence::Online(Some(locked)) = presence(&ben) else {
        panic!("not there");
    };
    assert!(locked.locked);
    let shut = ben.ticket(id).unwrap_err();
    assert!(
        shut.is("locked") && shut.to_string().contains("only its owner and moderators"),
        "{shut}"
    );
    assert!(!anna.lock(id, false).unwrap().locked);
    ben.ticket(id).unwrap();

    anna.kick(id, his.id).unwrap();
    let kicked = ben.ticket(id).unwrap_err();
    assert_eq!(
        kicked.to_string(),
        "the owner or a moderator of the instance had you leave: you can come back in 5 min"
    );
    assert_eq!((kicked.is("kicked"), kicked.again()), (true, None));
    assert_eq!(anna.banned(id).unwrap(), []);
    anna.unban(id, his.id).unwrap();
    ben.ticket(id).unwrap();
    anna.ban(id, his.id).unwrap();
    let banned = ben.ticket(id).unwrap_err();
    assert!(
        banned.is("banned") && banned.to_string().contains("keeps you out"),
        "{banned}"
    );
    assert_eq!(anna.banned(id).unwrap(), std::slice::from_ref(&his));
    assert_eq!(presence(&ben), Presence::Online(None), "nor is he told where she is");
    anna.unban(id, his.id).unwrap();
    assert_eq!(refused(anna.unban(id, his.id)), "not_found");
    assert_eq!(refused(anna.kick(id, her.id)), "yourself");
    for answer in [
        ben.kick(id, her.id),
        ben.ban(id, her.id),
        ben.lock(id, true).map(|_| ()),
    ] {
        assert_eq!(refused(answer), "not_found");
    }

    let private = anna.open_instance(Kind::InviteOnly).unwrap().id;
    let link = anna.link(private, 1, HOUR).unwrap();
    ben.enter(&link).unwrap();
    assert_eq!(ben.instances().unwrap().len(), 2);
    ben.leave(private).unwrap();
    assert_eq!(ben.instances().unwrap(), [to_ben]);
    assert_eq!(refused(ben.leave(private)), "not_found");
    assert_eq!(refused(ben.ticket(private)), "not_found");

    ben.sign_out().unwrap();
    ben.sign_out().unwrap();
    assert_eq!(ben.account().unwrap(), his, "signed in anew");
}

#[test]
fn a_friend_moderates_for_an_owner() {
    let node = Node::start();
    let server = Server::start(|c| {
        c.host.clear();
        c.nodes.push(node.config.clone());
    });
    let (anna, ben, cem) = (device(&server, "Anna"), device(&server, "Ben"), device(&server, "Cem"));
    let her = anna.register("Anna", &server.invite()).unwrap();
    let his = ben.register("Ben", &server.invite()).unwrap();
    let other = cem.register("Cem", &server.invite()).unwrap();
    let id = anna.open_instance(Kind::Public).unwrap().id;
    assert_eq!(refused(anna.name_moderator(id, his.id)), "not_found", "no friend");
    ben.ask_friend("Anna").unwrap();
    anna.accept_friend(his.id).unwrap();
    let role = |hub: &civbb_hub_client::Hub| hub.instances().unwrap()[0].role;
    assert_eq!(role(&ben), Role::Visitor);
    anna.name_moderator(id, his.id).unwrap();
    assert_eq!(
        (role(&anna), role(&ben), role(&cem)),
        (Role::Owner, Role::Moderator, Role::Visitor)
    );
    for hub in [&anna, &ben] {
        assert_eq!(hub.moderators(id).unwrap(), std::slice::from_ref(&his));
    }
    assert_eq!(refused(cem.moderators(id)), "not_found");
    let asked = [his.id, civbb_protocol::AccountId([0; 16])];
    assert_eq!(anna.names(id, &asked).unwrap(), std::slice::from_ref(&his));

    let locked = ben.lock(id, true).unwrap();
    assert_eq!((locked.locked, locked.role), (true, Role::Moderator));
    ben.ticket(id).unwrap();
    assert_eq!(refused(cem.ticket(id)), "locked");
    ben.lock(id, false).unwrap();
    ben.kick(id, other.id).unwrap();
    assert_eq!(refused(cem.ticket(id)), "kicked");
    ben.ban(id, other.id).unwrap();
    assert_eq!(refused(cem.ticket(id)), "banned");
    assert_eq!(ben.banned(id).unwrap(), std::slice::from_ref(&other));
    ben.unban(id, other.id).unwrap();
    cem.ticket(id).unwrap();
    // The token just given counts.
    let names: Vec<_> = ben.inside(id).unwrap().into_iter().map(|a| a.name).collect();
    assert_eq!(names, ["Ben", "Cem"]);
    // Also when it is given while the node is still to hear of the ban.
    for _ in 0..5 {
        ben.ban(id, other.id).unwrap();
        ben.unban(id, other.id).unwrap();
        cem.ticket(id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert_eq!(ben.inside(id).unwrap().len(), 2);
    }
    assert_eq!(refused(cem.inside(id)), "not_found");
    ben.mute(id, other.id).unwrap();
    for hub in [&anna, &ben] {
        assert_eq!(hub.muted(id).unwrap(), std::slice::from_ref(&other));
    }
    assert_eq!(refused(cem.muted(id)), "not_found");
    assert_eq!(refused(cem.unmute(id, other.id)), "not_found");
    assert_eq!(refused(ben.mute(id, her.id)), "protected");
    anna.unmute(id, other.id).unwrap();
    assert_eq!(refused(anna.unmute(id, other.id)), "not_found");
    let error = ben.kick(id, her.id).unwrap_err();
    assert!(error.is("protected") && error.to_string().contains("owner"), "{error}");
    assert_eq!(refused(ben.name_moderator(id, other.id)), "not_found");

    anna.remove_moderator(id, his.id).unwrap();
    assert_eq!(refused(anna.remove_moderator(id, his.id)), "not_found");
    assert_eq!(refused(ben.kick(id, other.id)), "not_found");
    assert_eq!(role(&ben), Role::Visitor);
}

#[test]
fn who_makes_an_account_hears_what_is_wrong() {
    let server = start();
    let (anna, ben) = (device(&server, "Anna"), device(&server, "Ben"));
    let invite = server.invite();
    assert_eq!(refused(anna.account()), "unknown_device");
    assert_eq!(refused(anna.register("Anna", "0000-0000-0000-0000")), "invite");
    assert_eq!(refused(anna.register("An na", &invite)), "name");
    // As somebody types it.
    let her = anna.register("Anna", &invite.to_lowercase().replace('-', " ")).unwrap();
    assert_eq!(anna.account().unwrap(), her);
    assert_eq!(refused(ben.register("anna", &server.invite())), "name_taken");
    assert_eq!(refused(anna.register("Anna2", &server.invite())), "device_taken");
}
