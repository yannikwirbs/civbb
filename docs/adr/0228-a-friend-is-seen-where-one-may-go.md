# 0228: Friends see who is online, and where only if they may join; who hides is offline

Status: accepted
Date: 2026-12-26

## Context

The hub told of a friend only how the friendship stands (#311). A friends page (#308) needs who is online and where one can join them. Open
were who may know that, what a player who hides looks like, how the hub learns who is inside, how old that may be, and what it says when a
node does not answer. Design doc §14 names a presence service, but not who sees what.

## Decision

1. **Only friends see anything,** both having agreed. An open question shows nothing in either direction.
2. **A friend is `online` while in an instance of the hub.** A session alone doesn't count: programs that upload have one too.
3. **Which instance is told only to who may join it now,** by the rules of ADR 0226: whoever could find the friend by going there. A locked one is
   named and called locked. Otherwise the answer is `online` and nothing else, the same for an instance that is invite-only, one that
   keeps the viewer out, and one that has just closed. To join, the usual token is enough; it checks everything once more.
4. **This is the default,** because a friends page that is empty until everybody finds a setting is of no use, a friendship is made by both and
   ended by either, and new instances are invite-only. Beyond what the viewer could find out alone it tells one thing: that a friend is online.
5. **Who hides is offline.** `PATCH /v1/account` with `hidden`, kept with the account, for all its devices, at once. To friends there is no
   "hides", and no "unknown" that offline friends don't get at the same time: the hub looks the account up as one that is never anywhere, by
   the same steps. Whoever hides still sees others: hiding has no price.
6. **The hub learns who is inside from the request it makes anyway.** `GET /instances` of a node's admin API, once a minute (ADR 0216), now also has
   the accounts in each instance. Looking at the friends page asks no node. In between a token given counts as being there, so that a
   friend appears at once, until the node names the account or is asked after the token's minute.
7. **So it is up to a minute old:** who left is shown for a minute more, and who took a token and never came for two. A kick, a ban or a removed
   device counts as soon as the node confirms.
8. **A node that doesn't answer makes `unknown` those who were there or had a token for it,** without saying where. The others are offline: nobody
   gets in there without a token, and for one the node has to answer. If the hub has not heard who is on a node since it started, or
   the node is from before this and gives numbers only, everybody not seen elsewhere is `unknown`.
9. **It is kept in memory only.** The database and its backups would otherwise tell where people have been.

Not chosen:
- Hidden unless switched on: see point 4.
- Three levels, with "online, but not where": the instance's type already says who is told where. The setting can grow when somebody asks for it.
- Leaving instances of a hidden owner out of others' lists: whoever opens one to friends or everybody invites them. The front end has to say so.
- Asking the node for each page view, or having nodes report joins and leaves: the first waits for nodes, the second needs a way from node to
  hub that does not exist (ADR 0204 point 7).

## Consequences

- **Hiding doesn't hide from those in the same instance,** who are told each player's account, nor the name on an instance that is open to
  friends or everybody. As empty ones close, one that stays says that somebody is in it, not who.
- Accounts from before this are not hidden. There are only testers yet.
- A friend in several instances, by several devices, is shown in the one with the newest token that the viewer may join, else in any such one.
- A node learns nothing new. A node that lies can say that somebody is in an instance; nodes are the operator's own so far.
- Somebody can seem to be in an instance by asking for tokens and not going.
- A block (#204) has to end this too, by ending the friendship or in `Db::friends`.
- Changes ADR 0204's consequence that a guest stays one until the instance closes: `DELETE /v1/guests/{id}`.
