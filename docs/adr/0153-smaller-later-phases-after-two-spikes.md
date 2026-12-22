# 0153: Later phases are planned after two spikes, with less in them

Status: accepted
Date: 2026-12-22

## Context

Phase 0 tested the riskiest assumption about avatars before the engine grew. Phases 2 and 3 have assumptions as risky
and no such test: that UdonSharp worlds translate to Wasm (ADR 0004's gate is 70 % of a corpus), and that the renderer,
built on bindless textures, buffer addresses and indirect draws, runs well on a Quest. The design doc also plans more
than one owner and AI sessions can carry: five script languages, a store, node tiers with fees, Kubernetes fleets.

Phase 0's gate itself was passed with red states left (ADR 0084: 37 of Yumeka's 38 states, 12 of Cokoro's 31, mostly
#109) and on base models only.

## Decision

1. **Two spikes come before their phases are split into issues.** Throwaway code; the result is an ADR.
   - *Worlds* (#213), first in Phase 2: one real UdonSharp world's scripts run as Wasm, and the share of externs a
     small corpus uses is counted.
   - *Quest* (#214), after Phase 1's gate and before GPU culling (#59) and clustered lights (#62) build further on
     today's renderer: one avatar on the headset, timed.
2. **Phase 2 has two script languages:** the C# subset, because migrated worlds need it, and Luau, as the easy start.
   The WIT interface keeps the others possible. TypeScript, visual graphs and a Rust SDK wait for somebody who needs them.
3. **Parked until people use the platform:** the store (§14b), node tiers and fees (§12b), Kubernetes, Agones and
   regional fleets (§12, §14). #194 is reduced to a Docker image.
4. **Phase 1's gate includes worn avatars** (#207, through #97), and pose states against Unity (#109) are fixed or
   explained before it. Clean base models alone do not pass it.
5. **Understanding of the code** is not promised as "explainable by the person who merges it" (§21): sessions write it
   and the owner does not read it. What stands in for that is the test suites, and an outside human review of the trust
   boundaries before strangers join (#211). Until that has happened, every node and hub is invite-only.

## Consequences

- Supersedes the order in D2, the languages of design doc §11 for Phase 2, and §21's merge rule.
- If the worlds spike fails, Phase 2 becomes native worlds with scripts, and world migration a later, smaller promise.
- If the Quest spike fails, the renderer gets a second path before more features build on the first.
