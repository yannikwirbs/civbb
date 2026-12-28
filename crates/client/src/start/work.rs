//! What the start screen asks the hub, on a thread of its own as every call blocks, one after the other.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use civbb_hub_client::{Account, DeviceCode, Error, Friend, Hub, Instance, Kind, Link, Package, device_key};
use civbb_protocol::message::AvatarId;
use civbb_protocol::{AccountId, InstanceId, hex};

use super::{LIFE, USES, files, rule, upload};
use crate::net::{Connect, ticket};

/// Something to ask the hub.
pub enum Job {
    /// Use the hub at this address: has this device an account there?
    SignIn {
        /// As typed.
        address: String,
    },
    /// Make an account.
    Register {
        /// Its name.
        name: String,
        /// The code that lets one be made.
        invite: String,
    },
    /// A code that adds this device to the account of this name.
    AskToBeAdded {
        /// Its name.
        name: String,
    },
    /// Was this device added?
    Look,
    /// Add the device that shows `code`.
    Add {
        /// As typed.
        code: String,
    },
    /// Which instances are there?
    Instances {
        /// Say nothing if there is no answer.
        quiet: bool,
    },
    /// Open one, and get what it takes to join it.
    Open(Kind),
    /// Follow a link, and get that.
    Enter(Link),
    /// Get it for this one.
    Join(Instance),
    /// Make a link to this one.
    Invite(InstanceId),
    /// Who are the friends, and does the account hide from them?
    Friends,
    /// The list again, saying nothing if there is no answer.
    LookAtFriends,
    /// Ask the one of this name to be friends.
    AskFriend(String),
    /// Accept what this one asked.
    Accept(AccountId),
    /// End the friendship, refuse it, or take the question back.
    Unfriend(AccountId),
    /// Block this one (ADR 0245), and read the friends anew.
    Block(AccountId),
    /// Whom has the account blocked?
    Blocked,
    /// Lift the block of this one, and read the blocked anew.
    Unblock(AccountId),
    /// Hide from the friends, or no more.
    Hide(bool),
    /// Which packages has the account?
    Avatars,
    /// Put the package in this file at the hub. It is done on a thread of its own, beside what follows.
    Upload(PathBuf),
    /// Take this avatar from the account.
    Remove(AvatarId),
    /// Do this in the instance, and read how it is then.
    Rule(InstanceId, Deed),
    /// How is this instance now? Nothing is said if there is no answer.
    LookInside(InstanceId),
}

/// What an owner or a moderator does in an instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    /// Nothing: only read how it is.
    Look,
    /// Lock it, or unlock it.
    Lock(bool),
    /// Have this one leave for a while.
    Kick(AccountId),
    /// Keep this one out.
    Ban(AccountId),
    /// Lift a ban.
    LetBack(AccountId),
    /// Have nobody hear this one.
    Mute(AccountId),
    /// Let this one be heard again.
    Unmute(AccountId),
    /// Make this one a moderator.
    Name(AccountId),
    /// Take that back.
    Unname(AccountId),
}

/// How an instance is, for who has a say there.
pub struct Ruled {
    /// The instance now.
    pub instance: Instance,
    /// Its moderators.
    pub moderators: Vec<Account>,
    /// Who the hub says is in it: only roughly, but also those whom a block keeps from being announced (ADR 0249).
    pub inside: Vec<Account>,
    /// Who is banned.
    pub banned: Vec<Account>,
    /// Who is muted.
    pub muted: Vec<Account>,
    /// The friends, for the owner after [`Deed::Look`].
    pub friends: Option<Vec<Friend>>,
}

/// What it takes to go into an instance.
pub struct Ready {
    /// Which one.
    pub instance: Instance,
    /// Where it is, with a token that counts once, for a minute.
    pub connect: Connect,
    /// For further tokens and the others' avatars.
    pub hub: Arc<Hub>,
}

/// What came of a [`Job`].
pub enum Answer {
    /// The hub's address, and the account that this device has there.
    SignedIn(String, Option<Account>),
    /// What this device has to show.
    Code(DeviceCode),
    /// The account, once this device was added.
    Looked(Option<Account>),
    /// The other device was added.
    Added,
    /// The instances that the account may join.
    Instances(Vec<Instance>),
    /// Join.
    Ready(Box<Ready>),
    /// A new link to this instance.
    Link(InstanceId, Link),
    /// It was not done.
    Failed {
        /// For the player.
        why: String,
        /// The hub knows no account of this device, or no more.
        no_account: bool,
    },
    /// The friends, after a question or a change.
    Friends {
        /// All of them, and the open questions.
        all: Vec<Friend>,
        /// Whether the account hides, if that was asked or set.
        hidden: Option<bool>,
    },
    /// The friends, if the hub said, for [`Job::LookAtFriends`].
    SeenFriends(Option<Vec<Friend>>),
    /// Whom the account has blocked, after a question or a change.
    Blocked(Vec<Account>),
    /// The account's packages.
    Avatars(Vec<Package>),
    /// What came of [`Job::Upload`]: the package at the hub, or why there is none.
    Uploaded(Box<Result<Package, String>>),
    /// The instance, after [`Job::Rule`].
    Ruled(Box<Ruled>),
    /// The instance, if the hub listed it, for [`Job::LookInside`].
    SeenInside(Option<Instance>),
    /// Nothing, and nothing to say about it.
    Nothing,
}

impl From<Error> for Answer {
    fn from(e: Error) -> Answer {
        Answer::Failed {
            why: e.to_string(),
            no_account: e.is("unknown_device"),
        }
    }
}

fn failed(why: String) -> Answer {
    Answer::Failed { why, no_account: false }
}

/// The thread that asks, until this is dropped and its last question answered.
pub struct Worker {
    jobs: Sender<Job>,
    /// In a lock only as a receiver cannot be shared, which a resource has to be.
    answers: Mutex<Receiver<Answer>>,
}

impl Worker {
    /// Starts it; it keeps the device's key and the hub's address in `folder`.
    pub fn new(folder: PathBuf) -> std::io::Result<Worker> {
        let (jobs, asked) = channel();
        let (answered, answers) = channel();
        let work = move || {
            let mut desk = Desk { folder, hub: None };
            for job in asked {
                if let Job::Upload(path) = job {
                    upload::send(desk.hub.clone(), path, answered.clone());
                    continue;
                }
                if answered.send(desk.does(job).unwrap_or_else(|failed| failed)).is_err() {
                    return;
                }
            }
        };
        std::thread::Builder::new().name("civbb-start".into()).spawn(work)?;
        Ok(Worker {
            jobs,
            answers: Mutex::new(answers),
        })
    }

    /// Asks.
    pub fn ask(&self, job: Job) {
        // It ends only with this.
        let _ = self.jobs.send(job);
    }

    /// The next answer, if there is one.
    pub fn answer(&mut self) -> Option<Answer> {
        let answers = self.answers.get_mut().unwrap_or_else(PoisonError::into_inner);
        answers.try_recv().ok()
    }
}

struct Desk {
    folder: PathBuf,
    hub: Option<Arc<Hub>>,
}

impl Desk {
    /// The answer to `job`; what failed is the error.
    fn does(&mut self, job: Job) -> Result<Answer, Answer> {
        if let Job::SignIn { address } = job {
            return self.sign_in(&address);
        }
        let hub = self.hub.clone().ok_or_else(|| failed("which hub?".into()))?;
        match job {
            // Both are done before this.
            Job::SignIn { .. } | Job::Upload(_) => Ok(Answer::Nothing),
            Job::Register { name, invite } => {
                let account = hub.register(&name, &invite).or_else(|e| {
                    let made = matches!(e, Error::Unreachable(_)) || e.is("device_taken");
                    // The answer may have been lost, not the question.
                    let account = made.then(|| hub.account().ok()).flatten();
                    account.ok_or(e)
                })?;
                Ok(Answer::SignedIn(hub.address().into(), Some(account)))
            }
            Job::AskToBeAdded { name } => Ok(Answer::Code(hub.ask_to_be_added(&name)?)),
            // Whatever is wrong, it is asked again in a while.
            Job::Look => Ok(Answer::Looked(hub.account().ok())),
            Job::Add { code } => {
                hub.add_device(&code)?;
                Ok(Answer::Added)
            }
            Job::Instances { quiet } => match hub.instances() {
                Ok(instances) => Ok(Answer::Instances(instances)),
                Err(e) if quiet && !e.is("unknown_device") => Ok(Answer::Nothing),
                Err(e) => Err(e.into()),
            },
            Job::Open(kind) => match hub.open_instance(kind) {
                Ok(instance) => ready(hub, instance),
                Err(e @ Error::Unreachable(_)) => Err(failed(format!(
                    "{e}. If the instance was opened all the same, it is in the list"
                ))),
                Err(e) => Err(e.into()),
            },
            Job::Enter(link) => {
                let instance = hub.enter(&link)?;
                ready(hub, instance)
            }
            Job::Join(instance) => ready(hub, instance),
            Job::Invite(id) => Ok(Answer::Link(id, hub.link(id, USES, LIFE)?)),
            Job::Avatars => Ok(Answer::Avatars(hub.packages()?)),
            Job::Remove(id) => {
                hub.remove(&hex::encode(&id.0))?;
                Ok(Answer::Avatars(hub.packages()?))
            }
            Job::Rule(id, deed) => rule::does(&hub, id, deed),
            Job::LookInside(id) => {
                let all = hub.instances().ok();
                Ok(Answer::SeenInside(
                    all.and_then(|all| all.into_iter().find(|i| i.id == id)),
                ))
            }
            Job::Friends => friends(&hub, Some(hub.hidden()?)),
            Job::LookAtFriends => Ok(Answer::SeenFriends(hub.friends().ok())),
            Job::AskFriend(name) => {
                hub.ask_friend(&name)?;
                friends(&hub, None)
            }
            Job::Accept(id) => {
                hub.accept_friend(id)?;
                friends(&hub, None)
            }
            Job::Unfriend(id) => {
                hub.remove_friend(id)?;
                friends(&hub, None)
            }
            Job::Block(id) => {
                hub.block(id)?;
                friends(&hub, None)
            }
            Job::Blocked => Ok(Answer::Blocked(hub.blocked()?)),
            Job::Unblock(id) => {
                hub.unblock(id)?;
                Ok(Answer::Blocked(hub.blocked()?))
            }
            Job::Hide(hidden) => {
                hub.hide(hidden)?;
                friends(&hub, Some(hidden))
            }
        }
    }

    fn sign_in(&mut self, address: &str) -> Result<Answer, Answer> {
        let key = files::key(&self.folder)
            .and_then(|path| device_key(&path))
            .map_err(failed)?;
        let hub = Hub::new(address, key).map_err(|e| {
            // Without what was typed, which may be a secret in the wrong place.
            let why = e.strip_prefix(&format!("{address:?}: ")).unwrap_or(&e);
            failed(format!("this is not the address of a hub: {why}"))
        })?;
        let account = match hub.account() {
            Ok(account) => Some(account),
            Err(e) if e.is("unknown_device") => None,
            Err(e) => return Err(e.into()),
        };
        files::keep_hub(&self.folder, hub.address());
        let address = hub.address().to_owned();
        self.hub = Some(hub.into());
        Ok(Answer::SignedIn(address, account))
    }
}

fn friends(hub: &Hub, hidden: Option<bool>) -> Result<Answer, Answer> {
    let all = hub.friends()?;
    Ok(Answer::Friends { all, hidden })
}

fn ready(hub: Arc<Hub>, instance: Instance) -> Result<Answer, Answer> {
    let ticket = hub.ticket(instance.id).map_err(|e| Answer::Failed {
        why: ticket::words(&e),
        no_account: e.is("unknown_device"),
    })?;
    let connect = ticket::connect(ticket).map_err(|e| failed(format!("the instance's server is not found: {e}")))?;
    Ok(Answer::Ready(Box::new(Ready { instance, connect, hub })))
}
