//! The page of the avatars: the plain one and the account's packages at the hub, which of them the player chose to wear, and
//! removing one. Putting one there is in `upload.rs`.

use civbb_hub_client::Package;
use civbb_protocol::hex;
use civbb_protocol::message::AvatarId;
use civbb_ui::form::Item;

use super::work::Job;
use super::{Act, ENTRIES, Field, Order, Page, Start, sentence, tidy};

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
    pub(super) listed: bool,
    /// The first entry on the page of the list; the plain avatar is the first of all.
    pub(super) first: usize,
    /// What the player chose; `None`: the plain one.
    chosen: Option<AvatarId>,
    /// The name of the file that is on its way to the hub.
    pub(super) sending: Option<String>,
    /// An entry is to be removed, not worn, and the one marked for that.
    pub(super) removing: bool,
    marked: Option<AvatarId>,
}

impl Avatars {
    pub(super) fn stop_removing(&mut self) {
        (self.removing, self.marked) = (false, None);
    }

    /// Forgets what is of one hub; an upload still ends.
    pub(super) fn forget(&mut self) {
        *self = Avatars {
            chosen: self.chosen,
            sending: self.sending.take(),
            ..Default::default()
        };
    }
}

/// What is shown of a package of the account, if it is for this platform.
fn owned(p: Package) -> Option<Owned> {
    if p.platform != "desktop" {
        return None;
    }
    let name = tidy(&p.name);
    Some(Owned {
        id: AvatarId(hex::array(&p.id)?),
        name: if name.is_empty() { "Without a name".into() } else { name },
        bytes: p.bytes,
        outdated: p.outdated,
    })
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
            Act::RemoveAvatars(on) => {
                (self.avatars.removing, self.avatars.marked) = (on, None);
                self.focus = (!on && self.avatars.sending.is_none()).then_some(Field::Package);
            }
            Act::MarkAvatar(id) if self.avatars.removing => self.avatars.marked = Some(id),
            Act::RemoveAvatar(id) if self.avatars.marked == Some(id) && self.avatars.chosen != Some(id) => {
                self.avatars.marked = None;
                self.ask(Job::Remove(id));
            }
            _ => {}
        }
    }

    /// Takes the hub's list of packages.
    pub(super) fn avatars_answer(&mut self, packages: Vec<Package>) {
        self.avatars.all = packages.into_iter().filter_map(owned).collect();
        self.avatars.listed = true;
        if self.avatars.first > self.avatars.all.len() {
            self.avatars.first = 0;
        }
    }

    /// Takes the package just put at the hub, which lists the newest first; its name, if it is one for this platform.
    pub(super) fn avatars_add(&mut self, package: Package) -> Option<String> {
        let one = owned(package)?;
        let name = one.name.clone();
        self.avatars.all.retain(|a| a.id != one.id);
        self.avatars.all.insert(0, one);
        Some(name)
    }

    pub(super) fn avatars_items<'a>(&'a self, page: &mut Vec<Item<'a, Act>>) {
        let busy = self.busy();
        let button = |text: &str, act| (text.to_owned(), (!busy).then_some(act));
        let Avatars {
            all,
            listed,
            first,
            chosen,
            sending,
            removing,
            marked,
        } = &self.avatars;
        let entry = |title: &str, id: Option<AvatarId>, about: String, can: bool| {
            let worn = *chosen == id;
            let press = match id {
                Some(id) if *removing => (!worn).then_some(Act::MarkAvatar(id)),
                None if *removing => None,
                _ => can.then_some(Act::Wear(id)),
            };
            Item::Entry {
                title: title.to_owned(),
                detail: match (worn, *removing && id.is_some()) {
                    (true, true) => "chosen: choose another one first".into(),
                    (true, false) => format!("chosen, {about}"),
                    (false, _) => about,
                },
                press: press.filter(|_| !busy),
            }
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
            page.push(Item::Text("You have no avatars at this hub yet.".into()));
        }
        let mut list = Vec::new();
        if all.len() + 1 > ENTRIES {
            list.push(button(&format!("More of {}", all.len() + 1), Act::MoreAvatars));
        }
        if *removing {
            list.push(button("Done", Act::RemoveAvatars(false)));
        } else if !all.is_empty() {
            list.push(button("Remove one", Act::RemoveAvatars(true)));
        }
        if !list.is_empty() {
            page.push(Item::Buttons(list));
        }
        if let Some(one) = all.iter().find(|a| Some(a.id) == *marked) {
            let name = &one.name;
            page.extend([
                Item::Text(format!(
                    "{name} will be gone from the hub, and others who meet you in it won't load it any more. Your file stays."
                )),
                Item::Buttons(vec![button(&format!("Yes, remove {name}"), Act::RemoveAvatar(one.id))]),
            ]);
        }
        let mut last = vec![("Back".into(), Some(Act::Back))];
        if let Some(name) = sending {
            page.push(Item::Text(format!(
                "{name} is on its way to the hub. This can take minutes."
            )));
        } else if !*removing {
            page.push(self.field(
                "A .civpkg file: paste its path, or drop it onto this window",
                Field::Package,
            ));
            last.insert(0, ("Upload".into(), Some(Act::Upload)));
        }
        page.push(Item::Buttons(last));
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
        assert_eq!(read(&empty)[2], "You have no avatars at this hub yet.");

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
                "More of 8 | Remove one",
                "A .civpkg file: paste its path, or drop it onto this window",
                "Upload | Back",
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

    fn jobs(start: &mut Start) -> Vec<Job> {
        let orders = std::iter::from_fn(|| start.order());
        orders
            .filter_map(|o| match o {
                Order::Ask(job) => Some(job),
                _ => None,
            })
            .collect()
    }

    fn says(start: &Start, what: &str) {
        let text = read(start).join("\n");
        assert!(text.contains(what), "no {what:?} in:\n{text}");
    }

    #[test]
    fn a_dropped_file_is_sent_once_while_the_page_stays_usable() {
        let mut start = listed(vec![package(2, "Old", "desktop")]);
        start.act(Act::Back);
        start.upload("folder/fox.CivPkg".into());
        assert!(matches!(&jobs(&mut start)[..], [Job::Upload(p)] if p.ends_with("fox.CivPkg")));
        assert!(!start.busy() && start.page() == Page::Avatars);
        says(&start, "fox.CivPkg is on its way to the hub.");
        start.upload("owl.civpkg".into());
        assert!(jobs(&mut start).is_empty());
        says(&start, "fox.CivPkg is still on its way.");
        start.upload("owl.png".into());
        says(&start, "owl.png is no .civpkg file.");

        start.answer(Answer::Uploaded(Box::new(Ok(package(3, "Fox", "desktop")))));
        assert!(!start.busy());
        says(&start, "Fox is at the hub. Choose it to wear it.");
        assert_eq!(read(&start)[2..4], ["Fox: 12 MB", "Old: 12 MB"]);
        assert_eq!(start.chosen(), None);
        // The same once more is not there twice.
        start.upload("fox.civpkg".into());
        start.answer(Answer::Uploaded(Box::new(Ok(package(3, "Fox", "desktop")))));
        assert_eq!(read(&start).iter().filter(|l| l.starts_with("Fox:")).count(), 1);
    }

    #[test]
    fn an_upload_that_fails_says_why_and_leaves_the_page() {
        let mut start = listed(Vec::new());
        start.act(Act::Focus(Field::Package));
        start.write(" \"a/fox.civpkg\" ");
        start.enter();
        assert!(matches!(&jobs(&mut start)[..], [Job::Upload(p)] if p == std::path::Path::new("a/fox.civpkg")));
        start.act(Act::Back);
        start.answer(Answer::Uploaded(Box::new(Err(
            "fox.civpkg was not uploaded: the account is full".into(),
        ))));
        assert_eq!(start.page(), Page::Home);
        says(&start, "Fox.civpkg was not uploaded: the account is full.");
        start.act(Act::Avatars);
        start.answer(Answer::Avatars(Vec::new()));
        // What was typed is still there to be sent again.
        start.act(Act::Upload);
        assert!(matches!(&jobs(&mut start)[..], [Job::Avatars, Job::Upload(_)]));
    }

    #[test]
    fn a_drop_before_signing_in_asks_for_nothing() {
        let mut start = Start::new(None);
        start.upload("fox.civpkg".into());
        assert!(jobs(&mut start).is_empty() && start.page() == Page::Hub);
        says(&start, "Sign in to a hub first");
    }

    #[test]
    fn a_drop_while_the_hub_is_asked_loses_no_answer_and_pulls_nobody_off_the_way_in() {
        let mut start = home();
        start.act(Act::Refresh);
        start.upload("fox.civpkg".into());
        assert!(matches!(&jobs(&mut start)[..], [Job::Instances { .. }, Job::Upload(_)]));
        start.answer(Answer::Uploaded(Box::new(Err("no".into()))));
        assert!(start.busy());
        start.answer(Answer::Instances(Vec::new()));
        assert!(!start.busy() && start.page() == Page::Avatars);

        start.act(Act::Back);
        start.act(Act::Open);
        start.upload("fox.civpkg".into());
        assert!(matches!(&jobs(&mut start)[..], [Job::Open(_), Job::Upload(_)]));
        assert_eq!(start.page(), Page::Home);
    }

    #[test]
    fn an_avatar_is_removed_after_asking() {
        let mut old = package(4, "Old", "desktop");
        old.outdated = true;
        let mut start = listed(vec![package(2, "Fox", "desktop"), package(3, "Owl", "desktop"), old]);
        start.wears(Some(AvatarId([3; 32])));
        start.act(Act::RemoveAvatars(true));
        let presses: Vec<Option<Act>> = (start.items().iter())
            .filter_map(|i| match i {
                Item::Entry { press, .. } => Some(*press),
                _ => None,
            })
            .collect();
        let mark = |n| Some(Act::MarkAvatar(AvatarId([n; 32])));
        assert_eq!(presses, [None, mark(2), None, mark(4)]);
        says(&start, "Owl: chosen: choose another one first");
        assert_eq!(read(&start).last().map(String::as_str), Some("Back"));

        start.act(Act::MarkAvatar(AvatarId([2; 32])));
        says(&start, "Yes, remove Fox");
        start.act(Act::RemoveAvatars(false));
        start.act(Act::RemoveAvatars(true));
        assert!(!read(&start).contains(&"Yes, remove Fox".into()));
        start.act(Act::MarkAvatar(AvatarId([2; 32])));
        start.act(Act::Back);
        start.act(Act::Avatars);
        start.answer(Answer::Avatars(vec![package(2, "Fox", "desktop")]));
        says(&start, "Remove one");
        assert!(!read(&start).contains(&"Yes, remove Fox".into()));
        jobs(&mut start);

        start.act(Act::RemoveAvatar(AvatarId([2; 32])));
        assert!(jobs(&mut start).is_empty(), "not marked");
        start.act(Act::RemoveAvatars(true));
        start.act(Act::MarkAvatar(AvatarId([2; 32])));
        start.act(Act::RemoveAvatar(AvatarId([2; 32])));
        assert!(matches!(&jobs(&mut start)[..], [Job::Remove(AvatarId(id))] if *id == [2; 32]));
        start.answer(Answer::Avatars(Vec::new()));
        says(&start, "You have no avatars at this hub yet.");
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
