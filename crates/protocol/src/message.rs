//! The messages of the protocol, one enum per direction and channel, and their canonical encoding.

use std::fmt;

use crate::VERSION;
use crate::grab::{self, Hold};
use crate::pose::Update;
use crate::script::{self, Owner, Script, State};
use crate::seat::{Identity, SeatKey};
use crate::thing::{self, Hand, Item, Request, Thing, ThingId};
use crate::token::Token;
use crate::wire::{Error, Reader, put_blob, put_u16, put_u32, put_u64, put_varint};

/// Longest client build string in a hello.
pub const MAX_BUILD: usize = 64;
/// Most acknowledgements in one datagram: with its header under QUIC's 1,200-byte minimum datagram size.
pub const MAX_ACKS: usize = 256;
/// Longest Opus frame of a voice datagram: twice what 20 ms take at 32 kbit/s.
pub const MAX_VOICE: usize = 160;

/// Reads a voice datagram's Opus frame.
fn voice_frame(r: &mut Reader<'_>) -> Result<Vec<u8>, Error> {
    match r.blob(MAX_VOICE, "voice frame")? {
        [] => Err(Error::Invalid("voice frame")),
        frame => Ok(frame.to_vec()),
    }
}

/// An instance on a node; the hub names it, or a node's config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstanceId(pub u64);

/// A player within one instance, given by the node at join.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayerId(pub u16);

/// An avatar package: the BLAKE3 hash of its manifest's CBOR bytes, which list every blob by hash (ADR 0141).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AvatarId(pub [u8; 32]);

impl AvatarId {
    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(AvatarId(r.array("avatar")?))
    }
}

/// A message with one canonical encoding: `decode(encode(m)) == m` and `encode(decode(b)) == b`.
pub trait Message: Sized {
    /// Appends the message. Panics if a field is over its bound (a bug in the sender, not untrusted input).
    fn write(&self, out: &mut Vec<u8>);
    /// Reads one message from `r`.
    fn read(r: &mut Reader<'_>) -> Result<Self, Error>;

    /// The message's bytes.
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.write(&mut out);
        out
    }

    /// The message in `buf`, which must hold nothing else.
    fn decode(buf: &[u8]) -> Result<Self, Error> {
        let mut r = Reader::new(buf);
        let m = Self::read(&mut r)?;
        r.finish()?;
        Ok(m)
    }
}

/// Why the node turns a client away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The client's version is outside the node's range. Its bytes, like the hello's, are the same in every version.
    Version {
        /// Oldest version the node speaks.
        oldest: u16,
        /// Newest version the node speaks.
        newest: u16,
    },
    /// No such instance on this node.
    NoInstance,
    /// The instance or the node is at capacity.
    Full,
    /// The node's or the hub's rules refuse the client.
    Denied,
    /// The client broke the protocol (undecodable or out-of-order message).
    Protocol,
    /// The instance was closed.
    Closed,
    /// The node lets in only who has a join token of its hub, and there was none or it doesn't count: expired, used, altered or
    /// for another node. A new one may do.
    Token,
    /// The same account joined the instance again, from another client: that one has the player now.
    Elsewhere,
}

/// What a player is told.
impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Refusal::Version { oldest, .. } if oldest > VERSION => write!(
                f,
                "please update CIVBB: this version (protocol {VERSION}) is too old for the node (protocol {oldest})"
            ),
            Refusal::Version { newest, .. } => write!(
                f,
                "the node's CIVBB (protocol {newest}) is older than this one (protocol {VERSION}): its host has to update"
            ),
            Refusal::NoInstance => f.write_str("the node has no such instance"),
            Refusal::Full => f.write_str("the instance or the node is full"),
            Refusal::Denied => f.write_str("the node does not let this client in"),
            Refusal::Protocol => f.write_str("the node did not understand this client"),
            Refusal::Closed => f.write_str("the instance was closed"),
            Refusal::Token => f.write_str("the node wants a new join token from its hub"),
            Refusal::Elsewhere => f.write_str("you joined this instance from somewhere else"),
        }
    }
}

impl Refusal {
    fn write(&self, out: &mut Vec<u8>) {
        match *self {
            Refusal::Version { oldest, newest } => {
                out.push(1);
                put_u16(out, oldest);
                put_u16(out, newest);
            }
            Refusal::NoInstance => out.push(2),
            Refusal::Full => out.push(3),
            Refusal::Denied => out.push(4),
            Refusal::Protocol => out.push(5),
            Refusal::Closed => out.push(6),
            Refusal::Token => out.push(7),
            Refusal::Elsewhere => out.push(8),
        }
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(match r.u8("refusal")? {
            1 => Refusal::Version {
                oldest: r.u16("refusal oldest")?,
                newest: r.u16("refusal newest")?,
            },
            2 => Refusal::NoInstance,
            3 => Refusal::Full,
            4 => Refusal::Denied,
            5 => Refusal::Protocol,
            6 => Refusal::Closed,
            7 => Refusal::Token,
            8 => Refusal::Elsewhere,
            tag => return Err(Error::UnknownTag { what: "refusal", tag }),
        })
    }
}

/// Client to node, on the reliable control stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientControl {
    /// First message of a connection. **Its bytes never change, in no version**: tag 1, version, build, and nothing after
    /// them, in a frame on the first stream; nor do those of the answer to a wrong version, [`Refusal::Version`]. A node can
    /// then tell a client of any other version that it is one (ADR 0181). What a newer hello needs goes into a new message
    /// after the welcome.
    Hello {
        /// The protocol version the client speaks.
        version: u16,
        /// The client's build, for logs.
        build: String,
    },
    /// Join an instance on this node, or come back to one after a lost connection: whose key a player there has gets that
    /// player (ADR 0213). A node of a hub lets in only the latter.
    Join {
        /// The instance.
        instance: InstanceId,
        /// The client's own.
        key: SeatKey,
    },
    /// Leave the instance; the connection may close after.
    Leave,
    /// The avatar the player wears from now on; sent after the join and on every change.
    Avatar {
        /// The avatar.
        avatar: AvatarId,
    },
    /// Asks for the node's clock, after the hello (ADR 0148).
    Ping {
        /// The client's own clock, echoed in the pong.
        time: u64,
    },
    /// Join the instance that a hub's token names (ADR 0204), as the player the account has there already, if it has one.
    Enter {
        /// The token, which counts once.
        token: Token,
        /// The client's own, with which it comes back by [`ClientControl::Join`].
        key: SeatKey,
    },
    /// Asks for something to be done with the things in the instance (ADR 0217), after the join.
    Thing {
        /// What.
        request: Request,
    },
    /// What a hand does with an avatar's bones (ADR 0266), after the join.
    Grab {
        /// What.
        request: grab::Request,
    },
    /// The client's world runs this script module, by the BLAKE3 hash of its bytes (ADR 0298), after the join. The answer is
    /// [`ServerControl::World`]. [`script::UNSHARED_MODULE`](crate::script::UNSHARED_MODULE) stands for a module that
    /// shares nothing.
    World {
        /// The hash.
        module: [u8; 32],
    },
    /// What a world's scripts want of the others' (ADR 0298), once the client shares the world.
    Script {
        /// What.
        request: script::Request,
    },
}

impl Message for ClientControl {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            ClientControl::Hello { version, build } => {
                out.push(1);
                put_u16(out, *version);
                put_blob(out, build.as_bytes(), MAX_BUILD, "build");
            }
            ClientControl::Join { instance, key } => {
                out.push(2);
                put_u64(out, instance.0);
                out.extend_from_slice(&key.0);
            }
            ClientControl::Leave => out.push(3),
            ClientControl::Avatar { avatar } => {
                out.push(4);
                out.extend_from_slice(&avatar.0);
            }
            ClientControl::Ping { time } => {
                out.push(5);
                put_u64(out, *time);
            }
            ClientControl::Enter { token, key } => {
                out.push(6);
                out.extend_from_slice(&token.0);
                out.extend_from_slice(&key.0);
            }
            ClientControl::Thing { request } => {
                out.push(7);
                request.write(out);
            }
            ClientControl::Grab { request } => {
                out.push(8);
                request.write(out);
            }
            ClientControl::World { module } => {
                out.push(9);
                out.extend_from_slice(module);
            }
            ClientControl::Script { request } => {
                out.push(10);
                request.write(out);
            }
        }
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(match r.u8("client control")? {
            1 => ClientControl::Hello {
                version: r.u16("version")?,
                build: r.str(MAX_BUILD, "build")?.to_owned(),
            },
            2 => ClientControl::Join {
                instance: InstanceId(r.u64("instance")?),
                key: SeatKey(r.array("seat key")?),
            },
            3 => ClientControl::Leave,
            4 => ClientControl::Avatar {
                avatar: AvatarId::read(r)?,
            },
            5 => ClientControl::Ping {
                time: r.u64("ping time")?,
            },
            6 => ClientControl::Enter {
                token: Token(r.array("token")?),
                key: SeatKey(r.array("seat key")?),
            },
            7 => ClientControl::Thing {
                request: Request::read(r)?,
            },
            8 => ClientControl::Grab {
                request: grab::Request::read(r)?,
            },
            9 => ClientControl::World {
                module: r.array("module")?,
            },
            10 => ClientControl::Script {
                request: script::Request::read(r)?,
            },
            tag => {
                return Err(Error::UnknownTag {
                    what: "client control",
                    tag,
                });
            }
        })
    }
}

/// Node to client, on the reliable control stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerControl {
    /// The hello is accepted in this version.
    Welcome {
        /// The version both sides speak from now on.
        version: u16,
    },
    /// The client is in the instance; the join snapshot follows: `PlayerJoined` for everyone already there, then `Items` and
    /// `Things`. What the client knew of players and things before is void.
    Joined {
        /// The instance.
        instance: InstanceId,
        /// The client's own player: the one it had, if that is still there (ADR 0213).
        you: PlayerId,
    },
    /// Another player is in the instance.
    PlayerJoined {
        /// The player.
        player: PlayerId,
        /// Who it is, whatever its number.
        who: Identity,
        /// The avatar it wears, once it named one.
        avatar: Option<AvatarId>,
        /// In the join snapshot, its newest pose as a full update of the relay to this client, with the server time
        /// it was sampled at (as in [`ServerDatagram::Pose`]); else `None`.
        pose: Option<(u32, Box<Update>)>,
    },
    /// A player wears another avatar.
    Avatar {
        /// The player.
        player: PlayerId,
        /// The avatar.
        avatar: AvatarId,
    },
    /// A player left the instance.
    PlayerLeft {
        /// The player.
        player: PlayerId,
    },
    /// The hello or join is refused; the node closes the connection after a version or protocol refusal.
    Refused {
        /// Why.
        reason: Refusal,
    },
    /// Answers a ping (ADR 0148).
    Pong {
        /// The ping's time, echoed.
        time: u64,
        /// The node's clock when it answered: microseconds since it started.
        server: u64,
    },
    /// What may be spawned here (ADR 0217), once after a join; not sent by a node that offers nothing.
    Items {
        /// Whether this client is the host, who may clear all things.
        host: bool,
        /// The items, at most [`thing::MAX_ITEMS`].
        items: Vec<Item>,
    },
    /// The state of these things, new ones included; the others are as they were. Whoever a thing names is in the instance.
    Things {
        /// The things, at most [`thing::MAX_THINGS`].
        things: Vec<Thing>,
    },
    /// These things are no more.
    ThingsGone {
        /// Their numbers, at most [`thing::MAX_THINGS`].
        things: Vec<ThingId>,
    },
    /// Whether the client's own voice is passed on to nobody, as the hub has it (ADR 0233); every change after a join, and right after
    /// [`ServerControl::Joined`] if so: until told otherwise it is not.
    Muted {
        /// It is.
        muted: bool,
    },
    /// All there is about dressing between the client and `who` (ADR 0244), from the client's side. Sent when it changes, and after
    /// a join for every player with whom something is.
    Dressing {
        /// The other player.
        who: PlayerId,
        /// `who` asks to dress the client, which has not answered.
        asks: bool,
        /// `who` lets the client dress it.
        lets: bool,
        /// The client lets `who` dress it.
        may: bool,
    },
    /// A hand holds a bone of an avatar (ADR 0266), and nothing it held before. The receiver's own hands are told too. In the join
    /// snapshot, after the players, one for every hand that does.
    Grabbed {
        /// Whose hand.
        by: PlayerId,
        /// Which.
        hand: Hand,
        /// What it holds.
        hold: Hold,
    },
    /// A hand holds no bone any more, or was refused the one it asked for.
    LetGo {
        /// Whose hand.
        by: PlayerId,
        /// Which.
        hand: Hand,
        /// The chain stays in the shape it has, where its avatar allows that.
        pose: bool,
    },
    /// Whether the client shares the world of its scripts with others here, and who is master: the answer to
    /// [`ClientControl::World`], after all owners and before the states, and again when the master changes (ADR 0298).
    World {
        /// False: those here run other scripts, and the client's run alone.
        shared: bool,
        /// Who owns what nobody took, or [`script::SOMEBODY`]; means nothing if not `shared`.
        master: PlayerId,
    },
    /// Whose these objects are now, whoever changed it.
    Owners {
        /// At most [`script::MAX_OWNERS`].
        owners: Vec<Owner>,
    },
    /// The newest states of these scripts.
    States {
        /// At most [`script::MAX_STATES`] and [`script::MAX_STATES_BYTES`].
        states: Vec<State>,
    },
    /// Somebody called a script's method.
    Called {
        /// Whose.
        of: Script,
        /// The method, at most [`script::MAX_NAME`] bytes.
        name: String,
    },
}

impl Message for ServerControl {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            ServerControl::Welcome { version } => {
                out.push(1);
                put_u16(out, *version);
            }
            ServerControl::Joined { instance, you } => {
                out.push(2);
                put_u64(out, instance.0);
                put_u16(out, you.0);
            }
            ServerControl::PlayerJoined {
                player,
                who,
                avatar,
                pose,
            } => {
                out.push(3);
                put_u16(out, player.0);
                out.extend_from_slice(&who.0);
                out.push(u8::from(avatar.is_some()) | u8::from(pose.is_some()) << 1);
                if let Some(avatar) = avatar {
                    out.extend_from_slice(&avatar.0);
                }
                if let Some((time, pose)) = pose {
                    put_u32(out, *time);
                    pose.write(out);
                }
            }
            ServerControl::PlayerLeft { player } => {
                out.push(4);
                put_u16(out, player.0);
            }
            ServerControl::Refused { reason } => {
                out.push(5);
                reason.write(out);
            }
            ServerControl::Avatar { player, avatar } => {
                out.push(6);
                put_u16(out, player.0);
                out.extend_from_slice(&avatar.0);
            }
            ServerControl::Pong { time, server } => {
                out.push(7);
                put_u64(out, *time);
                put_u64(out, *server);
            }
            ServerControl::Items { host, items } => {
                out.push(8);
                thing::write_items(out, *host, items);
            }
            ServerControl::Things { things } => {
                out.push(9);
                thing::write_things(out, things);
            }
            ServerControl::ThingsGone { things } => {
                out.push(10);
                thing::write_ids(out, things);
            }
            ServerControl::Muted { muted } => {
                out.push(11);
                out.push(u8::from(*muted));
            }
            ServerControl::Dressing { who, asks, lets, may } => {
                out.push(12);
                put_u16(out, who.0);
                out.extend([*asks, *lets, *may].map(u8::from));
            }
            ServerControl::Grabbed { by, hand, hold } => {
                out.push(13);
                put_u16(out, by.0);
                hand.write(out);
                hold.write(out);
            }
            ServerControl::LetGo { by, hand, pose } => {
                out.push(14);
                put_u16(out, by.0);
                hand.write(out);
                out.push(u8::from(*pose));
            }
            ServerControl::World { shared, master } => {
                out.push(15);
                out.push(u8::from(*shared));
                put_u16(out, master.0);
            }
            ServerControl::Owners { owners } => {
                out.push(16);
                script::write_owners(out, owners);
            }
            ServerControl::States { states } => {
                out.push(17);
                script::write_states(out, states);
            }
            ServerControl::Called { of, name } => {
                out.push(18);
                of.write(out);
                put_blob(out, name.as_bytes(), script::MAX_NAME, "call");
            }
        }
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(match r.u8("server control")? {
            1 => ServerControl::Welcome {
                version: r.u16("version")?,
            },
            2 => ServerControl::Joined {
                instance: InstanceId(r.u64("instance")?),
                you: PlayerId(r.u16("player")?),
            },
            3 => {
                let player = PlayerId(r.u16("player")?);
                let who = Identity(r.array("identity")?);
                let has = r.u8("player joined flags")?;
                if has > 3 {
                    return Err(Error::Invalid("player joined flags"));
                }
                ServerControl::PlayerJoined {
                    player,
                    who,
                    avatar: if has & 1 != 0 { Some(AvatarId::read(r)?) } else { None },
                    pose: if has & 2 != 0 {
                        Some((r.u32("pose time")?, Box::new(Update::read(r)?)))
                    } else {
                        None
                    },
                }
            }
            4 => ServerControl::PlayerLeft {
                player: PlayerId(r.u16("player")?),
            },
            5 => ServerControl::Refused {
                reason: Refusal::read(r)?,
            },
            6 => ServerControl::Avatar {
                player: PlayerId(r.u16("player")?),
                avatar: AvatarId::read(r)?,
            },
            7 => ServerControl::Pong {
                time: r.u64("pong time")?,
                server: r.u64("pong server")?,
            },
            8 => {
                let (host, items) = thing::read_items(r)?;
                ServerControl::Items { host, items }
            }
            9 => ServerControl::Things {
                things: thing::read_things(r)?,
            },
            10 => ServerControl::ThingsGone {
                things: thing::read_ids(r)?,
            },
            11 => ServerControl::Muted {
                muted: thing::flag(r, "muted")?,
            },
            12 => ServerControl::Dressing {
                who: PlayerId(r.u16("player")?),
                asks: thing::flag(r, "asks")?,
                lets: thing::flag(r, "lets")?,
                may: thing::flag(r, "may")?,
            },
            13 => ServerControl::Grabbed {
                by: PlayerId(r.u16("player")?),
                hand: Hand::read(r)?,
                hold: Hold::read(r)?,
            },
            14 => ServerControl::LetGo {
                by: PlayerId(r.u16("player")?),
                hand: Hand::read(r)?,
                pose: thing::flag(r, "pose")?,
            },
            15 => ServerControl::World {
                shared: thing::flag(r, "shared")?,
                master: PlayerId(r.u16("player")?),
            },
            16 => ServerControl::Owners {
                owners: script::read_owners(r)?,
            },
            17 => ServerControl::States {
                states: script::read_states(r)?,
            },
            18 => ServerControl::Called {
                of: Script::read(r)?,
                name: r.str(script::MAX_NAME, "call")?.to_owned(),
            },
            tag => {
                return Err(Error::UnknownTag {
                    what: "server control",
                    tag,
                });
            }
        })
    }
}

/// Client to node, one per unreliable datagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientDatagram {
    /// The player's pose; the node knows whose from the connection.
    Pose {
        /// When it was sampled: the client's estimate of the server clock, in microseconds, its low 32 bits.
        time: u32,
        /// The update, against a state the node acknowledged.
        update: Box<Update>,
    },
    /// The relayed pose updates this client applied, newest per player.
    Ack {
        /// Player and update sequence number, at most [`MAX_ACKS`].
        acks: Vec<(PlayerId, u16)>,
    },
    /// 20 ms of the player's voice (ADR 0159); nothing is sent while it is silent.
    Voice {
        /// Counts the frames sent, wrapping: a gap is a loss.
        seq: u16,
        /// When its first sample was recorded, as in a pose.
        time: u32,
        /// The Opus frame, 1 to [`MAX_VOICE`] bytes.
        frame: Vec<u8>,
    },
}

impl Message for ClientDatagram {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            ClientDatagram::Pose { time, update } => {
                out.push(1);
                put_u32(out, *time);
                update.write(out);
            }
            ClientDatagram::Ack { acks } => {
                assert!(acks.len() <= MAX_ACKS, "{} acks over the limit {MAX_ACKS}", acks.len());
                out.push(2);
                put_varint(out, acks.len() as u32);
                for (player, seq) in acks {
                    put_u16(out, player.0);
                    put_u16(out, *seq);
                }
            }
            ClientDatagram::Voice { seq, time, frame } => {
                out.push(3);
                put_u16(out, *seq);
                put_u32(out, *time);
                put_blob(out, frame, MAX_VOICE, "voice frame");
            }
        }
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(match r.u8("client datagram")? {
            1 => ClientDatagram::Pose {
                time: r.u32("pose time")?,
                update: Box::new(Update::read(r)?),
            },
            2 => {
                let n = r.len(MAX_ACKS, "acks")?;
                let mut acks = Vec::with_capacity(n);
                for _ in 0..n {
                    acks.push((PlayerId(r.u16("ack player")?), r.u16("ack seq")?));
                }
                ClientDatagram::Ack { acks }
            }
            3 => ClientDatagram::Voice {
                seq: r.u16("voice seq")?,
                time: r.u32("voice time")?,
                frame: voice_frame(r)?,
            },
            tag => {
                return Err(Error::UnknownTag {
                    what: "client datagram",
                    tag,
                });
            }
        })
    }
}

/// Node to client, one per unreliable datagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerDatagram {
    /// Another player's pose, against a state this client acknowledged for that player.
    Pose {
        /// Whose.
        player: PlayerId,
        /// When the sender sampled it, as it said: server microseconds, the low 32 bits.
        time: u32,
        /// The update.
        update: Box<Update>,
    },
    /// The node applied the client's own pose update `seq`.
    Ack {
        /// The update's sequence number.
        seq: u16,
    },
    /// 20 ms of another player's voice, as it sent them.
    Voice {
        /// Whose.
        player: PlayerId,
        /// The speaker's frame count.
        seq: u16,
        /// When its first sample was recorded, as in a pose.
        time: u32,
        /// The Opus frame, 1 to [`MAX_VOICE`] bytes.
        frame: Vec<u8>,
    },
}

impl Message for ServerDatagram {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            ServerDatagram::Pose { player, time, update } => {
                out.push(1);
                put_u16(out, player.0);
                put_u32(out, *time);
                update.write(out);
            }
            ServerDatagram::Ack { seq } => {
                out.push(2);
                put_u16(out, *seq);
            }
            ServerDatagram::Voice {
                player,
                seq,
                time,
                frame,
            } => {
                out.push(3);
                put_u16(out, player.0);
                put_u16(out, *seq);
                put_u32(out, *time);
                put_blob(out, frame, MAX_VOICE, "voice frame");
            }
        }
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(match r.u8("server datagram")? {
            1 => ServerDatagram::Pose {
                player: PlayerId(r.u16("player")?),
                time: r.u32("pose time")?,
                update: Box::new(Update::read(r)?),
            },
            2 => ServerDatagram::Ack { seq: r.u16("ack seq")? },
            3 => ServerDatagram::Voice {
                player: PlayerId(r.u16("player")?),
                seq: r.u16("voice seq")?,
                time: r.u32("voice time")?,
                frame: voice_frame(r)?,
            },
            tag => {
                return Err(Error::UnknownTag {
                    what: "server datagram",
                    tag,
                });
            }
        })
    }
}
