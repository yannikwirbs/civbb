//! What a world's scripts share between two clients on a real node (ADR 0298).

use std::time::{Duration, Instant};

use civbb_client::net::shared::{Answer, News};
use civbb_client::net::{Connect, Link, Network, Status};
use civbb_node::{Config, Node};
use civbb_protocol::script::{Owner, Request, Script, State, To};
use civbb_protocol::{InstanceId, PlayerId};

const WAIT: Duration = Duration::from_secs(10);
const DOOR: Script = Script { object: 7, script: 2 };

fn node(rt: &tokio::runtime::Runtime) -> Node {
    rt.block_on(async {
        Node::start(Config {
            listen: "127.0.0.1:0".parse().expect("address"),
            instances: vec![InstanceId(1)],
            ..Config::default()
        })
    })
    .expect("node starts")
}

fn network(node: &Node) -> Network {
    let link = Link::connect(Connect {
        addr: node.addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    });
    Network::new(link.expect("network thread"))
}

/// Receives until `done` gives something.
fn until<T>(net: &mut Network, what: &str, mut done: impl FnMut(&mut Network) -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        net.receive();
        if let Some(found) = done(net) {
            return found;
        }
        assert!(start.elapsed() < WAIT, "no {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A client in the instance whose scripts are `module`, and the node's answer to that.
fn client(node: &Node, module: [u8; 32]) -> (Network, PlayerId, Answer) {
    let mut net = network(node);
    net.share(module);
    let answer = until(&mut net, "answer", |net| net.shared.answer());
    let Status::Joined(you) = net.status else {
        panic!("answered, but {:?}", net.status);
    };
    (net, you, answer)
}

fn state(bytes: &[u8]) -> Request {
    let bytes = bytes.to_vec();
    Request::State(State { of: DOOR, bytes })
}

#[test]
fn an_owner_a_state_and_a_call_reach_the_other_and_who_comes_later() {
    let rt = tokio::runtime::Runtime::new().expect("runtime");
    let node = node(&rt);
    let (mut ann, a, answer) = client(&node, [1; 32]);
    assert_eq!((answer.shared, answer.master), (true, a));
    let (mut ben, b, answer) = client(&node, [1; 32]);
    assert_eq!((answer.shared, answer.master), (true, a));
    assert_eq!(
        ben.shared.take(),
        News {
            fresh: true,
            ..News::default()
        }
    );

    let door = Owner {
        object: DOOR.object,
        player: b,
    };
    assert!(ben.script(Request::Own(door)));
    ben.shared.own(DOOR.object, b);
    assert!(ben.script(state(b"open")));
    let ding = Request::Call {
        of: DOOR,
        to: To::Others,
        name: "Ding".into(),
    };
    assert!(ben.script(ding));
    let (mut owners, mut states, mut calls) = (vec![], vec![], vec![]);
    until(&mut ann, "owner, state and call", |net| {
        let news = net.shared.take();
        owners.extend(news.owners);
        states.extend(news.states);
        calls.extend(news.calls);
        (!owners.is_empty() && !states.is_empty() && !calls.is_empty()).then_some(())
    });
    assert_eq!(owners, [(DOOR.object, Some(b))]);
    assert_eq!(
        states,
        [State {
            of: DOOR,
            bytes: b"open".to_vec()
        }]
    );
    assert_eq!(calls, [(DOOR, "Ding".into())]);

    // Later: the owner is known with the answer, the state follows, the call is over.
    let (mut cat, _, _) = client(&node, [1; 32]);
    assert_eq!(cat.shared.owner(DOOR.object), Some(b));
    let states = until(&mut cat, "state", |net| {
        let news = net.shared.take();
        assert_eq!(news.calls, []);
        (!news.states.is_empty()).then_some(news.states)
    });
    assert_eq!(
        states,
        [State {
            of: DOOR,
            bytes: b"open".to_vec()
        }]
    );

    // Who owns nothing changes nothing, and hears so.
    assert!(ann.script(state(b"shut")));
    let states = until(&mut ann, "correction", |net| {
        Some(net.shared.take().states).filter(|states| !states.is_empty())
    });
    assert_eq!(
        states,
        [State {
            of: DOOR,
            bytes: b"open".to_vec()
        }]
    );

    // An owner who leaves leaves it to the master.
    drop(ben);
    until(&mut ann, "leave", |net| {
        (net.shared.owner(DOOR.object) == Some(a)).then_some(())
    });
}

#[test]
fn another_module_shares_nothing() {
    let rt = tokio::runtime::Runtime::new().expect("runtime");
    let node = node(&rt);
    let (_ann, ..) = client(&node, [1; 32]);
    let (ben, _, answer) = client(&node, [2; 32]);
    assert!(!answer.shared);
    assert!(!ben.script(state(b"open")));
}
