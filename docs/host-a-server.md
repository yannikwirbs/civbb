# Host CIVBB on a server

The meeting place (the node) can run on a Linux server, so that nobody's PC has to stay on. You need an x86-64 server with
Docker or with [Pelican](https://pelican.dev), and a public IPv4 address. The files are in [tools/docker](../tools/docker).

**Port:** one UDP port, 7777 unless you choose another. Open it for UDP in the server's firewall and in your hoster's.

**Version:** the image tag `wire-10` must fit the zip your friends have. Don't use `latest`: after a restart it may be newer
than their zip, and then nobody gets in.

## With Pelican

1. Admin area, Eggs, Import: upload [egg-civbb-node.json](../tools/docker/egg-civbb-node.json).
2. Create a server with that egg and give it an allocation (the port).
3. Start it. The console says `civbb-node: listening on ...`.

The settings "Players" and "Flying" are on the server's Startup page.

## With Docker Compose

Put [compose.yml](../tools/docker/compose.yml) into a folder on the server and run `docker compose up -d` there. The log is
`docker compose logs`. For another port change `"7777:7777/udp"` to `"<port>:7777/udp"`.

## What your friends get

- The address: `host:port`.
- The file `node.der`, made at the first start: in Pelican in the file manager, with Compose
  `docker compose cp node:/home/container/node.der .`

Put `node.der` into the folder `shared` of the zip (with everybody's avatars and `.pub` keys) and send that. Everybody,
you too, starts `join.cmd`; `host.cmd` is not needed.

**Never give away `node.pem`**, which lies beside it: it is the node's private key. Don't delete it either, or the node makes
a new one and everybody needs the new `node.der`.

## Things to hold

The folder `items` takes the same `.civpkg` files as everybody's `shared/items`: upload them in Pelican's file manager, or
`docker compose cp mug.civpkg node:/home/container/items/`. Then restart the node.

"Clear all" in the menu works only for a player on the node's own PC, so not on a server. Restart the node instead: it keeps
no things.

## Updating

As long as the number in `wire-10` stays, restart with a fresh image: `docker compose pull && docker compose up -d`; in
Pelican a restart is enough. When a new version of CIVBB has another number, send everybody the new zip and change the tag:
in `compose.yml`, or in Pelican by importing the new egg.
