//! The page of the avatars: the plain one and the account's packages at the hub, and which of them the player chose to wear.

use civbb_hub_client::Package;
use civbb_protocol::hex;
use civbb_protocol::message::AvatarId;
use civbb_ui::form::Item;

use super::work::Job;
use super::{Act, ENTRIES, Order, Page, Start, sentence, tidy};

/// The most that is read of why an avatar can't be worn.
const WHY: usize = 200;

/// An avatar of the account for this platform.
struct Owned {
    id: AvatarId,
    name: String,
    bytes: u64,
    /// For another format version: this client can't read it.
    outdated: bool,
}

/// What is known of the avatars.
#[derive(Default)]
pub(super) struct Avatars {
    all: Vec<Owned>,
    /// The hub has listed them.
    listed: bool,
    /// The first entry on the page of the list; the plain avatar is the first of all.
    first: usize,
    /// What the player chose; `None`: the plain one.
    chosen: Option<AvatarId>,
}

impl Start {
    /// Takes what the player chose at an earlier start.
    pub fn wears(&mut self, chosen: Option<AvatarId>) {
        self.avatars.chosen = chosen;
    }

    /// What the player chose to wear; `None`: the plain avatar.
    pub fn chosen(&self) -> Option<AvatarId> {
        self.avatars.chosen
    }

    /// The avatar `id`, chosen before, can't be worn.
    pub(crate) fn undressed(&mut self, id: AvatarId, why: &str) {
        let known = self.avatars.all.iter().find(|a| a.id == id);
        let name = known.map_or("Your avatar", |a| a.name.as_str());
        let why: String = why.chars().filter(|c| !c.is_control()).take(WHY).collect();
        self.note = sentence(&format!("{name} can't be worn: {why}"));
    }

    /// Back from the page; this never waits for the hub.
    pub(super) fn back_from_avatars(&mut self) {
        self.note.clear();
        self.turn(if self.inside.is_some() {
            Page::Inside
        } else {
            Page::Home
        });
    }

    /// Does what was pressed about avatars; the hub is not asked anything else now.
    pub(super) fn avatars_act(&mut self, act: Act) {
        match act {
            Act::Avatars => {
                // Opened by hand: joining does not close it.
                self.unasked = false;
                self.avatars.first = 0;
                self.turn(Page::Avatars);
                self.ask(Job::Avatars);
            }
            Act::MoreAvatars => {
                let next = self.avatars.first + ENTRIES;
                self.avatars.first = if next <= self.avatars.all.len() { next } else { 0 };
            }
            Act::Wear(what) => {
                self.avatars.chosen = what;
                self.orders.push_back(Order::Wear(what));
            }
            _ => {}
        }
    }

    /// Takes the hub's list of packages.
    pub(super) fn avatars_answer(&mut self, packages: Vec<Package>) {
        let usable = packages.into_iter().filter(|p| p.platform == "desktop");
        self.avatars.all = usable
            .filter_map(|p| {
                let name = tidy(&p.name);
                Some(Owned {
                    id: AvatarId(hex::array(&p.id)?),
                    name: if name.is_empty() { "Without a name".into() } else { name },
                    bytes: p.bytes,
                    outdated: p.outdated,
                })
            })
            .collect();
        self.avatars.listed = true;
        if self.avatars.first > self.avatars.all.len() {
            self.avatars.first = 0;
        }
    }

    pub(super) fn avatars_items(&self, page: &mut Vec<Item<'_, Act>>) {
        let busy = self.busy();
        let Avatars {
            all,
            listed,
            first,
            chosen,
        } = &self.avatars;
        let entry = |title: &str, id: Option<AvatarId>, about: String, can: bool| Item::Entry {
            title: title.to_owned(),
            detail: if *chosen == id {
                format!("chosen, {about}")
            } else {
                about
            },
            press: (can && !busy).then_some(Act::Wear(id)),
        };
        let plain = std::iter::once(entry("The plain avatar", None, "comes with CIVBB".into(), true));
        let owned = all.iter().map(|a| {
            let about = if a.outdated {
                "for an older version: build and upload it again".into()
            } else {
                format!("{} MB", a.bytes.div_ceil(1_000_000))
            };
            entry(&a.name, Some(a.id), about, !a.outdated)
        });
        page.push(Item::Title("Avatars".into()));
        page.extend(plain.chain(owned).skip(*first).take(ENTRIES));
        if all.is_empty() && *listed && !busy {
            page.push(Item::Text(
                "You have no avatars at this hub yet. `civbb upload` puts them there.".into(),
            ));
        }
        if all.len() + 1 > ENTRIES {
            let more = format!("More of {}", all.len() + 1);
            page.push(Item::Buttons(vec![(more, (!busy).then_some(Act::MoreAvatars))]));
        }
        page.push(Item::Buttons(vec![("Back".into(), Some(Act::Back))]));
    }
}

#[cfg(test)]
mod tests {
    use civbb_hub_client::{Account, Instance};
    use civbb_protocol::AccountId;

    use super::super::work::Answer;
    use super::*;

    fn package(n: u8, name: &str, platform: &str) -> Package {
        let json = serde_json::json!({
            "id": hex::encode(&[n; 32]),
            "name": name,
            "platform": platform,
            "bytes": 11_500_000,
            "cost": null,
            "created": 0,
        });
        serde_json::from_value(json).unwrap()
    }

    fn read(start: &Start) -> Vec<String> {
        let text = |i: Item<Act>| match i {
            Item::Title(t) | Item::Text(t) | Item::Problem(t) => t,
            Item::Entry { title, detail, .. } => format!("{title}: {detail}"),
            Item::Line { label, .. } => label.into(),
            Item::Buttons(buttons) => buttons.into_iter().map(|(t, _)| t).collect::<Vec<_>>().join(" | "),
        };
        start.items().into_iter().map(text).collect()
    }

    fn home() -> Start {
        let mut start = Start::new(Some("https://hub.example.org"));
        let me = Account {
            id: AccountId([1; 16]),
            name: "Ben".into(),
        };
        start.answer(Answer::SignedIn("https://hub.example.org".into(), Some(me)));
        start.answer(Answer::Instances(Vec::new()));
        while start.order().is_some() {}
        start
    }

    fn listed(packages: Vec<Package>) -> Start {
        let mut start = home();
        start.act(Act::Avatars);
        assert!(matches!(start.order(), Some(Order::Ask(Job::Avatars))));
        start.answer(Answer::Avatars(packages));
        assert!(!start.busy() && start.page() == Page::Avatars);
        start
    }

    #[test]
    fn the_list_pages_with_the_plain_one_first_and_the_chosen_one_marked() {
        let empty = listed(Vec::new());
        assert_eq!(read(&empty)[1], "The plain avatar: chosen, comes with CIVBB");
        assert!(read(&empty)[2].contains("`civbb upload`"));

        let mut all: Vec<_> = (2..9).map(|n| package(n, &format!("A{n}"), "desktop")).collect();
        all[0].name = "Fo\u{202e}x\n".into();
        all[1].name = "\n".into();
        all.push(package(20, "Pocket", "quest"));
        let mut broken = package(21, "Broken", "desktop");
        broken.id = "zz".into();
        all.push(broken);
        let mut start = listed(all);
        start.wears(Some(AvatarId([2; 32])));
        assert_eq!(
            read(&start),
            [
                "Avatars",
                "The plain avatar: comes with CIVBB",
                "Fox: chosen, 12 MB",
                "Without a name: 12 MB",
                "A4: 12 MB",
                "A5: 12 MB",
                "More of 8",
                "Back",
            ]
        );
        start.act(Act::MoreAvatars);
        assert_eq!(read(&start)[1..4], ["A6: 12 MB", "A7: 12 MB", "A8: 12 MB"]);
        start.act(Act::MoreAvatars);
        assert_eq!(read(&start)[2], "Fox: chosen, 12 MB");

        start.undressed(AvatarId([2; 32]), "the hub\ndoes not have it");
        assert!(read(&start).contains(&"Fox can't be worn: the hubdoes not have it.".into()));
        start.undressed(AvatarId([99; 32]), "gone");
        assert!(read(&start).contains(&"Your avatar can't be worn: gone.".into()));
        assert_eq!(start.chosen(), Some(AvatarId([2; 32])));
    }

    #[test]
    fn an_outdated_avatar_says_so_and_cannot_be_chosen() {
        let mut old = package(2, "Old", "desktop");
        old.outdated = true;
        let mut start = listed(vec![old, package(3, "New", "desktop")]);
        start.wears(Some(AvatarId([2; 32])));
        assert_eq!(
            read(&start)[2..4],
            [
                "Old: chosen, for an older version: build and upload it again",
                "New: 12 MB"
            ]
        );
        let pressable: Vec<bool> = (start.items().iter())
            .filter_map(|i| match i {
                Item::Entry { press, .. } => Some(press.is_some()),
                _ => None,
            })
            .collect();
        assert_eq!(pressable, [true, false, true]);
    }

    #[test]
    fn back_and_escape_lead_out_even_while_the_hub_is_asked() {
        let mut start = home();
        start.act(Act::Avatars);
        assert!(start.busy());
        start.act(Act::Back);
        assert_eq!(start.page(), Page::Home);
        // The answer comes late: the page stays.
        start.answer(Answer::Avatars(vec![package(2, "Fox", "desktop")]));
        assert_eq!(start.page(), Page::Home);
        start.act(Act::Avatars);
        start.escape();
        assert_eq!(start.page(), Page::Home);

        let instance = serde_json::json!({
            "id": hex::encode(&7u64.to_be_bytes()),
            "owner": { "id": hex::encode(&[2; 16]), "name": "Anna" },
            "node": "node",
            "type": "public",
            "locked": false,
        });
        let instance: Instance = serde_json::from_value(instance).unwrap();
        let mut start = home();
        (start.inside, start.page) = (Some(instance), Page::Inside);
        start.open(true);
        start.act(Act::Avatars);
        start.escape();
        assert!(start.page() == Page::Inside && start.shows());
        start.answer(Answer::Avatars(Vec::new()));
        start.act(Act::Avatars);
        assert_eq!(start.page(), Page::Avatars);
        start.answer(Answer::Avatars(vec![package(2, "Fox", "desktop")]));
        while start.order().is_some() {}
        start.act(Act::Wear(Some(AvatarId([2; 32]))));
        assert!(matches!(start.order(), Some(Order::Wear(Some(AvatarId(id)))) if id == [2; 32]));
        start.act(Act::Wear(None));
        assert!(matches!(start.order(), Some(Order::Wear(None))) && start.chosen().is_none());
        start.act(Act::Back);
        assert!(start.page() == Page::Inside && start.shows());
    }
}
