//! What goes both ways between the network thread and the node, from the join to the end of the connection.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use civbb_protocol::message::MAX_ACKS;
use civbb_protocol::pose;
use civbb_protocol::{ClientControl, ClientDatagram, Message, PlayerId, ServerControl, ServerDatagram, frame};
use tokio::sync::mpsc;

use super::{ACKS, CLOCK, Control, End, Event, Far, Heard, PING, PLAYERS, THINGS};
use crate::net::clock::{self, Clock, Estimator};

/// Relays poses, voices and what the node announces both ways, from the join until the connection ends or, `Ok`, the [`Link`]
/// is dropped.
pub(super) async fn relay(
    far: &mut Far,
    conn: &quinn::Connection,
    send: &mut quinn::SendStream,
    control: &mut Control,
    mut estimator: Estimator,
) -> Result<(), End> {
    let Far {
        poses,
        requests,
        avatar,
        module,
        events,
        spoken,
        heard,
        clock,
        ..
    } = far;
    let (events, clock) = (&*events, &**clock);
    let mut sender = pose::Sender::default();
    let mut receivers: HashMap<PlayerId, pose::Receiver> = HashMap::new();
    let mut things = BTreeSet::new();
    // What was said before the join was for nobody, and its times are from before the clock was synced. What was asked for was
    // about things that may be others now.
    while spoken.try_recv().is_ok() {}
    while requests.try_recv().is_ok() {}
    // An avatar named before the join is sent now.
    avatar.mark_changed();
    // The node forgets who shares the world's scripts with the connection.
    module.mark_changed();
    let mut acks = BTreeMap::new();
    let mut ack = tokio::time::interval(ACKS);
    ack.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first ping goes out at once: the node queued the join snapshot before it reads the ping, so the pong is the
    // snapshot's end.
    let mut pings = tokio::time::interval(PING);
    let mut present = false;
    loop {
        tokio::select! {
            pose = poses.recv() => {
                let Some((time, pose)) = pose else {
                    return Ok(());
                };
                let update = sender.update(&pose);
                let datagram = ClientDatagram::Pose {
                    time: time as u32,
                    update: update.into(),
                }
                .encode();
                conn.send_datagram(datagram.into())?;
            }
            Some((seq, time, frame)) = spoken.recv() => {
                let datagram = ClientDatagram::Voice {
                    seq,
                    time: time as u32,
                    frame,
                }
                .encode();
                conn.send_datagram(datagram.into())?;
            }
            Some(request) = requests.recv() => {
                send.write_all(&frame::encode(&request)).await?;
            }
            _ = ack.tick(), if !acks.is_empty() => {
                let mut newest: Vec<_> = std::mem::take(&mut acks).into_iter().collect();
                while !newest.is_empty() {
                    let rest = newest.split_off(newest.len().min(MAX_ACKS));
                    let datagram = ClientDatagram::Ack { acks: newest }.encode();
                    conn.send_datagram(datagram.into())?;
                    newest = rest;
                }
            }
            _ = pings.tick() => {
                let m = frame::encode(&ClientControl::Ping { time: clock.local() as u64 });
                send.write_all(&m).await?;
            }
            Ok(()) = avatar.changed() => {
                let named = *avatar.borrow_and_update();
                if let Some(avatar) = named {
                    let m = frame::encode(&ClientControl::Avatar { avatar });
                    send.write_all(&m).await?;
                }
            }
            Ok(()) = module.changed() => {
                let named = *module.borrow_and_update();
                if let Some(module) = named {
                    send.write_all(&frame::encode(&ClientControl::World { module })).await?;
                }
            }
            m = control.next() => match m? {
                ServerControl::PlayerJoined {
                    player,
                    who,
                    avatar,
                    pose,
                } => {
                    receivers.entry(player).or_default();
                    if receivers.len() > PLAYERS {
                        return Err(End::Over("the node announced too many players".into()));
                    }
                    let _ = events.send(Event::PlayerJoined { player, who, avatar }).await;
                    // The join snapshot's pose is the first update of the node's relay: applied and acknowledged
                    // like a relayed one (ADR 0141).
                    if let Some((time, update)) = pose {
                        receive(&mut receivers, &mut acks, events, player, (time, clock), &update);
                    }
                }
                ServerControl::Avatar { player, avatar } => {
                    let _ = events.send(Event::Avatar { player, avatar }).await;
                }
                ServerControl::PlayerLeft { player } => {
                    receivers.remove(&player);
                    acks.remove(&player);
                    let _ = events.send(Event::PlayerLeft(player)).await;
                }
                ServerControl::Pong { time, server } => {
                    let offset = estimator.pong(time, server, clock.local());
                    clock.set(offset.ok_or_else(|| End::Over(CLOCK.into()))?);
                    if !std::mem::replace(&mut present, true) {
                        let _ = events.send(Event::Present).await;
                    }
                }
                ServerControl::Refused { reason } => return Err(End::refused("", reason)),
                ServerControl::Items { host, items } => {
                    let _ = events.send(Event::Items { host, items }).await;
                }
                ServerControl::Things { things: now } => {
                    things.extend(now.iter().map(|t| t.id));
                    if things.len() > THINGS {
                        return Err(End::Over("the node announced too many things".into()));
                    }
                    let _ = events.send(Event::Things(now)).await;
                }
                ServerControl::ThingsGone { things: gone } => {
                    gone.iter().for_each(|id| _ = things.remove(id));
                    let _ = events.send(Event::ThingsGone(gone)).await;
                }
                ServerControl::Muted { muted } => {
                    let _ = events.send(Event::Muted(muted)).await;
                }
                ServerControl::Dressing { who, asks, lets, may } => {
                    let _ = events.send(Event::Dressing { who, asks, lets, may }).await;
                }
                ServerControl::Grabbed { by, hand, hold } => {
                    let _ = events.send(Event::Grabbed { by, hand, hold }).await;
                }
                ServerControl::LetGo { by, hand, pose } => {
                    let _ = events.send(Event::LetGo { by, hand, pose }).await;
                }
                ServerControl::World { shared, master } => {
                    let _ = events.send(Event::World { shared, master }).await;
                }
                ServerControl::Owners { owners } => {
                    let _ = events.send(Event::Owners(owners)).await;
                }
                ServerControl::States { states } => {
                    let _ = events.send(Event::States(states)).await;
                }
                ServerControl::Called { of, name } => {
                    let _ = events.send(Event::Called { of, name }).await;
                }
                other => return Err(End::Over(format!("node sent {other:?} after the join"))),
            },
            d = conn.read_datagram() => {
                match ServerDatagram::decode(&d?) {
                    Ok(ServerDatagram::Ack { seq }) => sender.ack(seq),
                    Ok(ServerDatagram::Pose { player, time, update }) => {
                        receive(&mut receivers, &mut acks, events, player, (time, clock), &update);
                    }
                    Ok(ServerDatagram::Voice { player, seq, time, frame }) => {
                        let arrival = clock.now();
                        // A full queue drops the frame: the voice thread conceals it.
                        let _ = heard.try_send(Heard {
                            player,
                            seq,
                            time: clock::expand(time, arrival),
                            arrival,
                            frame,
                        });
                    }
                    // An undecodable datagram is dropped, as datagrams may be.
                    Err(_) => {}
                }
            }
        }
    }
}

/// Applies a relayed pose update sampled at server time `time` (low 32 bits), notes it in `acks` and reports the pose
/// with its time and arrival on `clock`; a stale one, one without its base or one of a player not announced is dropped
/// unacknowledged.
fn receive(
    receivers: &mut HashMap<PlayerId, pose::Receiver>,
    acks: &mut BTreeMap<PlayerId, u16>,
    events: &mpsc::Sender<Event>,
    player: PlayerId,
    (time, clock): (u32, &Clock),
    update: &pose::Update,
) {
    let arrival = clock.now();
    let Some(pose) = receivers.get_mut(&player).and_then(|r| r.receive(update)) else {
        return;
    };
    let pose = Box::new(pose.clone());
    acks.insert(player, update.seq);
    // A full queue drops the pose: the next one supersedes it.
    let time = clock::expand(time, arrival);
    let _ = events.try_send(Event::Pose {
        player,
        time,
        arrival,
        pose,
    });
}
