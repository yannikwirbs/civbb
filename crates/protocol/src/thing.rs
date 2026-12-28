//! The toy box on the wire (ADRs 0217, 0225): the items a node offers, the things people made of them, and what a client asks for.

use crate::message::PlayerId;
use crate::pose::{Goal, Point};
use crate::wire::{Error, Reader, put_blob, put_u16, put_u32, put_varint};

/// Most items a node offers.
pub const MAX_ITEMS: usize = 64;
/// Longest name of an item, in bytes of UTF-8.
pub const MAX_ITEM_NAME: usize = 64;
/// Most things in one instance.
pub const MAX_THINGS: usize = 64;

/// Something a node offers to spawn. Requests and things name it by its place in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Its package: the BLAKE3 hash of the manifest's CBOR bytes, like an [`AvatarId`](crate::AvatarId).
    pub package: [u8; 32],
    /// What the host calls it, at most [`MAX_ITEM_NAME`] bytes: to be shown, not trusted.
    pub name: String,
}

/// A spawned item within one instance, numbered by the node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ThingId(pub u16);

/// Where something lies in the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The position of its origin, in [`ROOT_STEP`](crate::pose::ROOT_STEP)s
    /// ([`Pose::root_from_metres`](crate::pose::Pose::root_from_metres)).
    pub pos: [i32; 3],
    /// Its rotation, see [`rotation`](crate::pose::rotation).
    pub rot: u32,
}

/// Which of a player's hands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hand {
    /// The left one.
    Left,
    /// The right one.
    Right,
}

impl Hand {
    pub(crate) fn write(self, out: &mut Vec<u8>) {
        out.push((self == Hand::Right).into());
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(if flag(r, "hand")? { Hand::Right } else { Hand::Left })
    }
}

/// How a hand holds a thing.
///
/// The offset is where the thing's origin is in the frame of the **wrist**: the origin at the hand bone, the axes those of
/// OpenXR's hand joints (ADR 0144): -Z from the wrist to the fingers, +Y out of the back of the hand, +X to the right as seen from the
/// back of the hand with the fingers pointing away. They are the same for both hands (not mirrored) and for every rig: the hand
/// bone's rest rotation in these axes turns a shown bone back into the frame. Lengths are metres in the world, whatever the size
/// of the avatar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grip {
    /// The hand.
    pub hand: Hand,
    /// Position and rotation of the thing in the wrist's frame.
    pub offset: Goal,
}

/// Where on a body a thing is worn (ADR 0225).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    /// On top of the head.
    Head,
    /// Before the face.
    Face,
    /// On the back.
    Back,
    /// On the left hand.
    LeftHand,
    /// On the right hand.
    RightHand,
    /// Around the hips.
    Hips,
}

impl Part {
    /// All of them, by their numbers on the wire from 1.
    pub const ALL: [Part; 6] = [
        Part::Head,
        Part::Face,
        Part::Back,
        Part::LeftHand,
        Part::RightHand,
        Part::Hips,
    ];
}

/// How far a wearer moved a thing from where its item belongs on the part: a little, whatever the numbers are, and in proportion to
/// the part, so that it means the same on every avatar. 0 leaves it as it is made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Adjust {
    /// To the wearer's left, up and to the front (on a hand: up is out of its back, the front to the fingers), in 128ths of
    /// [`Adjust::SHIFT`].
    pub shift: [i8; 3],
    /// The turn about the part's point as a rotation vector along those three axes, in 128ths of [`Adjust::TURN`].
    pub turn: [i8; 3],
    /// Larger or smaller: 128 would be twice as large, -128 is half.
    pub size: i8,
}

impl Adjust {
    /// The furthest that it moves along one axis, in widths of the part.
    pub const SHIFT: f32 = 0.5;
    /// The largest turn about one axis, in radians.
    pub const TURN: f32 = std::f32::consts::FRAC_PI_4;
}

/// Where a thing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// Nobody has it.
    Lying(Place),
    /// It moves with somebody's hand.
    Held {
        /// Whose.
        by: PlayerId,
        /// How.
        grip: Grip,
        /// Who reaches for it and gets it when it is let go.
        waits: Option<PlayerId>,
    },
    /// It moves with a part of somebody's body, who alone put it there and can take it off.
    Worn {
        /// Whose.
        by: PlayerId,
        /// Where.
        part: Part,
        /// How.
        adjust: Adjust,
    },
}

/// The whole state of a spawned item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thing {
    /// Its number.
    pub id: ThingId,
    /// Which of the node's items.
    pub item: u8,
    /// Whose it is: who spawned it, or who held or wore it when that player left.
    pub owner: PlayerId,
    /// Where it is.
    pub spot: Spot,
}

/// What a client asks the node to do with things. What came of it is in the node's messages; one that is refused changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Make a thing.
    Spawn {
        /// Of which of the node's items.
        item: u8,
        /// Where it lies.
        place: Place,
    },
    /// Take a thing that lies or that one wears, wait for one that another holds, or hold one's own another way.
    Take {
        /// Which.
        thing: ThingId,
        /// With which hand and how.
        grip: Grip,
    },
    /// Let go of a thing: it goes to who waits for it, else to `place`, as one that is worn does. From who waits, it ends the
    /// waiting.
    PutDown {
        /// Which.
        thing: ThingId,
        /// Where it comes to lie.
        place: Place,
    },
    /// Remove a thing that one owns, holds or wears.
    PutAway {
        /// Which.
        thing: ThingId,
    },
    /// Remove every thing: only for the host.
    Clear,
    /// Put on a thing that one holds, or wear one's own on another part or another way.
    Wear {
        /// Which.
        thing: ThingId,
        /// Where.
        part: Part,
        /// How.
        adjust: Adjust,
    },
    /// Ask another player's leave to put things on it (ADR 0244).
    AskToDress {
        /// Whom.
        who: PlayerId,
    },
    /// Let another player put things on the sender, or no more; also the answer to its question.
    MayDress {
        /// Whom.
        who: PlayerId,
        /// Whether it may.
        may: bool,
    },
    /// Put what the sender holds onto another player who lets it, sitting as the item does.
    Dress {
        /// Which.
        thing: ThingId,
        /// Onto whom.
        who: PlayerId,
        /// Where.
        part: Part,
    },
}

/// Reads a yes or no.
pub(crate) fn flag(r: &mut Reader<'_>, what: &'static str) -> Result<bool, Error> {
    match r.u8(what)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Error::Invalid(what)),
    }
}

/// Appends a list of at most `max`. Panics over it: the sender built a message no receiver accepts.
pub(crate) fn write_list<T>(out: &mut Vec<u8>, list: &[T], max: usize, what: &str, write: impl Fn(&T, &mut Vec<u8>)) {
    assert!(list.len() <= max, "{what}: {} over the limit {max}", list.len());
    put_varint(out, list.len() as u32);
    for one in list {
        write(one, out);
    }
}

/// Reads a list of at most `max`.
pub(crate) fn read_list<T>(
    r: &mut Reader<'_>,
    max: usize,
    what: &'static str,
    read: impl Fn(&mut Reader<'_>) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    let n = r.len(max, what)?;
    let mut list = Vec::with_capacity(n);
    for _ in 0..n {
        list.push(read(r)?);
    }
    Ok(list)
}

/// Appends whether the client is the host, and the items.
pub(crate) fn write_items(out: &mut Vec<u8>, host: bool, items: &[Item]) {
    out.push(host.into());
    write_list(out, items, MAX_ITEMS, "items", |item, out| {
        out.extend_from_slice(&item.package);
        put_blob(out, item.name.as_bytes(), MAX_ITEM_NAME, "item name");
    });
}

/// Reads what [`write_items`] wrote.
pub(crate) fn read_items(r: &mut Reader<'_>) -> Result<(bool, Vec<Item>), Error> {
    let host = flag(r, "host")?;
    let items = read_list(r, MAX_ITEMS, "items", |r| {
        Ok(Item {
            package: r.array("item package")?,
            name: r.str(MAX_ITEM_NAME, "item name")?.to_owned(),
        })
    })?;
    Ok((host, items))
}

/// Appends the states of things.
pub(crate) fn write_things(out: &mut Vec<u8>, things: &[Thing]) {
    write_list(out, things, MAX_THINGS, "things", Thing::write);
}

/// Reads what [`write_things`] wrote.
pub(crate) fn read_things(r: &mut Reader<'_>) -> Result<Vec<Thing>, Error> {
    read_list(r, MAX_THINGS, "things", Thing::read)
}

/// Appends the numbers of things.
pub(crate) fn write_ids(out: &mut Vec<u8>, things: &[ThingId]) {
    write_list(out, things, MAX_THINGS, "things", |id, out| put_u16(out, id.0));
}

/// Reads what [`write_ids`] wrote.
pub(crate) fn read_ids(r: &mut Reader<'_>) -> Result<Vec<ThingId>, Error> {
    read_list(r, MAX_THINGS, "things", ThingId::read)
}

impl ThingId {
    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(ThingId(r.u16("thing")?))
    }
}

impl Place {
    fn write(&self, out: &mut Vec<u8>) {
        for v in self.pos {
            out.extend_from_slice(&v.to_le_bytes());
        }
        put_u32(out, self.rot);
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        let mut pos = [0; 3];
        for v in &mut pos {
            *v = i32::from_le_bytes(r.array("place")?);
        }
        let rot = r.u32("place rotation")?;
        Ok(Place { pos, rot })
    }
}

impl Grip {
    fn write(&self, out: &mut Vec<u8>) {
        self.hand.write(out);
        for v in self.offset.pos.0 {
            out.extend_from_slice(&v.to_le_bytes());
        }
        put_u32(out, self.offset.rot);
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        let hand = Hand::read(r)?;
        let mut pos = [0; 3];
        for v in &mut pos {
            *v = i16::from_le_bytes(r.array("grip")?);
        }
        let offset = Goal {
            pos: Point(pos),
            rot: r.u32("grip rotation")?,
        };
        Ok(Grip { hand, offset })
    }
}

impl Part {
    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        let tag = r.u8("part")?;
        let part = usize::from(tag).checked_sub(1).and_then(|i| Part::ALL.get(i));
        part.copied().ok_or(Error::UnknownTag { what: "part", tag })
    }
}

/// Appends where a thing is worn and how.
fn write_worn(out: &mut Vec<u8>, part: Part, adjust: Adjust) {
    let Adjust {
        shift: [sx, sy, sz],
        turn: [tx, ty, tz],
        size,
    } = adjust;
    out.push(part as u8 + 1);
    out.extend([sx, sy, sz, tx, ty, tz, size].map(i8::cast_unsigned));
}

/// Reads what [`write_worn`] wrote.
fn read_worn(r: &mut Reader<'_>) -> Result<(Part, Adjust), Error> {
    let part = Part::read(r)?;
    let [sx, sy, sz, tx, ty, tz, size] = r.array::<7>("adjust")?.map(u8::cast_signed);
    let adjust = Adjust {
        shift: [sx, sy, sz],
        turn: [tx, ty, tz],
        size,
    };
    Ok((part, adjust))
}

impl Thing {
    fn write(&self, out: &mut Vec<u8>) {
        put_u16(out, self.id.0);
        out.push(self.item);
        put_u16(out, self.owner.0);
        match &self.spot {
            Spot::Lying(place) => {
                out.push(1);
                place.write(out);
            }
            Spot::Held { by, grip, waits } => {
                out.push(2);
                put_u16(out, by.0);
                grip.write(out);
                out.push(waits.is_some().into());
                if let Some(who) = waits {
                    put_u16(out, who.0);
                }
            }
            Spot::Worn { by, part, adjust } => {
                out.push(3);
                put_u16(out, by.0);
                write_worn(out, *part, *adjust);
            }
        }
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(Thing {
            id: ThingId::read(r)?,
            item: r.u8("item")?,
            owner: PlayerId(r.u16("owner")?),
            spot: match r.u8("spot")? {
                1 => Spot::Lying(Place::read(r)?),
                2 => Spot::Held {
                    by: PlayerId(r.u16("holder")?),
                    grip: Grip::read(r)?,
                    waits: match flag(r, "waits")? {
                        true => Some(PlayerId(r.u16("who waits")?)),
                        false => None,
                    },
                },
                3 => {
                    let by = PlayerId(r.u16("wearer")?);
                    let (part, adjust) = read_worn(r)?;
                    Spot::Worn { by, part, adjust }
                }
                tag => return Err(Error::UnknownTag { what: "spot", tag }),
            },
        })
    }
}

impl Request {
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        match self {
            Request::Spawn { item, place } => {
                out.extend([1, *item]);
                place.write(out);
            }
            Request::Take { thing, grip } => {
                out.push(2);
                put_u16(out, thing.0);
                grip.write(out);
            }
            Request::PutDown { thing, place } => {
                out.push(3);
                put_u16(out, thing.0);
                place.write(out);
            }
            Request::PutAway { thing } => {
                out.push(4);
                put_u16(out, thing.0);
            }
            Request::Clear => out.push(5),
            Request::Wear { thing, part, adjust } => {
                out.push(6);
                put_u16(out, thing.0);
                write_worn(out, *part, *adjust);
            }
            Request::AskToDress { who } => {
                out.push(7);
                put_u16(out, who.0);
            }
            Request::MayDress { who, may } => {
                out.push(8);
                put_u16(out, who.0);
                out.push(u8::from(*may));
            }
            Request::Dress { thing, who, part } => {
                out.push(9);
                put_u16(out, thing.0);
                put_u16(out, who.0);
                out.push(*part as u8 + 1);
            }
        }
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(match r.u8("request")? {
            1 => Request::Spawn {
                item: r.u8("item")?,
                place: Place::read(r)?,
            },
            2 => Request::Take {
                thing: ThingId::read(r)?,
                grip: Grip::read(r)?,
            },
            3 => Request::PutDown {
                thing: ThingId::read(r)?,
                place: Place::read(r)?,
            },
            4 => Request::PutAway {
                thing: ThingId::read(r)?,
            },
            5 => Request::Clear,
            6 => {
                let thing = ThingId::read(r)?;
                let (part, adjust) = read_worn(r)?;
                Request::Wear { thing, part, adjust }
            }
            7 => Request::AskToDress {
                who: PlayerId(r.u16("player")?),
            },
            8 => Request::MayDress {
                who: PlayerId(r.u16("player")?),
                may: flag(r, "may")?,
            },
            9 => Request::Dress {
                thing: ThingId::read(r)?,
                who: PlayerId(r.u16("player")?),
                part: Part::read(r)?,
            },
            tag => return Err(Error::UnknownTag { what: "request", tag }),
        })
    }
}
