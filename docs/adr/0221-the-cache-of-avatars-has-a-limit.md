# 0221: The cache of avatars from the hub has a limit, and only what the client wrote itself is deleted

Status: accepted
Date: 2026-12-26

## Context

The client kept every avatar it fetched from the hub in the folder of `--cache` for ever (ADR 0210). Design doc §15 wants a size the user
sets. The same option names the folder `shared` of the zip (ADR 0181), where people put packages, keys and certificates by hand:
deleting there would destroy somebody's files. Two clients on one PC may share a folder.

## Decision

1. **Fetched packages have a folder and a name of their own:** `<cache>/from-hub/<content id>.<FORMAT_VERSION>.fetched`. Only regular
   files there with exactly such a name count towards the limit or are deleted; the client never deletes a `.civpkg`, wherever
   `--cache` points. Packages that people put into `--cache` are still found and shown.
2. **With `--hub` the viewer no longer copies its own packages into `--cache`.** Others get them from the hub; a copy beside it would grow
   without a limit and hide that an avatar was never uploaded. Without a hub the copy stays.
3. **The limit is 10 GiB, or `view --cache-limit <GiB>`;** 0 keeps nothing. Of the packages over 1 MB built on the reference PC the median has 18 MB and the largest 81 MB,
   so that is some 500 avatars. Room is made before a package is written, so the limit is not passed, except for a moment when two
   clients write at once. What is over a lowered limit goes at the start.
4. **The least recently seen goes first.** The client sets the file's modification time when it loads a package and again when it lets go of
   it. Windows need not update access times.
5. **Packages of an older format go before all others.** The version is in the name, since a client only keeps what it could read: no
   file has to be opened for it. Newer ones are treated like our own, for a newer client that shares the folder.
6. **What is in use has a shared lock of the system on its file** (`File::try_lock_shared`), held by the loaded `Package`; only a file
   that can be locked exclusively is deleted. That works between processes and ends with a process that crashes. If a new package does
   not fit beside those in use, it is shown from memory and nothing is deleted for it. On a file system without locks nothing is kept.
7. **The avatar is shown first.** One thread of its own then writes and deletes. A full disk costs a line in the log. Files are written as
   `.part` and renamed; a part older than an hour was left by a client that ended, and goes.

## Consequences

- What the client kept before this (`<id>.civpkg` directly in `--cache`) is still used and never deleted: it cannot be told from a
  file somebody put there. Only our own test folders have such files.
- A client that crashes leaves the time at which it loaded a package, not the time at which it was last seen.
- The limit is read at the start; the front end's page (#276) needs a restart or a setter.
- Fetching parts of packages (#287) would make blobs, not packages, what is kept and counted.
