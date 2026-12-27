# 0251: A node limits the connections of one address

Status: accepted
Date: 2026-12-27

## Context

The limits of ADR 0178 count per connection, so one PC that connects anew for every join gets them again: 5,600 messages a second
to the others. The node's only limit on connections is its capacity, which one PC can take whole (#262).

## Decision

- **Every address is validated.** An unvalidated `Incoming` gets a Retry: one more round trip per connection, nothing kept for
  it. Without it a forged source address could use up somebody else's share.
- **An address** is an IPv4 address or an IPv6 /64; IPv4-mapped IPv6 is its IPv4 address.
- **At once:** `Limits::connections_per_address` (`[limits]`), 32 by default. A household, a LAN party or friends behind one
  carrier NAT fit; one PC can't take a whole node.
- **New ones:** a token bucket per address, as many at once as the limit (everybody behind one address comes back at once after
  the node restarts), then one per second. No second setting.
- A connection counts from its acceptance, before the handshake, until its task ends. Refused ones cost no token. The cap for the
  whole node stays and is asked first. A refusal is QUIC's CONNECTION_REFUSED, as for a full node: no change of the wire.
- **No exemption for loopback:** it would be a way around the limit for whoever runs a proxy on the node's PC, and would leave the
  limit untested. Tests and the load test that join more from one address set the limit.
- Only validated addresses enter the table. Entries with nothing open and a full bucket are swept out when a new one comes and the
  table has doubled since the last sweep.
- A client whose line changes its address (NAT rebinding) keeps its place under the address it came from.

Not built: bans by address, limits per account, grouping of IPv6 /48, metrics by address.

## Consequences

People behind one carrier NAT share 32 places, and whoever hosts an event in one building raises the limit. A client that was cut
off counts until its old connection times out (10 s). Who has many addresses, or a whole /48, is not stopped.
