# 0231: A moderator is a friend whom an instance's owner lets kick, ban and lock

Status: accepted
Date: 2026-12-26

## Context

Only the owner of an instance could kick, ban and lock (ADR 0226), so nobody could while the owner was away (#312; design doc §12: "Owners and
moderators can mute, kick, ban, lock"). Open were whom an owner may name, what a moderator may take back, whether being named lets one in, and
what ends it.

## Decision

1. **An owner names friends, 20 at most in an instance.** Both have agreed to know each other, and the owner has a name to choose from. For
   everybody else, an open question included, the answer is `not_found`, the one for an id that no account has: naming tells nothing about
   accounts. Somebody met in a public instance has to become a friend first.
2. **A moderator kicks, bans, locks, and takes all three back,** also what the owner or another moderator did, and sees who is banned and who
   moderates. Who can lock but not unlock shuts everybody out until the owner is back. Telling whose ban it was would need the hub to keep
   and show who banned whom; an owner who disagrees takes the right away.
3. **Not against the owner or another moderator:** `protected`. The owner can do it to moderators.
4. **All else stays with the owner:** closing, links, and naming and removing moderators. To a moderator the hub answers `not_found` there, as to
   everybody who is not the owner.
5. **Naming lets in:** whatever the type, while it is locked, and in spite of an earlier ban or kick, which it ends. Somebody who can lock the
   others out from outside, but not come in, helps nobody.
6. **The right ends at once** when the owner removes it, bans the moderator, or either of the two ends the friendship; with the account and
   with the instance. A lifted ban or a new friendship doesn't bring it back. A block (#204) has to end the friendship, by `Db::remove` or
   with `moderators::part`, and then ends this too.
7. **A kick by the owner rests it for the five minutes.** Otherwise the moderator would lift the kick.
8. **`Instance` has the `role` of the account that asks:** `owner`, `moderator` or `visitor`. A client that doesn't know a role shows no buttons.
   Every call is checked again in the transaction that carries it out.

Not chosen: naming anybody by id, or answering the same whether or not it worked, which leaves the owner guessing; moderators who only ban and
never lift; a list of single rights instead of a role, which can come with the roles of groups.

## Consequences

- Whose right ends stays inside, as with the end of a friendship (ADR 0226), and keeps only the way in that the type or a link gives. A ban
  removes.
- A moderator can lift the owner's ban. The owner sees that in the list of bans, not who did it.
- Moderators share the 500 bans of the instance.
- Nobody is asked before becoming a moderator, and nobody can resign but by ending the friendship: it obliges to nothing.
- Visitors don't see who moderates.
- The list ends with its instance, so an owner names anew each time, until there are groups.
- Muting for everybody (#313) can use the same check: `ruled_over`.
- Changes ADR 0226 points 7 and 9: a lock lets in moderators too, and not only the owner rules.
