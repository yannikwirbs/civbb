//! What each page of the start screen shows, in the words a player reads.

use civbb_hub_client::{Instance, Kind};
use civbb_ui::form::Item;

use super::{Act, Connection, ENTRIES, Field, Page, Start, USES, tidy};

/// Who gets in, as a player says it.
fn who(kind: Option<Kind>) -> &'static str {
    match kind {
        Some(Kind::Public) => "everybody at this hub",
        Some(Kind::FriendsPlus) => "friends and their friends",
        Some(Kind::FriendsOnly) => "friends",
        Some(Kind::InviteOnly) => "who is invited",
        None => "whom a newer CIVBB knows",
    }
}

impl Start {
    pub(super) fn field(&self, label: &'static str, field: Field) -> Item<'_, Act> {
        Item::Line {
            label,
            line: &self.lines[field as usize],
            focused: self.focus == Some(field),
            press: Act::Focus(field),
            paste: Act::Paste(field),
        }
    }

    /// Whether the player opened `instance`.
    fn own(&self, instance: &Instance) -> bool {
        self.account.as_ref().is_some_and(|me| me.id == instance.owner.id)
    }

    fn title(&self, instance: &Instance) -> String {
        match self.own(instance) {
            true => "Your instance".into(),
            false => format!("{}'s instance", tidy(&instance.owner.name)),
        }
    }

    /// What the page shows, from top to bottom.
    pub fn items(&self) -> Vec<Item<'_, Act>> {
        let busy = self.busy();
        // Grey while the hub is asked something.
        let button = |text: &str, act| (text.to_owned(), (!busy).then_some(act));
        let name = self.account.as_ref().map_or("", |a| a.name.as_str());
        let mut page = Vec::new();
        match self.page {
            Page::Hub => page.extend([
                Item::Title("CIVBB".into()),
                Item::Text("People meet in instances, which a hub opens for them. Who invited you knows its address.".into()),
                self.field("The hub's address, or an invite link", Field::Address),
                Item::Buttons(vec![button("Go on", Act::SignIn)]),
                // `cargo xtask pack` puts them there (ADR 0181).
                Item::Text("The work of others in CIVBB and its licences are in the folder \"licences\" beside the program.".into()),
            ]),
            Page::New => page.extend([
                Item::Title("Who are you?".into()),
                Item::Text(format!("{} has no account for this PC yet.", self.hub)),
                self.field("Your name: 3 to 20 letters, digits and underscores", Field::Name),
                self.field("Invite code, for a new account", Field::Invite),
                Item::Buttons(vec![button("Make an account", Act::Register)]),
                Item::Text("Do you have an account, on another PC? Then type its name and add this PC to it, without an invite code.".into()),
                Item::Buttons(vec![
                    button("Add this PC", Act::AskToBeAdded),
                    button("Another hub", Act::AnotherHub),
                ]),
            ]),
            Page::Waiting => {
                let (code, minutes) = (self.code.as_ref())
                    .map_or((String::new(), 0), |(c, _)| (tidy(&c.code), c.expires_in.div_ceil(60)));
                page.extend([
                    Item::Title(code),
                    Item::Text(format!(
                        "This is the code of this PC. On the one that has your account, choose \"Add a device\" and type it there \
                         within {minutes} minutes. This page goes on by itself then."
                    )),
                    Item::Buttons(vec![button("Back", Act::Back)]),
                ]);
            }
            Page::Home => {
                page.extend([
                    Item::Title(format!("Hello, {name}")),
                    self.field("Invite link", Field::Link),
                    Item::Buttons(vec![button("Follow the link", Act::Enter)]),
                    Item::Buttons(vec![
                        button(&format!("Let in {}", who(Some(self.kind))), Act::NextKind),
                        button("Open an instance", Act::Open),
                    ]),
                ]);
                let some = self.instances.iter().skip(self.first).take(ENTRIES);
                page.extend(some.map(|i| Item::Entry {
                    title: self.title(i),
                    detail: format!(
                        "for {}, on {}{}",
                        who(i.kind),
                        tidy(&i.node),
                        if i.locked { ", locked" } else { "" }
                    ),
                    press: (!busy).then_some(Act::Join(i.id)),
                }));
                if self.instances.is_empty() && !busy {
                    page.push(Item::Text("No instance is open to you now.".into()));
                }
                let mut list = vec![button("Look again", Act::Refresh)];
                if self.instances.len() > ENTRIES {
                    list.push(button(&format!("More of {}", self.instances.len()), Act::More));
                }
                page.extend([
                    Item::Buttons(list),
                    Item::Buttons(vec![
                        button("Friends", Act::Friends),
                        button("Avatars", Act::Avatars),
                        button("Add a device", Act::AddDevice),
                        button("Another hub", Act::AnotherHub),
                    ]),
                ]);
            }
            Page::Add => page.extend([
                Item::Title("Add a device".into()),
                Item::Text(format!(
                    "Whoever holds the device that you add is {name} from then on, and can take the account from you. Type only a code \
                     that you see on a device of your own, never one that somebody sent you.",
                )),
                self.field("The code that your other device shows", Field::Code),
                Item::Buttons(vec![
                    button("It is mine: add it", Act::Add),
                    button("Back", Act::Back),
                ]),
            ]),
            Page::Inside => {
                let instance = self.inside.as_ref();
                page.push(Item::Title(instance.map_or(String::new(), |i| self.title(i))));
                match self.connection {
                    Connection::Joining => page.push(Item::Text(
                        "Going in. If it takes long, its server does not answer; it is asked again until it does.".into(),
                    )),
                    Connection::There => {}
                    Connection::Lost(_) => page.push(Item::Problem(
                        "The connection is lost. It is tried again until it is back.".into(),
                    )),
                }
                if instance.is_some_and(|i| self.own(i)) {
                    match &self.invite {
                        None => page.push(Item::Buttons(vec![button("Make an invite link", Act::Invite)])),
                        Some(link) => page.extend([
                            Item::Text(format!("This link lets in {USES} others, for a day:\n{link}")),
                            Item::Buttons(vec![
                                ("Copy the link".into(), Some(Act::Copy)),
                                button("Another one", Act::Invite),
                            ]),
                        ]),
                    }
                } else {
                    page.push(Item::Text("Who opened the instance can invite others.".into()));
                }
                if let Some(instance) = instance {
                    self.rule_buttons(instance, &mut page);
                }
                page.push(Item::Buttons(vec![
                    button("Friends", Act::Friends),
                    button("Avatars", Act::Avatars),
                ]));
                // These never wait for the hub.
                page.push(Item::Buttons(vec![
                    ("Close this page".into(), Some(Act::Back)),
                    ("Leave the instance".into(), Some(Act::Leave)),
                ]));
            }
            Page::Friends => self.friends_items(&mut page),
            Page::Friend => self.friend_items(&mut page),
            Page::Blocked => self.blocked_items(&mut page),
            Page::Avatars => self.avatars_items(&mut page),
            Page::People => self.people_items(&mut page),
            Page::Person => self.person_items(&mut page),
        }
        if busy {
            page.push(Item::Text("Asking the hub ...".into()));
        }
        if !self.note.is_empty() {
            page.push(Item::Problem(self.note.clone()));
        }
        page
    }
}
