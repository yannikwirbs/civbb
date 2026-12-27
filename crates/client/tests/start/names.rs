//! That the names of the others in an instance come from the hub (#322, ADR 0242).

use super::*;

#[test]
fn who_is_in_an_instance_is_known_by_name() {
    let (hub, _homes) = hub("start-names");
    let address = format!("http://{}", hub.address);
    let folders = ["names-anna", "names-ben"].map(Folder::new);
    let [mut anna, mut ben] = folders.each_ref().map(|f| Player::new(&f.0));
    anna.register(&address, "Anna", &hub.invite());
    anna.press("Open an instance");
    anna.wait_inside(0);
    anna.start.open(true);
    anna.press("Make an invite link");
    anna.press("Copy the link");
    anna.start.open(false);
    ben.register(&anna.copied, "Ben", &hub.invite());
    ben.wait_inside(1);
    anna.wait_inside(1);

    let name = |p: &Player| {
        let who = p.network.as_ref()?.players.values().next()?.who;
        p.names.as_ref()?.of(who).map(String::from)
    };
    anna.wait("told the name", |p| name(p).as_deref() == Some("Ben"));
}
