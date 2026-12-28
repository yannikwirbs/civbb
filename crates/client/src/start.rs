//! The start screen (ADR 0229): signing in at a hub, opening an instance or entering an invite link, and leaving again. [`Start`] is
//! its state without window, network or renderer: it is told what was typed, pressed and answered, and says what to show and what
//! to do. [`screen`] puts it in front of the player, [`work`] asks the hub.

mod avatars;
mod blocked;
pub mod files;
mod friends;
mod page;
mod rule;
pub mod screen;
mod upload;
pub mod work;

use std::collections::VecDeque;
use std::fmt;

use civbb_hub_client::{Account, DeviceCode, Instance, Kind, Link};
use civbb_protocol::message::AvatarId;
use civbb_protocol::{AccountId, InstanceId};
use civbb_ui::form::{Key, Line};

use crate::net::Status;
use work::{Answer, Deed, Job, Ready};

/// Seconds between questions whether this device was added to the account. The hub's limit for signing in is one in 6 s.
const LOOK: f32 = 10.0;
/// A connection lost for longer than this many seconds is told on the page of the instance.
const PATIENCE: f32 = 3.0;
/// Entries of the list on one page.
const ENTRIES: usize = 5;
/// An invite link lets in so many, for so long: a few friends, today.
const USES: u32 = 10;
const LIFE: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// What is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// Which hub.
    Hub,
    /// The hub has no account for this device: make one, or add the device to one.
    New,
    /// This device waits, with a code, to be added to an account.
    Waiting,
    /// Signed in: open or enter an instance.
    Home,
    /// Adding another device, by the code that it shows.
    Add,
    /// In an instance; the page is shown over it when asked for.
    Inside,
    /// The list of friends, in an instance or not.
    Friends,
    /// One of them.
    Friend,
    /// Those the account has blocked.
    Blocked,
    /// Those in the instance and those kept from something there, for its owner and moderators.
    People,
    /// One of them.
    Person,
    /// The avatars, in an instance or not.
    Avatars,
}

/// What can be typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The address of a hub, or an invite link.
    Address,
    /// The account's name.
    Name,
    /// The code for a new account.
    Invite,
    /// A link to an instance.
    Link,
    /// The code that a new device shows.
    Code,
    /// The name of somebody to be friends with.
    Friend,
    /// The path of a package file.
    Package,
}

const FIELDS: usize = 7;

/// What can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Type here.
    Focus(Field),
    /// Put there what is in the clipboard.
    Paste(Field),
    /// To the hub at the address typed.
    SignIn,
    /// Back to the choice of the hub.
    AnotherHub,
    /// Make an account.
    Register,
    /// Ask for a code that adds this device to an account.
    AskToBeAdded,
    /// Follow the link.
    Enter,
    /// The next kind of instance.
    NextKind,
    /// Open an instance of the kind chosen.
    Open,
    /// Join this one.
    Join(InstanceId),
    /// The next entries of the list.
    More,
    /// Ask for the list again.
    Refresh,
    /// To the page [`Page::Add`].
    AddDevice,
    /// Add the device with the code typed.
    Add,
    /// The page before.
    Back,
    /// Make a link to the own instance.
    Invite,
    /// Put that into the clipboard.
    Copy,
    /// Leave the instance.
    Leave,
    /// To the page [`Page::Friends`].
    Friends,
    /// To the page of this one.
    Friend(AccountId),
    /// The next friends of the list.
    MoreFriends,
    /// Ask the one whose name is typed to be friends.
    AskFriend,
    /// Accept what this one asked.
    Accept(AccountId),
    /// End the friendship, refuse what was asked, or take the question back.
    Unfriend(AccountId),
    /// Block this one (ADR 0245): the first time it is only asked whether.
    Block(AccountId),
    /// To the page [`Page::Blocked`].
    Blocked,
    /// Mark this one of the blocked.
    Marked(AccountId),
    /// Lift the block of this one.
    Unblock(AccountId),
    /// The next of the blocked.
    MoreBlocked,
    /// Hide from the friends, or no more.
    Hide(bool),
    /// To the page [`Page::Avatars`].
    Avatars,
    /// Wear this avatar from now on; `None`: the plain one.
    Wear(Option<AvatarId>),
    /// The next avatars of the list.
    MoreAvatars,
    /// Send the file whose path is typed to the hub.
    Upload,
    /// Choose an avatar to remove, or no more.
    RemoveAvatars(bool),
    /// Mark this one to be removed.
    MarkAvatar(AvatarId),
    /// Remove the marked one from the account.
    RemoveAvatar(AvatarId),
    /// To the page [`Page::People`].
    People,
    /// To the page of this one.
    Person(AccountId),
    /// The next of the list.
    MorePeople,
    /// Do this in the instance.
    Rule(Deed),
}

/// What the start screen wants done.
pub enum Order {
    /// Ask the hub, and give the answer to [`Start::answer`].
    Ask(Job),
    /// Join the instance.
    Enter(Box<Ready>),
    /// Leave it.
    Leave,
    /// Put this into the clipboard.
    Copy(String),
    /// Give what is in the clipboard to [`Start::paste`].
    Paste(Field),
    /// Wear this avatar, and keep the choice; `None`: the plain one.
    Wear(Option<AvatarId>),
}

/// Without what is in it: links and codes are secrets.
impl fmt::Debug for Order {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Order::Ask(_) => "Ask",
            Order::Enter(_) => "Enter",
            Order::Leave => "Leave",
            Order::Copy(_) => "Copy",
            Order::Paste(_) => "Paste",
            Order::Wear(_) => "Wear",
        })
    }
}

/// How the instance is reached.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Connection {
    /// Not joined yet.
    Joining,
    /// In it.
    There,
    /// Not any more, for so many seconds; it is tried again.
    Lost(f32),
}

/// The state of the start screen.
pub struct Start {
    page: Page,
    lines: [Line; FIELDS],
    focus: Option<Field>,
    /// What went wrong last, or else is worth saying.
    note: String,
    /// Questions to the hub without an answer. Until those are there nothing more is asked.
    waiting: usize,
    orders: VecDeque<Order>,
    /// The hub's address and the account there, once signed in.
    hub: String,
    account: Option<Account>,
    /// The link to follow once signed in.
    link: Option<Link>,
    /// The instances the account may join, and the first one on the page.
    instances: Vec<Instance>,
    first: usize,
    kind: Kind,
    /// What this device shows to be added, and since how many seconds.
    code: Option<(DeviceCode, f32)>,
    /// Seconds since the hub was asked whether it was.
    looked: f32,
    /// The instance the player is in.
    inside: Option<Instance>,
    /// The player is on the way into one: what it takes to join it is asked for.
    going: bool,
    friends: friends::Friends,
    blocked: blocked::Blocked,
    avatars: avatars::Avatars,
    rule: rule::Rule,
    connection: Connection,
    /// A link to it that was made.
    invite: Option<Link>,
    /// Its page is shown, and whether by itself, which ends by itself.
    open: bool,
    unasked: bool,
}

/// `text` from a stranger as part of a line: short, and without what could break or turn the line.
fn tidy(text: &str) -> String {
    let odd = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    text.chars().filter(|c| !odd(*c)).take(40).collect()
}

/// `text` as a sentence.
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    let end = if text.ends_with(['.', '!', '?']) { "" } else { "." };
    first.unwrap_or_default() + letters.as_str() + end
}

impl Start {
    /// The screen of who used the hub at the address `kept` last, if any: signs in there by itself.
    pub fn new(kept: Option<&str>) -> Start {
        let mut start = Start {
            page: Page::Hub,
            lines: Default::default(),
            focus: Some(Field::Address),
            note: String::new(),
            waiting: 0,
            orders: VecDeque::new(),
            hub: String::new(),
            account: None,
            link: None,
            instances: Vec::new(),
            first: 0,
            kind: Kind::InviteOnly,
            code: None,
            looked: 0.0,
            inside: None,
            going: false,
            friends: Default::default(),
            blocked: Default::default(),
            avatars: Default::default(),
            rule: Default::default(),
            connection: Connection::Joining,
            invite: None,
            open: false,
            unasked: false,
        };
        if let Some(address) = kept {
            start.lines[Field::Address as usize].set(address);
            start.sign_in();
        }
        start
    }

    /// Says `note` below the page.
    pub fn say(&mut self, note: &str) {
        self.note = note.into();
    }

    /// The page there is.
    pub fn page(&self) -> Page {
        self.page
    }

    /// Whether it is to be seen: always but in an instance.
    pub fn shows(&self) -> bool {
        self.inside.is_none() || self.open
    }

    /// Shows the page of the instance, or no more.
    pub fn open(&mut self, open: bool) {
        (self.open, self.unasked) = (open, false);
        if !open && self.inside.is_some() {
            self.turn(Page::Inside);
        }
        if open {
            self.look_inside();
        }
    }

    /// Whether the hub is asked something, so that nothing else can be.
    pub fn busy(&self) -> bool {
        self.waiting > 0
    }

    /// The next thing to be done.
    pub fn order(&mut self) -> Option<Order> {
        self.orders.pop_front()
    }

    fn line(&self, field: Field) -> &str {
        self.lines[field as usize].text().trim()
    }

    /// Writes `text` where the caret is.
    pub fn write(&mut self, text: &str) {
        if let Some(field) = self.focus {
            self.lines[field as usize].insert(text);
        }
    }

    /// Edits where the caret is.
    pub fn key(&mut self, key: Key) {
        if let Some(field) = self.focus {
            self.lines[field as usize].key(key);
        }
    }

    /// Puts `text` into `field`, in place of what was there.
    pub fn paste(&mut self, field: Field, text: &str) {
        self.focus = Some(field);
        self.lines[field as usize].set(text);
    }

    /// The field with the caret.
    pub fn focus(&self) -> Option<Field> {
        self.focus
    }

    /// The caret to the page's next field.
    pub fn next_field(&mut self) {
        let fields = self.fields();
        let now = fields.iter().position(|f| Some(*f) == self.focus);
        self.focus = fields.get(now.map_or(0, |i| (i + 1) % fields.len().max(1))).copied();
    }

    /// The page's fields.
    fn fields(&self) -> &'static [Field] {
        match self.page {
            Page::Hub => &[Field::Address],
            Page::New => &[Field::Name, Field::Invite],
            Page::Home => &[Field::Link],
            Page::Add => &[Field::Code],
            Page::Friends => &[Field::Friend],
            Page::Avatars => &[Field::Package],
            Page::Waiting | Page::Inside | Page::Friend | Page::Blocked | Page::People | Page::Person => &[],
        }
    }

    /// Enter was pressed: does what the page's fields are for.
    pub fn enter(&mut self) {
        let act = match self.page {
            Page::Hub => Act::SignIn,
            // The second field first, and no account by accident.
            Page::New if self.focus == Some(Field::Name) => return self.next_field(),
            Page::New => Act::Register,
            Page::Home => Act::Enter,
            Page::Add => Act::Add,
            Page::Friends => Act::AskFriend,
            Page::Avatars => Act::Upload,
            Page::Waiting | Page::Inside | Page::Friend | Page::Blocked | Page::People | Page::Person => return,
        };
        self.act(act);
    }

    /// Escape was pressed: back, if there is a way.
    pub fn escape(&mut self) {
        match self.page {
            Page::Inside => self.open(false),
            Page::Waiting
            | Page::Add
            | Page::Friends
            | Page::Friend
            | Page::Blocked
            | Page::Avatars
            | Page::People
            | Page::Person => self.act(Act::Back),
            Page::Hub | Page::New | Page::Home => {}
        }
    }

    fn turn(&mut self, page: Page) {
        self.page = page;
        self.friends.unsure();
        self.avatars.stop_removing();
        self.focus = self.fields().first().copied();
    }

    fn ask(&mut self, job: Job) {
        self.waiting += 1;
        self.orders.push_back(Order::Ask(job));
    }

    /// Does what was pressed, if the page has it now.
    pub fn act(&mut self, act: Act) {
        match act {
            Act::Focus(field) => return self.focus = Some(field),
            Act::Paste(field) => return self.orders.push_back(Order::Paste(field)),
            Act::Copy => {
                if let Some(link) = &self.invite {
                    self.note = "The link is in the clipboard.".into();
                    self.orders.push_back(Order::Copy(link.to_string()));
                }
                return;
            }
            Act::Leave => {
                self.going = false;
                return self.leave("");
            }
            Act::Back if self.page == Page::Inside => return self.open(false),
            Act::Back if self.among_friends() => return self.back_from_friends(),
            Act::Back if self.page == Page::Blocked => return self.back_from_blocked(),
            Act::Back if self.among_people() => return self.back_from_people(),
            Act::Back if self.page == Page::Avatars => return self.back_from_avatars(),
            // Nothing waits for an upload, and it waits for nothing.
            Act::Upload => return self.upload_typed(),
            // One thing after the other: what is asked for may change the page.
            _ if self.busy() => return,
            _ => self.note.clear(),
        }
        match act {
            Act::SignIn => self.sign_in(),
            Act::AnotherHub => {
                (self.account, self.instances) = (None, Vec::new());
                self.friends = Default::default();
                self.blocked = Default::default();
                self.avatars.forget();
                self.turn(Page::Hub);
            }
            Act::Register => {
                let [name, invite] = [Field::Name, Field::Invite].map(|f| self.line(f).to_owned());
                if name.is_empty() || invite.is_empty() {
                    self.note = "An account needs a name and an invite code.".into();
                } else {
                    self.ask(Job::Register { name, invite });
                }
            }
            Act::AskToBeAdded => match self.line(Field::Name).to_owned() {
                name if name.is_empty() => self.note = "What is the name of your account?".into(),
                name => self.ask(Job::AskToBeAdded { name }),
            },
            Act::Enter => match self.line(Field::Link).parse::<Link>() {
                Ok(link) => self.follow(link),
                Err(why) => self.note = sentence(&why),
            },
            Act::NextKind => {
                self.kind = match self.kind {
                    Kind::InviteOnly => Kind::FriendsOnly,
                    Kind::FriendsOnly => Kind::FriendsPlus,
                    Kind::FriendsPlus => Kind::Public,
                    Kind::Public => Kind::InviteOnly,
                }
            }
            Act::Open => {
                self.going = true;
                self.ask(Job::Open(self.kind));
            }
            Act::Join(id) => {
                let known = self
                    .instances
                    .iter()
                    .chain(self.friends.instances())
                    .find(|i| i.id == id);
                if let Some(instance) = known.cloned() {
                    self.going = true;
                    self.ask(Job::Join(instance));
                }
            }
            Act::More => {
                let next = self.first + ENTRIES;
                self.first = if next < self.instances.len() { next } else { 0 };
            }
            Act::Refresh => self.ask(Job::Instances { quiet: false }),
            Act::AddDevice => self.turn(Page::Add),
            Act::Add => match self.line(Field::Code).to_owned() {
                code if code.is_empty() => self.note = "Which code does the other device show?".into(),
                code => self.ask(Job::Add { code }),
            },
            Act::Back => {
                let home = self.account.is_some();
                self.code = None;
                self.turn(if home { Page::Home } else { Page::New });
            }
            Act::Invite => {
                if let Some(instance) = &self.inside {
                    self.ask(Job::Invite(instance.id));
                }
            }
            Act::Friends
            | Act::Friend(_)
            | Act::MoreFriends
            | Act::AskFriend
            | Act::Accept(_)
            | Act::Unfriend(_)
            | Act::Block(_)
            | Act::Hide(_) => self.friends_act(act),
            Act::Blocked | Act::Marked(_) | Act::Unblock(_) | Act::MoreBlocked => self.blocked_act(act),
            Act::Avatars
            | Act::Wear(_)
            | Act::MoreAvatars
            | Act::RemoveAvatars(_)
            | Act::MarkAvatar(_)
            | Act::RemoveAvatar(_) => self.avatars_act(act),
            Act::People | Act::Person(_) | Act::MorePeople | Act::Rule(_) => self.rule_act(act),
            Act::Focus(_) | Act::Paste(_) | Act::Copy | Act::Leave | Act::Upload => {}
        }
    }

    /// To the hub at the address typed, or to that of the link typed there instead, which is followed then.
    fn sign_in(&mut self) {
        let typed = self.line(Field::Address).to_owned();
        self.link = match typed.contains('#').then(|| typed.parse::<Link>()).transpose() {
            Err(why) => return self.note = sentence(&why),
            Ok(link) => link,
        };
        let address = self.link.as_ref().map_or(typed, |link| link.hub().to_owned());
        self.ask(Job::SignIn { address });
    }

    fn follow(&mut self, link: Link) {
        if link.hub() == self.hub {
            self.going = true;
            self.ask(Job::Enter(link));
        } else {
            self.note = format!(
                "This link is one of another hub, {}. Choose \"Another hub\" and paste it there.",
                link.hub()
            );
        }
    }

    /// Signed in as `account`.
    fn home(&mut self, account: Account) {
        (self.account, self.code) = (Some(account), None);
        // What was typed counts once, or is no secret.
        self.lines[Field::Invite as usize].set("");
        self.note.clear();
        self.turn(Page::Home);
        match self.link.take() {
            Some(link) => self.follow(link),
            None => self.ask(Job::Instances { quiet: false }),
        }
    }

    /// Takes the answer to a question.
    pub fn answer(&mut self, answer: Answer) {
        // The device that waits looks without keeping anybody from anything.
        if !matches!(
            answer,
            Answer::Looked(_) | Answer::SeenFriends(_) | Answer::SeenInside(_) | Answer::Uploaded(_)
        ) {
            self.waiting = self.waiting.saturating_sub(1);
        }
        match answer {
            Answer::SignedIn(hub, Some(account)) => {
                self.hub = hub;
                self.home(account);
            }
            Answer::SignedIn(hub, None) => {
                self.hub = hub;
                self.turn(Page::New);
            }
            Answer::Code(code) => {
                (self.code, self.looked) = (Some((code, 0.0)), 0.0);
                self.turn(Page::Waiting);
            }
            Answer::Looked(account) => {
                if let Some(account) = account.filter(|_| self.page == Page::Waiting) {
                    self.home(account);
                }
            }
            Answer::Added => {
                self.lines[Field::Code as usize].set("");
                self.note = "The other device has your account now.".into();
                self.turn(Page::Home);
            }
            Answer::Instances(instances) => (self.instances, self.first) = (instances, 0),
            Answer::Ready(ready) if self.going => {
                self.going = false;
                self.lines[Field::Link as usize].set("");
                self.inside = Some(ready.instance.clone());
                (self.connection, self.invite) = (Connection::Joining, None);
                self.rule = Default::default();
                (self.open, self.unasked) = (true, true);
                self.turn(Page::Inside);
                self.orders.push_back(Order::Enter(ready));
            }
            Answer::Ready(_) => {}
            Answer::Link(id, link) => {
                if self.inside.as_ref().is_some_and(|i| i.id == id) {
                    self.invite = Some(link);
                }
            }
            answer @ (Answer::Friends { .. } | Answer::SeenFriends(_)) => self.friends_answer(answer),
            Answer::Blocked(all) => self.blocked_answer(all),
            Answer::Avatars(packages) => self.avatars_answer(packages),
            Answer::Uploaded(done) => self.upload_answer(*done),
            answer @ (Answer::Ruled(_) | Answer::SeenInside(_)) => self.rule_answer(answer),
            Answer::Failed { why, no_account } => {
                self.going = false;
                self.friends.failed();
                self.note = sentence(&why);
                if no_account && self.inside.is_none() {
                    self.account = None;
                    self.turn(Page::New);
                } else if self.page == Page::Home {
                    // An instance may be open all the same, or gone. If this fails too, nothing more is said.
                    self.ask(Job::Instances { quiet: true });
                }
                self.rule_failed();
            }
            Answer::Nothing => {}
        }
    }

    /// Notes how it is with the connection to the instance.
    pub fn connected(&mut self, status: &Status) {
        if self.inside.is_none() {
            return;
        }
        match status {
            Status::Joining => {}
            Status::Joined(_) => {
                self.connection = Connection::There;
                if self.unasked {
                    self.open(false);
                }
            }
            Status::Lost(_) => {
                if self.connection == Connection::There {
                    self.connection = Connection::Lost(0.0);
                }
            }
            Status::Ended(why) => {
                // The node's part of it is for the log.
                let why = why.split_once("refused: ").map_or(why.as_str(), |(_, why)| why);
                self.leave(&format!("You are out of the instance: {why}"));
            }
        }
    }

    /// Out of the instance, back to the hub.
    fn leave(&mut self, note: &str) {
        if self.inside.is_none() {
            return;
        }
        (self.inside, self.invite, self.open) = (None, None, false);
        self.rule = Default::default();
        self.note = if note.is_empty() { String::new() } else { sentence(note) };
        self.turn(Page::Home);
        self.orders.push_back(Order::Leave);
        self.ask(Job::Instances { quiet: true });
    }

    /// `seconds` went by.
    pub fn wait(&mut self, seconds: f32) {
        self.friends_wait(seconds);
        if let Connection::Lost(since) = &mut self.connection
            && self.inside.is_some()
        {
            let before = *since;
            *since += seconds;
            if before <= PATIENCE && *since > PATIENCE && !self.open {
                (self.open, self.unasked) = (true, true);
                self.turn(Page::Inside);
            }
        }
        let Some((code, since)) = self.code.as_mut().filter(|_| self.page == Page::Waiting) else {
            return;
        };
        *since += seconds;
        self.looked += seconds;
        if *since > code.expires_in as f32 {
            self.code = None;
            self.note = "Nobody typed the code in time. Ask for another one.".into();
            self.turn(Page::New);
        } else if self.looked > LOOK {
            self.looked = 0.0;
            self.orders.push_back(Order::Ask(Job::Look));
        }
    }
}

#[cfg(test)]
mod tests {
    use civbb_protocol::{AccountId, hex};
    use civbb_ui::form::Item;

    use super::*;

    const HUB: &str = "https://hub.example.org";
    const LINK: &str = "https://hub.example.org/join#ABCD-EFGH";

    fn account(n: u8, name: &str) -> Account {
        Account {
            id: AccountId([n; 16]),
            name: name.into(),
        }
    }

    fn instance(id: u64, owner: u8, node: &str) -> Instance {
        let json = serde_json::json!({
            "id": hex::encode(&id.to_be_bytes()),
            "owner": { "id": hex::encode(&[owner; 16]), "name": "Anna" },
            "node": node,
            "type": "friends_only",
            "locked": false,
        });
        serde_json::from_value(json).unwrap()
    }

    fn failed(why: &str) -> Answer {
        Answer::Failed {
            why: why.into(),
            no_account: false,
        }
    }

    /// Everything the page says and everything typed there.
    fn read(start: &Start) -> String {
        let text = |i: Item<Act>| match i {
            Item::Title(t) | Item::Text(t) | Item::Problem(t) => t,
            Item::Entry { title, detail, .. } => format!("{title}: {detail}"),
            Item::Line { .. } | Item::Buttons(_) => String::new(),
        };
        start.items().into_iter().map(text).collect::<Vec<_>>().join("\n")
    }

    /// Signed in, with what was asked taken out.
    fn home(instances: Vec<Instance>) -> Start {
        let mut start = Start::new(Some(HUB));
        start.answer(Answer::SignedIn(HUB.into(), Some(account(1, "Ben"))));
        start.answer(Answer::Instances(instances));
        while start.order().is_some() {}
        assert!(!start.busy() && start.page() == Page::Home);
        start
    }

    fn job(start: &mut Start) -> Job {
        match start.order() {
            Some(Order::Ask(job)) => job,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn one_question_at_a_time_and_leaving_never_waits() {
        let mut start = home(vec![instance(7, 2, "node")]);
        start.act(Act::Open);
        start.act(Act::Open);
        start.act(Act::AnotherHub);
        assert!(matches!(job(&mut start), Job::Open(Kind::InviteOnly)));
        assert!(start.order().is_none() && start.page() == Page::Home);
        start.answer(failed("there is no room"));
        assert!(read(&start).contains("There is no room."));
        assert!(matches!(job(&mut start), Job::Instances { quiet: true }));
        // That one fails too: no more questions, and what went wrong first is still said.
        start.answer(Answer::Nothing);
        assert!(start.order().is_none() && read(&start).contains("There is no room."));

        start.turn(Page::Inside);
        start.inside = Some(instance(7, 1, "node"));
        start.act(Act::Invite);
        start.act(Act::Leave);
        assert_eq!(start.page(), Page::Home);
        assert!(matches!(job(&mut start), Job::Invite(_)));
        assert!(matches!(start.order(), Some(Order::Leave)));
        // The link comes when nobody is there any more.
        start.answer(Answer::Link(InstanceId(7), LINK.parse().unwrap()));
        assert!(start.invite.is_none() && start.busy());
    }

    #[test]
    fn what_somebody_pastes_in_the_wrong_place_is_not_repeated() {
        for text in ["WXYZ-2345-WXYZ-2345", "https://hub.example.org/room#WXYZ-2345"] {
            let mut start = Start::new(None);
            start.paste(Field::Address, text);
            start.enter();
            if let Some(Order::Ask(Job::SignIn { address })) = start.order() {
                let folder = std::env::temp_dir().join(format!("civbb-start-wrong-{}", std::process::id()));
                let mut worker = work::Worker::new(folder.clone()).unwrap();
                worker.ask(Job::SignIn { address });
                let answer = loop {
                    match worker.answer() {
                        Some(answer) => break answer,
                        None => std::thread::yield_now(),
                    }
                };
                start.answer(answer);
                std::fs::remove_dir_all(folder).unwrap();
            }
            let page = read(&start);
            assert!(
                page.contains("as in https://hub.example.org") && !page.contains("WXYZ"),
                "{page}"
            );
        }
        let order = Order::Copy(LINK.into());
        assert_eq!(format!("{order:?}"), "Copy");
    }

    #[test]
    fn a_link_to_another_hub_says_which() {
        let mut start = home(Vec::new());
        start.paste(Field::Link, "https://other.example.org/join#ABCD");
        start.enter();
        assert!(start.order().is_none());
        assert!(read(&start).contains("https://other.example.org") && !read(&start).contains("ABCD"));
        // There it is followed.
        start.act(Act::AnotherHub);
        start.paste(Field::Address, "https://other.example.org/join#ABCD");
        start.enter();
        assert!(matches!(job(&mut start), Job::SignIn { address } if address == "https://other.example.org"));
        start.answer(Answer::SignedIn("https://other.example.org".into(), None));
        assert_eq!(start.page(), Page::New);
        start.answer(Answer::SignedIn(
            "https://other.example.org".into(),
            Some(account(1, "Ben")),
        ));
        assert!(matches!(job(&mut start), Job::Enter(_)));
    }

    #[test]
    fn the_names_of_strangers_stay_in_their_line() {
        let node = format!("\u{202e}evil\n\u{200b}{}", "x".repeat(300));
        let start = home(vec![instance(7, 2, &node)]);
        let page = read(&start);
        assert!(page.contains("on evil") && !page.contains(['\u{202e}', '\u{200b}']));
        assert!(page.lines().all(|l| l.len() < 200));
    }

    #[test]
    fn a_device_that_waits_looks_until_its_code_is_too_old() {
        let mut start = Start::new(None);
        start.turn(Page::New);
        start.paste(Field::Name, "Ben");
        start.act(Act::AskToBeAdded);
        assert!(matches!(job(&mut start), Job::AskToBeAdded { name } if name == "Ben"));
        start.answer(Answer::Code(DeviceCode {
            code: "ABCD-EFGH".into(),
            expires_in: 25,
        }));
        assert!(read(&start).contains("ABCD-EFGH"));
        start.wait(6.0);
        assert!(start.order().is_none());
        start.wait(6.0);
        assert!(matches!(job(&mut start), Job::Look) && !start.busy());
        start.answer(Answer::Looked(None));
        assert_eq!(start.page(), Page::Waiting);
        start.wait(20.0);
        assert!(start.page() == Page::New && read(&start).contains("in time"));
        // The answer to the last look comes too late to change the page.
        start.answer(Answer::Looked(Some(account(1, "Ben"))));
        assert_eq!(start.page(), Page::New);
    }

    #[test]
    fn the_page_of_an_instance_comes_and_goes_with_the_connection() {
        let mut start = home(Vec::new());
        start.turn(Page::Inside);
        (start.inside, start.open, start.unasked) = (Some(instance(7, 2, "node")), true, true);
        start.connected(&Status::Lost("no answer".into()));
        start.wait(10.0);
        assert!(start.shows() && read(&start).contains("Going in"));
        let joined = Status::Joined(civbb_protocol::PlayerId(1));
        start.connected(&joined);
        assert!(!start.shows());
        // A short loss is nobody's business; a long one is told until it is over.
        for (seconds, shown) in [(2.0, false), (2.0, true)] {
            start.connected(&Status::Lost("no answer".into()));
            start.wait(seconds);
            assert_eq!(start.shows(), shown);
        }
        start.connected(&joined);
        assert!(!start.shows());
        // Who opened the page closes it.
        start.open(true);
        start.connected(&joined);
        assert!(start.shows());
        start.escape();
        assert!(!start.shows());
        start.connected(&Status::Ended("join refused: the instance or the node is full".into()));
        assert!(read(&start).contains("You are out of the instance: the instance or the node is full."));
        let orders: Vec<_> = std::iter::from_fn(|| start.order()).collect();
        assert!(matches!(orders[..], [Order::Ask(Job::LookInside(_)), Order::Leave, ..]));
    }

    #[test]
    fn a_long_list_has_pages() {
        let mut start = home((0..12).map(|i| instance(i, 2, &format!("node {i}"))).collect());
        let mut seen = Vec::new();
        for _ in 0..4 {
            let entries = start.items().into_iter().filter(|i| matches!(i, Item::Entry { .. }));
            seen.push((start.first, entries.count()));
            start.act(Act::More);
        }
        assert_eq!(seen, [(0, 5), (5, 5), (10, 2), (0, 5)]);
    }
}
