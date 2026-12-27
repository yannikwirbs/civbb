//! The pages of an instance's owner and moderators: who is here and who is kept out, and what may be done to one of them (ADR 0243).

use std::sync::Arc;

use civbb_hub_client::{Account, Hub, Instance, Role, State};
use civbb_protocol::{AccountId, InstanceId, PlayerId};
use civbb_ui::form::Item;

use super::work::{Answer, Deed, Job, Ruled};
use super::{Act, ENTRIES, Order, Page, Start};

/// Somebody else in the instance.
struct Here {
    number: PlayerId,
    who: AccountId,
    /// Once the hub told it.
    name: Option<String>,
}

/// What is known of those in the instance, and of those kept from something there.
#[derive(Default)]
pub(super) struct Rule {
    /// By number, so that who comes is last and moves nobody.
    here: Vec<Here>,
    moderators: Vec<Account>,
    banned: Vec<Account>,
    muted: Vec<Account>,
    /// Who the hub says is inside, of whom `here` may lack some.
    inside: Vec<Account>,
    /// Whose page [`Page::Person`] is, and their name, as they may leave.
    who: Option<(AccountId, String)>,
    /// The first one on the page of the list.
    first: usize,
    /// What to say once the hub did what was pressed.
    asked: Option<String>,
    /// The hub is asked how the instance is, without anybody waiting for it.
    looking: bool,
}

const NOT_ANY_MORE: &str = "you don't moderate this instance any more";

/// Does `deed` in the instance `id`, and reads how it is then.
pub(super) fn does(hub: &Arc<Hub>, id: InstanceId, deed: Deed) -> Result<Answer, Answer> {
    let refused = |why: &str| Answer::Failed {
        why: why.into(),
        no_account: false,
    };
    let done = match deed {
        Deed::Look => Ok(()),
        Deed::Lock(locked) => hub.lock(id, locked).map(drop),
        Deed::Kick(who) => hub.kick(id, who),
        Deed::Ban(who) => hub.ban(id, who),
        Deed::LetBack(who) => hub.unban(id, who),
        Deed::Mute(who) => hub.mute(id, who),
        Deed::Unmute(who) => hub.unmute(id, who),
        Deed::Name(who) => hub.name_moderator(id, who),
        Deed::Unname(who) => hub.remove_moderator(id, who),
    };
    match (done, deed) {
        // Somebody else took it back first, or the right to is gone, which shows in what is read below.
        (Err(e), Deed::LetBack(_) | Deed::Unmute(_) | Deed::Unname(_)) if e.is("not_found") => {}
        (Err(e), Deed::Name(_)) if e.is("not_found") => return Err(refused("only a friend can be made a moderator")),
        (Err(e), _) if e.is("not_found") => return Err(refused(NOT_ANY_MORE)),
        (done, _) => done?,
    }
    let instance = hub.instances()?.into_iter().find(|i| i.id == id);
    let instance = instance.ok_or_else(|| refused(NOT_ANY_MORE))?;
    let mut ruled = Ruled {
        moderators: Vec::new(),
        inside: Vec::new(),
        banned: Vec::new(),
        muted: Vec::new(),
        friends: None,
        instance,
    };
    if ruled.instance.role != Role::Visitor {
        ruled.moderators = hub.moderators(id)?;
        ruled.banned = hub.banned(id)?;
        ruled.muted = hub.muted(id)?;
        ruled.inside = hub.inside(id)?;
    }
    // No deed changes who is a friend.
    if ruled.instance.role == Role::Owner && deed == Deed::Look {
        ruled.friends = Some(hub.friends()?);
    }
    Ok(Answer::Ruled(Box::new(ruled)))
}

fn has(list: &[Account], who: AccountId) -> bool {
    list.iter().any(|a| a.id == who)
}

impl Rule {
    fn here(&self, who: AccountId) -> Option<&Here> {
        self.here.iter().find(|h| h.who == who)
    }

    fn name(&self, who: AccountId) -> String {
        let here = self.here(who);
        let lists = [&self.inside, &self.moderators, &self.banned, &self.muted];
        let listed = || lists.into_iter().flatten().find(|a| a.id == who);
        (here.and_then(|h| h.name.clone()))
            .or_else(|| listed().map(|a| a.name.clone()))
            .or_else(|| here.map(|h| format!("Player {}", h.number.0)))
            .or_else(|| self.who.as_ref().filter(|w| w.0 == who).map(|w| w.1.clone()))
            .unwrap_or_default()
    }

    /// Everybody there is something to say of, once, but for `me`: those here first, then whom only the hub has there.
    fn people(&self, me: Option<AccountId>) -> Vec<AccountId> {
        let lists = [&self.inside, &self.moderators, &self.banned, &self.muted];
        let here = self.here.iter().map(|h| h.who);
        let mut all = Vec::new();
        for who in here.chain(lists.into_iter().flatten().map(|a| a.id)) {
            if Some(who) != me && !all.contains(&who) {
                all.push(who);
            }
        }
        all
    }

    /// How it is with `who`, in a few words.
    fn state(&self, who: AccountId) -> &'static str {
        match self.here(who) {
            Some(_) if has(&self.muted, who) => "here, muted",
            Some(_) => "here",
            None if has(&self.banned, who) => "banned",
            None if has(&self.inside, who) && has(&self.muted, who) => "here a moment ago, muted",
            None if has(&self.inside, who) => "here a moment ago",
            None if has(&self.moderators, who) => "a moderator, not here",
            None => "muted, not here",
        }
    }
}

impl Start {
    /// Whether one of these pages is the one.
    pub(super) fn among_people(&self) -> bool {
        matches!(self.page, Page::People | Page::Person)
    }

    /// Who else is in the instance: number, account and name, if that is known. Kept only while it shows.
    pub fn there<'a>(&mut self, players: impl Iterator<Item = (PlayerId, AccountId, Option<&'a str>)>) {
        if !self.among_people() {
            return;
        }
        let rule = &mut self.rule;
        rule.here.clear();
        rule.here.extend(players.map(|(number, who, name)| Here {
            number,
            who,
            name: name.map(String::from),
        }));
        rule.here.sort_by_key(|h| h.number);
        if let Some((who, kept)) = &mut rule.who
            && let Some(name) = rule.here.iter().find(|h| h.who == *who).and_then(|h| h.name.as_ref())
        {
            kept.clone_from(name);
        }
    }

    /// Back from one of these pages; this never waits for the hub.
    pub(super) fn back_from_people(&mut self) {
        self.note.clear();
        self.turn(match self.page {
            Page::Person => Page::People,
            _ => Page::Inside,
        });
    }

    /// Does what was pressed about those in the instance; the hub is not asked anything else now.
    pub(super) fn rule_act(&mut self, act: Act) {
        let Some(id) = self.inside.as_ref().map(|i| i.id) else {
            return;
        };
        match act {
            Act::People => {
                // Opened by hand: joining does not close it.
                self.unasked = false;
                self.rule.first = 0;
                self.turn(Page::People);
                self.ask(Job::Rule(id, Deed::Look));
            }
            Act::Person(who) => {
                self.rule.who = Some((who, self.rule.name(who)));
                self.turn(Page::Person);
            }
            Act::MorePeople => {
                let next = self.rule.first + ENTRIES;
                let all = self.rule.people(self.account.as_ref().map(|a| a.id)).len();
                self.rule.first = if next < all { next } else { 0 };
            }
            Act::Rule(deed) => {
                self.unasked = false;
                let name = self.rule.who.as_ref().map_or("", |w| w.1.as_str());
                self.rule.asked = match deed {
                    Deed::Look => None,
                    Deed::Lock(true) => Some("The instance is locked.".into()),
                    Deed::Lock(false) => Some("The instance is unlocked.".into()),
                    Deed::Kick(_) => Some(format!("{name} is out for five minutes.")),
                    Deed::Ban(_) => Some(format!("{name} is banned.")),
                    Deed::LetBack(_) => Some(format!("{name} may come back.")),
                    Deed::Mute(_) => Some(format!("Nobody hears {name} now.")),
                    Deed::Unmute(_) => Some(format!("{name} can be heard again.")),
                    Deed::Name(_) => Some(format!("{name} moderates here now.")),
                    Deed::Unname(_) => Some(format!("{name} moderates here no more.")),
                };
                self.ask(Job::Rule(id, deed));
            }
            _ => {}
        }
    }

    /// Asks how the instance is now, as what is known of it is as old as the join. Nobody waits for it.
    pub(super) fn look_inside(&mut self) {
        if let Some(instance) = &self.inside
            && !self.rule.looking
        {
            self.rule.looking = true;
            self.orders.push_back(Order::Ask(Job::LookInside(instance.id)));
        }
    }

    /// The hub did not do what was asked, which may be for what changed in the instance.
    pub(super) fn rule_failed(&mut self) {
        if self.rule.asked.take().is_some() || self.among_people() {
            self.look_inside();
        }
    }

    /// Takes what the hub says of the instance.
    pub(super) fn rule_answer(&mut self, answer: Answer) {
        match answer {
            Answer::Ruled(ruled) => {
                let Ruled {
                    instance,
                    moderators,
                    inside,
                    banned,
                    muted,
                    friends,
                } = *ruled;
                if self.inside.as_ref().is_none_or(|i| i.id != instance.id) {
                    return;
                }
                (self.rule.moderators, self.rule.banned, self.rule.muted) = (moderators, banned, muted);
                self.rule.inside = inside;
                if let Some(friends) = friends {
                    self.listed(friends);
                }
                if let Some(said) = self.rule.asked.take() {
                    self.note = said;
                }
                self.now_inside(instance);
            }
            Answer::SeenInside(instance) => {
                self.rule.looking = false;
                if let Some(instance) = instance {
                    self.now_inside(instance);
                }
            }
            _ => {}
        }
    }

    fn now_inside(&mut self, instance: Instance) {
        let among_people = self.among_people();
        let Some(inside) = self.inside.as_mut().filter(|i| i.id == instance.id) else {
            return;
        };
        *inside = instance;
        if inside.role == Role::Visitor && among_people {
            self.turn(Page::Inside);
            self.note = "You don't moderate this instance any more.".into();
        }
    }

    /// What the page of the instance has of this.
    pub(super) fn rule_buttons(&self, instance: &Instance, page: &mut Vec<Item<'_, Act>>) {
        if instance.locked {
            page.push(Item::Text("Locked: only the owner and moderators get in now.".into()));
        }
        if instance.role != Role::Visitor {
            let button = |text: &str, act| (text.to_owned(), (!self.busy()).then_some(act));
            let lock = if instance.locked { "Unlock" } else { "Lock" };
            page.push(Item::Buttons(vec![
                button("People here", Act::People),
                button(lock, Act::Rule(Deed::Lock(!instance.locked))),
            ]));
        }
    }

    /// The page of the list.
    pub(super) fn people_items(&self, page: &mut Vec<Item<'_, Act>>) {
        let busy = self.busy();
        let all = self.rule.people(self.account.as_ref().map(|a| a.id));
        let first = if self.rule.first < all.len() {
            self.rule.first
        } else {
            0
        };
        page.push(Item::Title("People here".into()));
        page.extend(all.iter().skip(first).take(ENTRIES).map(|&who| Item::Entry {
            title: self.rule.name(who),
            detail: self.rule.state(who).into(),
            press: (!busy).then_some(Act::Person(who)),
        }));
        if all.is_empty() && !busy {
            page.push(Item::Text("Nobody else is here, and nobody is banned or muted.".into()));
        }
        if all.len() > ENTRIES {
            let more = (!busy).then_some(Act::MorePeople);
            page.push(Item::Buttons(vec![(format!("More of {}", all.len()), more)]));
        }
        page.push(Item::Buttons(vec![("Back".into(), Some(Act::Back))]));
    }

    /// The page of one of them.
    pub(super) fn person_items(&self, page: &mut Vec<Item<'_, Act>>) {
        let button = |text: &str, deed| (text.to_owned(), (!self.busy()).then_some(Act::Rule(deed)));
        let back = ("Back".to_owned(), Some(Act::Back));
        let (Some(&(who, _)), Some(instance)) = (self.rule.who.as_ref(), self.inside.as_ref()) else {
            return page.push(Item::Buttons(vec![back]));
        };
        let rule = &self.rule;
        let name = rule.name(who);
        let [here, moderator, banned, muted] = [
            rule.here(who).is_some(),
            has(&rule.moderators, who),
            has(&rule.banned, who),
            has(&rule.muted, who),
        ];
        // Only the hub has them there.
        let lately = !here && !banned && has(&rule.inside, who);
        let mut told = match (here, lately) {
            (true, _) => format!("{name} is here."),
            (false, true) => format!("{name} was here a moment ago."),
            (false, false) => format!("{name} is not here."),
        };
        for (is, what) in [
            (moderator, " They moderate this instance."),
            (banned, " They are banned."),
            (muted, " Nobody hears them."),
        ] {
            if is {
                told += what;
            }
        }
        page.extend([Item::Title(name.clone()), Item::Text(told)]);
        let owner = instance.role == Role::Owner;
        if who == instance.owner.id {
            let why = format!("{name} opened this instance: nothing of this can be done to them.");
            page.push(Item::Text(why));
            return page.push(Item::Buttons(vec![back]));
        }
        if !owner && moderator {
            let why = format!("{name} moderates like you: only the owner can do anything here.");
            page.push(Item::Text(why));
            return page.push(Item::Buttons(vec![back]));
        }
        let mut buttons = Vec::new();
        if here || lately {
            page.push(Item::Text(
                "A kick puts them out for five minutes; they can come back then.".into(),
            ));
            buttons.push(button("Kick", Deed::Kick(who)));
        }
        buttons.push(match banned {
            true => button("Let back in", Deed::LetBack(who)),
            false => button("Ban", Deed::Ban(who)),
        });
        buttons.push(match muted {
            true => button("Let them speak", Deed::Unmute(who)),
            false => button("Mute for everybody", Deed::Mute(who)),
        });
        page.push(Item::Buttons(buttons));
        let mut last = Vec::new();
        let friend = (self.friends.all()).any(|f| f.state == State::Friends && f.account.id == who);
        if owner && moderator {
            last.push(button("Take the moderator's right back", Deed::Unname(who)));
        } else if owner && friend && here {
            last.push(button("Make a moderator", Deed::Name(who)));
        }
        last.push(back);
        page.push(Item::Buttons(last));
    }
}

#[cfg(test)]
mod tests {
    use civbb_protocol::hex;

    use super::*;

    const HUB: &str = "https://hub.example.org";

    fn account(n: u8, name: &str) -> Account {
        Account {
            id: AccountId([n; 16]),
            name: name.into(),
        }
    }

    fn instance(id: u64, role: &str) -> Instance {
        let json = serde_json::json!({
            "id": hex::encode(&id.to_be_bytes()),
            "owner": { "id": hex::encode(&[1; 16]), "name": "Anna" },
            "node": "node",
            "type": "friends_only",
            "locked": false,
            "role": role,
        });
        serde_json::from_value(json).unwrap()
    }

    fn friend(n: u8, name: &str) -> civbb_hub_client::Friend {
        let json = serde_json::json!({
            "account": { "id": hex::encode(&[n; 16]), "name": name },
            "state": "friends",
            "presence": "offline",
            "instance": null,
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

    /// In instance 7 as the account `me`, with its page shown.
    fn inside(me: u8, role: &str) -> Start {
        let mut start = Start::new(Some(HUB));
        start.answer(Answer::SignedIn(HUB.into(), Some(account(me, "Me"))));
        start.answer(Answer::Instances(Vec::new()));
        start.inside = Some(instance(7, role));
        start.turn(Page::Inside);
        start.open(true);
        start.answer(Answer::SeenInside(None));
        orders(&mut start);
        start
    }

    fn ruled(start: &mut Start, role: &str, [moderators, banned, muted]: [&[(u8, &str)]; 3]) {
        let list = |l: &[(u8, &str)]| l.iter().map(|&(n, name)| account(n, name)).collect();
        start.answer(Answer::Ruled(Box::new(Ruled {
            instance: instance(7, role),
            moderators: list(moderators),
            inside: Vec::new(),
            banned: list(banned),
            muted: list(muted),
            friends: (role == "owner").then(|| vec![friend(2, "Ben"), friend(3, "Cleo")]),
        })));
    }

    /// The hub says that these are inside; said after [`ruled`], which leaves nobody there.
    fn hub_has(start: &mut Start, role: &str, muted: &[(u8, &str)], inside: &[(u8, &str)]) {
        let list = |l: &[(u8, &str)]| l.iter().map(|&(n, name)| account(n, name)).collect();
        start.answer(Answer::Ruled(Box::new(Ruled {
            instance: instance(7, role),
            moderators: Vec::new(),
            inside: list(inside),
            banned: Vec::new(),
            muted: list(muted),
            friends: None,
        })));
    }

    /// These are there: number, account, name.
    fn there(start: &mut Start, players: &[(u32, u8, Option<&str>)]) {
        let players = players
            .iter()
            .map(|&(number, n, name)| (PlayerId(number as _), AccountId([n; 16]), name));
        start.there(players);
    }

    /// On the page of `who`, everything that there is to read and press.
    fn person(start: &mut Start, who: u8) -> String {
        start.act(Act::Person(AccountId([who; 16])));
        let page = read(start);
        start.act(Act::Back);
        page
    }

    #[test]
    fn each_role_gets_its_buttons() {
        let buttons = ["Kick", "Ban", "Mute for everybody", "Make a moderator"];
        let mut start = inside(1, "owner");
        assert!(read(&start).contains("People here | Lock"));
        start.act(Act::People);
        there(&mut start, &[(1, 2, Some("Ben")), (2, 4, Some("Dan"))]);
        ruled(&mut start, "owner", [&[], &[], &[]]);
        let ben = person(&mut start, 2);
        assert!(buttons.iter().all(|b| ben.contains(b)), "{ben}");
        // No friend of hers.
        assert!(!person(&mut start, 4).contains("Make a moderator"));
        ruled(&mut start, "owner", [&[(2, "Ben")], &[(2, "Ben")], &[(2, "Ben")]]);
        let ben = person(&mut start, 2);
        for button in ["Take the moderator's right back", "Let back in", "Let them speak"] {
            assert!(ben.contains(button), "{ben}");
        }

        let mut start = inside(2, "moderator");
        assert!(read(&start).contains("People here | Lock"));
        start.act(Act::People);
        there(
            &mut start,
            &[(1, 1, Some("Anna")), (2, 3, Some("Cleo")), (3, 4, Some("Dan"))],
        );
        ruled(&mut start, "moderator", [&[(2, "Me"), (4, "Dan")], &[], &[]]);
        for protected in [1, 4] {
            let page = person(&mut start, protected);
            assert!(buttons.iter().all(|b| !page.contains(b)), "{page}");
            assert!(page.contains("Back"));
        }
        let cleo = person(&mut start, 3);
        assert!(cleo.contains("Kick | Ban | Mute for everybody") && !cleo.contains("Make a moderator"));

        let start = inside(3, "visitor");
        let page = read(&start);
        assert!(!page.contains("Lock") && !page.contains("People"), "{page}");
    }

    #[test]
    fn the_list_shows_who_is_here_and_who_is_kept_out() {
        let mut start = inside(1, "owner");
        there(&mut start, &[(3, 2, None)]);
        start.act(Act::People);
        assert!(
            !read(&start).contains("Player"),
            "nothing is kept while it does not show"
        );
        there(&mut start, &[(9, 3, Some("Cleo")), (7, 2, None)]);
        ruled(
            &mut start,
            "owner",
            [
                &[(2, "Ben_listed"), (4, "Dan")],
                &[(5, "Eve"), (4, "Dan")],
                &[(3, "Cleo"), (6, "Fay"), (8, "Gus")],
            ],
        );
        let page = read(&start);
        let lines: Vec<_> = page.lines().skip(1).take(6).collect();
        assert_eq!(
            lines,
            [
                "Ben_listed: here",
                "Cleo: here, muted",
                "Dan: banned",
                "Eve: banned",
                "Fay: muted, not here",
                "More of 6",
            ]
        );
        start.act(Act::MorePeople);
        assert!(read(&start).contains("Gus: muted, not here") && !read(&start).contains("Cleo"));
        start.act(Act::MorePeople);
        assert!(read(&start).contains("Cleo"));
        ruled(&mut start, "owner", [&[(4, "Dan")], &[], &[]]);
        assert!(read(&start).contains("Player 7: here") && read(&start).contains("Dan: a moderator, not here"));
        // The name stays with the page of who leaves.
        start.act(Act::Person(AccountId([3; 16])));
        there(&mut start, &[]);
        assert!(read(&start).starts_with("Cleo\nCleo is not here."), "{}", read(&start));
    }

    #[test]
    fn whom_only_the_hub_has_there_was_here_a_moment_ago() {
        let mut start = inside(1, "owner");
        start.act(Act::People);
        there(&mut start, &[(1, 2, Some("Ben"))]);
        let has = [(1, "Me"), (2, "Ben"), (3, "Cleo"), (4, "Dan")];
        hub_has(&mut start, "owner", &[(4, "Dan"), (5, "Eve")], &has);
        let page = read(&start);
        let lines: Vec<_> = page.lines().skip(1).take(4).collect();
        assert_eq!(
            lines,
            [
                "Ben: here",
                "Cleo: here a moment ago",
                "Dan: here a moment ago, muted",
                "Eve: muted, not here",
            ]
        );
        let cleo = person(&mut start, 3);
        assert!(cleo.starts_with("Cleo\nCleo was here a moment ago."), "{cleo}");
        assert!(
            cleo.contains("Kick | Ban") && !cleo.contains("Make a moderator"),
            "{cleo}"
        );
        // Announced by the node, she is on the list once.
        there(&mut start, &[(1, 2, Some("Ben")), (2, 3, Some("Cleo"))]);
        let page = read(&start);
        assert_eq!(page.matches("Cleo").count(), 1, "{page}");
        assert!(page.contains("Cleo: here\n"), "{page}");
    }

    #[test]
    fn a_role_that_ends_leads_back_to_the_instance() {
        let mut start = inside(2, "moderator");
        start.act(Act::People);
        there(&mut start, &[(1, 3, Some("Cleo"))]);
        ruled(&mut start, "moderator", [&[], &[], &[]]);
        start.act(Act::Person(AccountId([3; 16])));
        start.answer(Answer::SeenInside(Some(instance(8, "visitor"))));
        start.answer(Answer::SeenInside(None));
        assert_eq!(start.page(), Page::Person);
        start.answer(Answer::SeenInside(Some(instance(7, "visitor"))));
        assert_eq!(start.page(), Page::Inside);
        assert!(read(&start).contains("You don't moderate this instance any more."));
        assert!(!read(&start).contains("People here"));
        // And a role given meanwhile shows.
        orders(&mut start);
        start.open(false);
        start.open(true);
        start.open(true);
        assert!(matches!(orders(&mut start)[..], [Job::LookInside(InstanceId(7))]) && !start.busy());
        start.answer(Answer::SeenInside(Some(instance(7, "moderator"))));
        assert!(read(&start).contains("People here"));
    }

    #[test]
    fn back_never_waits_and_a_refusal_is_said() {
        let mut start = inside(1, "owner");
        start.act(Act::People);
        there(&mut start, &[(1, 2, Some("Ben"))]);
        assert!(start.busy());
        start.escape();
        assert_eq!(start.page(), Page::Inside);
        ruled(&mut start, "owner", [&[], &[], &[]]);
        orders(&mut start);
        start.act(Act::People);
        ruled(&mut start, "owner", [&[], &[], &[]]);
        start.act(Act::Person(AccountId([2; 16])));
        orders(&mut start);
        let ban = Act::Rule(Deed::Ban(AccountId([2; 16])));
        start.act(ban);
        start.act(ban);
        assert!(matches!(
            orders(&mut start)[..],
            [Job::Rule(InstanceId(7), Deed::Ban(_))]
        ));
        start.answer(Answer::Failed {
            why: "too often: wait a little".into(),
            no_account: false,
        });
        assert!(read(&start).contains("Too often: wait a little.") && !read(&start).contains("is banned"));
        assert!(matches!(orders(&mut start)[..], [Job::LookInside(_)]));
        start.act(ban);
        start.act(Act::Back);
        start.act(Act::Back);
        assert_eq!(start.page(), Page::Inside);
        ruled(&mut start, "owner", [&[], &[(2, "Ben")], &[]]);
        assert!(read(&start).contains("Ben is banned."));
    }
}
