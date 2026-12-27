//! The page of the blocked (ADR 0245): whom the account has blocked, and lifting that. Blocking is done from the pages of
//! the friends and from the instance menu.

use civbb_hub_client::Account;
use civbb_protocol::AccountId;
use civbb_ui::form::Item;

use super::work::Job;
use super::{Act, ENTRIES, Page, Start};

/// What is known of the blocked.
#[derive(Default)]
pub(super) struct Blocked {
    /// Once the hub said.
    all: Option<Vec<Account>>,
    /// Whose block the second button lifts.
    marked: Option<AccountId>,
    /// The first one on the page of the list.
    first: usize,
}

impl Start {
    /// Back to the friends; this never waits for the hub.
    pub(super) fn back_from_blocked(&mut self) {
        self.note.clear();
        self.turn(Page::Friends);
    }

    /// Does what was pressed about the blocked; the hub is not asked anything else now.
    pub(super) fn blocked_act(&mut self, act: Act) {
        match act {
            Act::Blocked => {
                self.blocked = Blocked::default();
                self.turn(Page::Blocked);
                self.ask(Job::Blocked);
            }
            Act::Marked(id) => self.blocked.marked = Some(id),
            Act::Unblock(id) => self.ask(Job::Unblock(id)),
            Act::MoreBlocked => {
                let next = self.blocked.first + ENTRIES;
                let all = self.blocked.all.as_ref().map_or(0, Vec::len);
                (self.blocked.first, self.blocked.marked) = (if next < all { next } else { 0 }, None);
            }
            _ => {}
        }
    }

    /// Takes the hub's list of the blocked.
    pub(super) fn blocked_answer(&mut self, mut all: Vec<Account>) {
        all.sort_by_cached_key(|a| a.name.to_ascii_lowercase());
        let blocked = &mut self.blocked;
        blocked.marked = blocked.marked.filter(|id| all.iter().any(|a| a.id == *id));
        if blocked.first >= all.len() {
            blocked.first = 0;
        }
        blocked.all = Some(all);
    }

    /// The page of the list.
    pub(super) fn blocked_items(&self, page: &mut Vec<Item<'_, Act>>) {
        let busy = self.busy();
        let button = |text: &str, act| (text.to_owned(), (!busy).then_some(act));
        let Blocked { all, marked, first } = &self.blocked;
        page.push(Item::Title("Blocked".into()));
        if let Some(all) = all {
            page.extend(all.iter().skip(*first).take(ENTRIES).map(|a| Item::Entry {
                title: a.name.clone(),
                detail: "blocked".into(),
                press: (!busy).then_some(Act::Marked(a.id)),
            }));
            if all.is_empty() {
                page.push(Item::Text("You have blocked nobody at this hub.".into()));
            }
            if all.len() > ENTRIES {
                let more = format!("More of {}", all.len());
                page.push(Item::Buttons(vec![button(&more, Act::MoreBlocked)]));
            }
            if let Some(one) = all.iter().find(|a| Some(a.id) == *marked) {
                let name = &one.name;
                page.extend([
                    Item::Text(format!(
                        "{name} and you will see and hear each other again. You are not friends by it."
                    )),
                    Item::Buttons(vec![button(&format!("Lift the block of {name}"), Act::Unblock(one.id))]),
                ]);
            }
        }
        page.push(Item::Buttons(vec![("Back".into(), Some(Act::Back))]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::start::Order;
    use crate::start::work::Answer;

    fn account(n: u8) -> Account {
        Account {
            id: AccountId([n; 16]),
            name: format!("Player{n}"),
        }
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

    /// Signed in, on the page of the blocked, with these.
    fn blocked(all: Vec<Account>) -> Start {
        let mut start = Start::new(Some("https://hub.example.org"));
        start.answer(Answer::SignedIn("https://hub.example.org".into(), Some(account(1))));
        start.answer(Answer::Instances(Vec::new()));
        start.act(Act::Friends);
        start.answer(Answer::Friends {
            all: Vec::new(),
            hidden: Some(false),
        });
        start.act(Act::Blocked);
        assert!(read(&start).starts_with("Blocked\nBack"), "{}", read(&start));
        start.answer(Answer::Blocked(all));
        orders(&mut start);
        assert!(!start.busy() && start.page() == Page::Blocked);
        start
    }

    #[test]
    fn a_long_list_of_the_blocked_has_pages() {
        let mut start = blocked((2..=8).map(account).collect());
        assert!(read(&start).contains("Player2: blocked") && !read(&start).contains("Player7"));
        start.act(Act::MoreBlocked);
        assert!(read(&start).contains("Player7: blocked") && !read(&start).contains("Player2"));
        start.act(Act::MoreBlocked);
        assert!(read(&start).contains("Player2: blocked"));
        assert!(read(&blocked(Vec::new())).contains("You have blocked nobody at this hub."));
    }

    #[test]
    fn a_press_on_an_entry_only_marks_it_and_the_button_lifts() {
        let mut start = blocked(vec![account(2), account(3)]);
        assert!(!read(&start).contains("Lift the block"));
        start.act(Act::Marked(account(3).id));
        assert!(orders(&mut start).is_empty());
        assert!(read(&start).contains("Lift the block of Player3"));
        start.act(Act::Unblock(account(3).id));
        assert!(matches!(orders(&mut start)[..], [Job::Unblock(id)] if id == account(3).id));
        start.answer(Answer::Blocked(vec![account(2)]));
        assert!(!read(&start).contains("Player3"), "{}", read(&start));
    }

    #[test]
    fn back_and_escape_lead_to_the_friends_even_while_the_hub_is_asked() {
        let mut start = blocked(Vec::new());
        start.escape();
        assert_eq!(start.page(), Page::Friends);
        start.act(Act::Blocked);
        assert!(start.busy());
        start.act(Act::Back);
        assert_eq!(start.page(), Page::Friends);
    }
}
