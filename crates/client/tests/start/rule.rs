//! That the owner and a moderator of an instance do from its pages what the hub lets them (#318, ADR 0243).

use super::*;

impl Player {
    /// Waits until the page says `what`, or no more if not `there`.
    fn until(&mut self, what: &str, there: bool) {
        self.wait(what, |p| read(&p.start).contains(what) == there);
    }

    /// Out of the instance, told this.
    fn out(&mut self, why: &str) {
        self.wait("out", |p| p.start.page() == Page::Home);
        self.says(why);
        self.settle();
    }
}

/// All players here have one address, of which the hub takes 100 requests at once and 10 a second after that.
fn breathe() {
    std::thread::sleep(Duration::from_secs(2));
}

#[test]
fn an_owner_finds_and_kicks_a_visitor_who_has_blocked_her() {
    let (hub, _homes) = hub("start-rule-blocked");
    let address = format!("http://{}", hub.address);
    let folders = ["blocked-anna", "blocked-cleo"].map(Folder::new);
    let [mut anna, mut cleo] = folders.each_ref().map(|f| Player::new(&f.0));
    anna.register(&address, "Anna", &hub.invite());
    anna.press("Let in who is invited");
    anna.press("Open an instance");
    anna.wait_inside(0);
    anna.start.open(true);
    anna.press("Make an invite link");
    anna.press("Copy the link");
    let link = anna.copied.clone();
    anna.start.open(false);
    cleo.register(&link, "Cleo", &hub.invite());
    cleo.wait_inside(1);
    anna.wait_inside(1);
    anna.start.open(true);
    anna.press("People here");
    anna.until("Cleo: here", true);
    anna.press("Back");

    let key = files::key(&folders[1].0)
        .and_then(|path| device_key(&path))
        .expect("a key");
    let hers = Hub::new(&address, key).expect("a hub");
    let anna_id = hers.instances().expect("listed")[0].owner.id;
    hers.block(anna_id).expect("blocked");
    // The node takes each from the other: the page is shown, so this is not `wait_inside`.
    anna.wait("alone", |p| p.network.as_ref().is_some_and(|n| n.players.is_empty()));
    anna.press("People here");
    anna.says("Cleo: here a moment ago");
    anna.press("Cleo");
    anna.says("Cleo was here a moment ago.");
    // Her own block keeps her in, until the kick. Then, as who has blocked the owner, she is told no more than that.
    cleo.wait("still inside", Player::joined);
    anna.press("Kick");
    cleo.out("not open to you any more");
    anna.press("Back");
    anna.until("Cleo", false);
}

#[test]
fn a_moderator_keeps_order_from_the_pages_of_the_instance() {
    let (hub, _homes) = hub("start-rule");
    let address = format!("http://{}", hub.address);
    let folders = ["rule-anna", "rule-ben", "rule-cleo"].map(Folder::new);
    let [mut anna, mut ben, mut cleo] = folders.each_ref().map(|f| Player::new(&f.0));
    anna.register(&address, "Anna", &hub.invite());
    ben.register(&address, "Ben", &hub.invite());
    anna.press("Friends");
    anna.write(Field::Friend, "Ben");
    anna.press("Ask to be friends");
    ben.press("Friends");
    ben.press("Anna");
    ben.press("Accept");
    anna.press("Back");

    anna.press("Let in who is invited");
    anna.press("Open an instance");
    anna.wait_inside(0);
    anna.start.open(true);
    anna.press("Make an invite link");
    anna.press("Copy the link");
    let link = anna.copied.clone();
    anna.start.open(false);
    ben.press("Back");
    ben.press("Back");
    ben.press("Look again");
    ben.press("Anna's instance");
    ben.wait_inside(1);
    cleo.register(&link, "Cleo", &hub.invite());
    cleo.wait_inside(2);
    anna.wait_inside(2);

    anna.start.open(true);
    anna.press("People here");
    anna.until("Ben: here", true);
    anna.press("Ben");
    anna.press("Make a moderator");
    anna.says("Ben moderates here now.");

    // He joined before: the page asks how it is now.
    ben.start.open(true);
    ben.until("People here", true);
    ben.press("People here");
    ben.until("Cleo: here", true);
    ben.press("Cleo");
    ben.press("Mute for everybody");
    cleo.wait("muted", |p| p.network.as_ref().is_some_and(|n| n.muted));
    anna.press("Back");
    anna.press("Back");
    anna.press("People here");
    anna.until("Cleo: here, muted", true);
    anna.press("Cleo");
    ben.press("Let them speak");
    cleo.wait("heard", |p| p.network.as_ref().is_some_and(|n| !n.muted));
    // Ben was first: it is done all the same.
    anna.press("Let them speak");
    anna.says("Cleo can be heard again.");
    anna.says("Mute for everybody");

    anna.press("Ban");
    cleo.out("keeps you out");
    anna.press("Let back in");
    anna.says("Cleo may come back.");
    cleo.write(Field::Link, &link);
    cleo.press("Follow the link");
    cleo.wait_inside(2);

    ben.until("Cleo is here.", true);
    breathe();
    ben.press("Kick");
    cleo.out("had you leave");
    ben.press("Back");
    ben.until("Cleo", false);
    ben.says("Anna: here");

    breathe();
    ben.press("Back");
    ben.press("Lock");
    ben.says("The instance is locked.");
    anna.start.open(false);
    anna.start.open(true);
    anna.until("Locked: only the owner and moderators get in now.", true);
}
