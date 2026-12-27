//! The pages of the friends: who is one, who asks to be, where they are; what is pressed there and what the hub answers.

use civbb_hub_client::{Friend, Instance, Presence, Role, State};
use civbb_protocol::AccountId;
use civbb_ui::form::Item;

use super::work::{Answer, Job};
use super::{Act, ENTRIES, Field, LOOK, Order, Page, Start};

/// What is known of the friends.
#[derive(Default)]
pub(super) struct Friends {
    /// As listed: who asks first, then who is online, then the rest.
    all: Vec<Friend>,
    /// Whose page [`Page::Friend`] is.
    who: Option<AccountId>,
    /// Whether the account hides from them, once the hub said.
    hidden: Option<bool>,
    /// The first one on the page of the list.
    first: usize,
    /// Seconds since the list was asked for, and whether it still is, without anybody waiting for it.
    looked: f32,
    looking: bool,
    /// The name just asked to be a friend, until the hub answers.
    asked: Option<String>,
    /// Whose block was pressed once, on the page that shows.
    sure: Option<AccountId>,
}

impl Friends {
    /// The instances where they are, as far as the account may know.
    pub(super) fn instances(&self) -> impl Iterator<Item = &Instance> {
        self.all.iter().filter_map(|f| match &f.presence {
            Presence::Online(instance) => instance.as_ref(),
            _ => None,
        })
    }

    /// All that the hub last listed.
    pub(super) fn all(&self) -> impl Iterator<Item = &Friend> {
        self.all.iter()
    }

    /// Another page: a block pressed once no longer counts.
    pub(super) fn unsure(&mut self) {
        self.sure = None;
    }

    /// The hub did not do what was asked.
    pub(super) fn failed(&mut self) {
        self.asked = None;
    }
}

/// Whether the hub lets the account into `instance` as far as a lock goes.
fn open_to(instance: &Instance) -> bool {
    !instance.locked || instance.role != Role::Visitor
}

/// How it is with `friend`, in a few words.
fn state(friend: &Friend) -> &'static str {
    match (friend.state, &friend.presence) {
        (State::Asking, _) => "wants to be your friend",
        (State::Asked, _) => "you asked; no answer yet",
        (State::Friends, Presence::Online(Some(i))) if open_to(i) => "online",
        (State::Friends, Presence::Online(Some(_))) => "online, in a locked instance",
        (State::Friends, Presence::Online(None)) => "online, in an instance you can't join",
        (State::Friends, Presence::Offline) => "offline",
        (State::Friends, Presence::Unknown) => "not known whether online",
    }
}

/// The same as a sentence about them.
fn told(friend: &Friend) -> String {
    let name = &friend.account.name;
    match (friend.state, &friend.presence) {
        (State::Asking, _) => format!("{name} wants to be your friend."),
        (State::Asked, _) => format!("You asked {name} to be your friend. There is no answer yet."),
        (State::Friends, Presence::Unknown) => format!("It is not known whether {name} is online."),
        (State::Friends, _) => format!("{name} is {}.", state(friend)),
    }
}

impl Start {
    /// Whether one of these pages is the one.
    pub(super) fn among_friends(&self) -> bool {
        matches!(self.page, Page::Friends | Page::Friend)
    }

    /// Back from one of these pages; this never waits for the hub.
    pub(super) fn back_from_friends(&mut self) {
        self.note.clear();
        self.turn(match self.page {
            Page::Friend => Page::Friends,
            _ if self.inside.is_some() => Page::Inside,
            _ => Page::Home,
        });
    }

    /// Does what was pressed about friends; the hub is not asked anything else now.
    pub(super) fn friends_act(&mut self, act: Act) {
        match act {
            Act::Friends => {
                // Opened by hand: joining does not close it.
                self.unasked = false;
                (self.friends.first, self.friends.looked) = (0, 0.0);
                self.turn(Page::Friends);
                self.ask(Job::Friends);
            }
            Act::Friend(id) => {
                self.unasked = false;
                self.friends.who = Some(id);
                self.turn(Page::Friend);
            }
            Act::MoreFriends => {
                let next = self.friends.first + ENTRIES;
                self.friends.first = if next < self.friends.all.len() { next } else { 0 };
            }
            Act::AskFriend => match self.line(Field::Friend).to_owned() {
                name if name.is_empty() => self.note = "Who do you want as a friend? Type the name.".into(),
                name => {
                    self.friends.asked = Some(name.clone());
                    self.ask(Job::AskFriend(name));
                }
            },
            Act::Accept(id) => self.ask(Job::Accept(id)),
            Act::Unfriend(id) => self.ask(Job::Unfriend(id)),
            Act::Block(id) if self.friends.sure == Some(id) => self.ask(Job::Block(id)),
            Act::Block(id) => self.friends.sure = Some(id),
            Act::Hide(hidden) => self.ask(Job::Hide(hidden)),
            _ => {}
        }
    }

    /// Takes the hub's list of friends.
    pub(super) fn friends_answer(&mut self, answer: Answer) {
        match answer {
            Answer::Friends { all, hidden } => {
                self.friends.hidden = hidden.or(self.friends.hidden);
                self.listed(all);
                let Some(name) = self.friends.asked.take() else {
                    return;
                };
                let them = self
                    .friends
                    .all
                    .iter()
                    .find(|f| f.account.name.eq_ignore_ascii_case(&name));
                if let Some(them) = them {
                    let name = &them.account.name;
                    self.note = match them.state {
                        State::Friends => format!("You and {name} are friends now."),
                        _ => format!("You asked {name}."),
                    };
                    self.lines[Field::Friend as usize].set("");
                }
            }
            Answer::SeenFriends(all) => {
                self.friends.looking = false;
                // What comes when nobody looks any more may be of another hub.
                if let Some(all) = all.filter(|_| self.among_friends()) {
                    self.listed(all);
                }
            }
            _ => {}
        }
    }

    pub(super) fn listed(&mut self, mut all: Vec<Friend>) {
        all.sort_by_cached_key(|f| {
            let rank = match (f.state, &f.presence) {
                (State::Asking, _) => 0,
                (State::Friends, Presence::Online(_)) => 1,
                _ => 2,
            };
            (rank, f.account.name.to_ascii_lowercase())
        });
        self.friends.all = all;
        if self.friends.first >= self.friends.all.len() {
            self.friends.first = 0;
        }
        if self.page == Page::Friend && self.friend().is_none() {
            self.turn(Page::Friends);
        }
    }

    fn friend(&self) -> Option<&Friend> {
        let who = self.friends.who?;
        self.friends.all.iter().find(|f| f.account.id == who)
    }

    /// `seconds` went by: the list is asked for again while it shows.
    pub(super) fn friends_wait(&mut self, seconds: f32) {
        if !self.among_friends() {
            return;
        }
        self.friends.looked += seconds;
        if self.friends.looked > LOOK && !self.friends.looking {
            (self.friends.looked, self.friends.looking) = (0.0, true);
            self.orders.push_back(Order::Ask(Job::LookAtFriends));
        }
    }

    /// The page of the list.
    pub(super) fn friends_items<'a>(&'a self, page: &mut Vec<Item<'a, Act>>) {
        let busy = self.busy();
        let button = |text: &str, act| (text.to_owned(), (!busy).then_some(act));
        let Friends { all, hidden, first, .. } = &self.friends;
        page.push(Item::Title("Friends".into()));
        page.extend(all.iter().skip(*first).take(ENTRIES).map(|f| Item::Entry {
            title: f.account.name.clone(),
            detail: state(f).into(),
            press: (!busy).then_some(Act::Friend(f.account.id)),
        }));
        if all.is_empty() && hidden.is_some() && !busy {
            page.push(Item::Text("You have no friends at this hub yet.".into()));
        }
        if all.len() > ENTRIES {
            page.push(Item::Buttons(vec![button(
                &format!("More of {}", all.len()),
                Act::MoreFriends,
            )]));
        }
        page.extend([
            self.field("Name of somebody at this hub", Field::Friend),
            Item::Buttons(vec![button("Ask to be friends", Act::AskFriend)]),
        ]);
        let mut last = Vec::new();
        if let Some(hidden) = *hidden {
            page.push(Item::Text(
                match hidden {
                    true => "Your friends see you as offline. Who is in the same instance still sees you, and your name stays on an \
                             instance that you opened to friends or everybody.",
                    false => "Your friends see when you are online. Hidden, you still show to who is in the same instance, and on an \
                              instance that you opened to friends or everybody.",
                }
                .into(),
            ));
            let text = if hidden {
                "Show me to my friends"
            } else {
                "Hide from my friends"
            };
            last.push(button(text, Act::Hide(!hidden)));
        }
        last.push(button("Blocked", Act::Blocked));
        last.push(("Back".into(), Some(Act::Back)));
        page.push(Item::Buttons(last));
    }

    /// The page of one of them.
    pub(super) fn friend_items(&self, page: &mut Vec<Item<'_, Act>>) {
        let button = |text: &str, act| (text.to_owned(), (!self.busy()).then_some(act));
        let mut buttons = Vec::new();
        if let Some(friend) = self.friend() {
            let id = friend.account.id;
            page.extend([Item::Title(friend.account.name.clone()), Item::Text(told(friend))]);
            match friend.state {
                State::Friends => {
                    if let Presence::Online(Some(there)) = &friend.presence {
                        if self.inside.as_ref().is_some_and(|i| i.id == there.id) {
                            page.push(Item::Text("Here, in this instance.".into()));
                        } else if open_to(there) {
                            buttons.push(button("Go there", Act::Join(there.id)));
                        }
                    }
                    buttons.push(button("End the friendship", Act::Unfriend(id)));
                }
                State::Asking => {
                    buttons.extend([button("Accept", Act::Accept(id)), button("Refuse", Act::Unfriend(id))])
                }
                State::Asked => buttons.push(button("Take it back", Act::Unfriend(id))),
            }
            if self.friends.sure == Some(id) {
                let name = &friend.account.name;
                page.push(Item::Text(format!(
                    "Neither of you will see or hear the other, and you are no friends any more. {name} is not told."
                )));
                buttons.push(button(&format!("Yes, block {name}"), Act::Block(id)));
            } else {
                buttons.push(button("Block", Act::Block(id)));
            }
        }
        buttons.push(("Back".into(), Some(Act::Back)));
        page.push(Item::Buttons(buttons));
    }
}

#[cfg(test)]
mod tests {
    use civbb_hub_client::{Account, Kind};
    use civbb_protocol::hex;

    use super::*;
    use crate::net::Status;

    fn friend(n: u8, name: &str, state: &str, presence: &str, locked: Option<bool>) -> Friend {
        let instance = locked.map(|locked| {
            serde_json::json!({
                "id": hex::encode(&u64::from(n).to_be_bytes()),
                "owner": { "id": hex::encode(&[n; 16]), "name": name },
                "node": "node",
                "type": "friends_only",
                "locked": locked,
            })
        });
        let json = serde_json::json!({
            "account": { "id": hex::encode(&[n; 16]), "name": name },
            "state": state,
            "presence": presence,
            "instance": instance,
        });
        serde_json::from_value(json).unwrap()
    }

    fn read(start: &Start) -> String {
        let text = |i: Item<Act>| match i {
            Item::Title(t) | Item::Text(t) | Item::Problem(t) => t,
            Item::Entry { title, detail, .. } => format!("{title}: {detail}"),
            Item::Line { label, .. } => label.into(),
            Item::Buttons(buttons) => buttons.into_iter().map(|(t, _)| t).collect::<Vec<_>>().join(" | "),
        };
        start.items().into_iter().map(text).collect::<Vec<_>>().join("\n")
    }

    fn orders(start: &mut Start) -> Vec<Job> {
        let mut jobs = Vec::new();
        while let Some(order) = start.order() {
            if let Order::Ask(job) = order {
                jobs.push(job);
            }
        }
        jobs
    }

    fn list(start: &mut Start, all: Vec<Friend>) {
        start.answer(Answer::Friends {
            all,
            hidden: Some(false),
        });
    }

    /// Signed in, on the page of the list, with these.
    fn friends(all: Vec<Friend>) -> Start {
        let mut start = Start::new(Some("https://hub.example.org"));
        let me = Account {
            id: AccountId([1; 16]),
            name: "Ben".into(),
        };
        start.answer(Answer::SignedIn("https://hub.example.org".into(), Some(me)));
        start.answer(Answer::Instances(Vec::new()));
        start.act(Act::Friends);
        list(&mut start, all);
        orders(&mut start);
        assert!(!start.busy() && start.page() == Page::Friends);
        start
    }

    #[test]
    fn who_asks_comes_first_then_who_is_online() {
        let start = friends(vec![
            friend(2, "anna", "friends", "offline", None),
            friend(3, "Clara", "friends", "online", Some(true)),
            friend(4, "Dan", "asked", "unknown", None),
            friend(5, "Eve", "friends", "online", None),
            friend(6, "Zoe", "asking", "unknown", None),
        ]);
        let page = read(&start);
        let lines: Vec<_> = page.lines().skip(1).take(5).collect();
        assert_eq!(
            lines,
            [
                "Zoe: wants to be your friend",
                "Clara: online, in a locked instance",
                "Eve: online, in an instance you can't join",
                "anna: offline",
                "Dan: you asked; no answer yet",
            ]
        );
        let mut start = friends(vec![friend(2, "Anna", "friends", "unknown", None)]);
        start.act(Act::Friend(AccountId([2; 16])));
        assert!(read(&start).contains("It is not known whether Anna is online."));
        assert!(!read(&start).contains("Go there"));
    }

    #[test]
    fn the_list_is_asked_again_while_it_shows_one_question_at_a_time() {
        let mut start = friends(vec![friend(2, "Anna", "friends", "offline", None)]);
        start.wait(6.0);
        assert!(orders(&mut start).is_empty());
        start.wait(6.0);
        assert!(matches!(orders(&mut start)[..], [Job::LookAtFriends]) && !start.busy());
        start.wait(30.0);
        assert!(orders(&mut start).is_empty(), "the last one has no answer yet");
        // Failed: nothing is said, and the list stays.
        start.answer(Answer::SeenFriends(None));
        assert!(read(&start).contains("Anna: offline") && start.note.is_empty());
        start.act(Act::Friend(AccountId([2; 16])));
        start.wait(11.0);
        assert!(matches!(orders(&mut start)[..], [Job::LookAtFriends]));
        // They are gone while their page is open.
        start.answer(Answer::SeenFriends(Some(Vec::new())));
        assert_eq!(start.page(), Page::Friends);
        start.act(Act::Back);
        start.wait(30.0);
        assert!(orders(&mut start).is_empty() && start.page() == Page::Home);
    }

    #[test]
    fn what_was_asked_is_said_and_the_field_emptied() {
        let mut start = friends(Vec::new());
        start.enter();
        assert!(orders(&mut start).is_empty() && read(&start).contains("Type the name."));
        start.write("anna");
        start.enter();
        assert!(matches!(&orders(&mut start)[..], [Job::AskFriend(name)] if name == "anna"));
        start.answer(Answer::Failed {
            why: "there is no such account".into(),
            no_account: false,
        });
        assert!(start.line(Field::Friend) == "anna" && read(&start).contains("no such account"));
        start.enter();
        list(&mut start, vec![friend(2, "Anna", "asked", "unknown", None)]);
        assert!(start.line(Field::Friend).is_empty() && read(&start).contains("You asked Anna."));
    }

    #[test]
    fn back_and_escape_lead_the_way_out_even_while_the_hub_is_asked() {
        let anna = || vec![friend(2, "Anna", "friends", "online", Some(false))];
        let mut start = friends(anna());
        start.act(Act::Friend(AccountId([2; 16])));
        start.escape();
        assert_eq!(start.page(), Page::Friends);
        start.escape();
        assert_eq!(start.page(), Page::Home);
        start.act(Act::Friends);
        assert!(start.busy());
        start.act(Act::Back);
        assert_eq!(start.page(), Page::Home);

        // In an instance.
        list(&mut start, anna());
        (start.inside, start.page) = (start.friends.instances().next().cloned(), Page::Inside);
        start.open(true);
        start.act(Act::Friends);
        list(&mut start, anna());
        start.act(Act::Friend(AccountId([2; 16])));
        assert!(read(&start).contains("Here, in this instance.") && !read(&start).contains("Go there"));
        start.act(Act::Back);
        start.act(Act::Back);
        assert!(start.page() == Page::Inside && start.shows());
        start.act(Act::Friends);
        list(&mut start, anna());
        // Closed from any page, it is the instance's when opened again.
        start.open(false);
        assert!(!start.shows() && start.page() == Page::Inside);
        start.open(true);
        start.act(Act::Friends);
        list(&mut start, anna());
        start.escape();
        start.escape();
        assert!(!start.shows());
    }

    #[test]
    fn a_lost_connection_leaves_the_page_that_the_player_opened() {
        let mut start = friends(Vec::new());
        let there = friend(2, "Anna", "friends", "online", Some(false));
        start.inside = Some(start_instance(there));
        (start.page, start.open, start.unasked) = (Page::Inside, true, true);
        start.act(Act::Friends);
        list(&mut start, Vec::new());
        start.connected(&Status::Joined(civbb_protocol::PlayerId(1)));
        start.connected(&Status::Lost("no answer".into()));
        start.wait(10.0);
        start.connected(&Status::Joined(civbb_protocol::PlayerId(1)));
        assert!(start.shows() && start.page() == Page::Friends);
        // With nothing shown the loss brings up the page of the instance.
        start.open(false);
        start.connected(&Status::Lost("no answer".into()));
        start.wait(10.0);
        assert!(start.shows() && start.page() == Page::Inside);
        // The instance ends while the friends show: out of it, to the start.
        start.act(Act::Friends);
        start.connected(&Status::Ended("the instance was closed".into()));
        assert!(start.page() == Page::Home && start.shows());
    }

    fn start_instance(friend: Friend) -> Instance {
        let Presence::Online(Some(instance)) = friend.presence else {
            panic!("not online");
        };
        assert_eq!(instance.kind, Some(Kind::FriendsOnly));
        instance
    }
}
