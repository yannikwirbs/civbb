# 0229: The client starts with a screen of its own, and an instance is a world it goes into and leaves

Status: accepted
Date: 2026-12-26

## Context

The client was a command line (#276, #307): accounts, instances and links needed `examples/visit.rs`, a ticket file and flags, and a
lost seat on a node of a hub ended the evening (ADR 0213). The hub's calls are there as a library (ADRs 0210, 0215, 0226), and they
block. The UI crate had a radial menu and labels, no way to type. ADR 0117 draws all UI as one list of triangles.

## Decision

1. **`civbb-client` without a command is the client;** `--xr` shows it in the headset, `--data <dir>` keeps its files elsewhere. The
   commands stay as they were.
2. **The state is a plain machine** (`start::Start`): told what was typed, pressed, answered and how the connection is, it gives the page
   as a list of items and what is to be done. It knows no window, network or renderer, so a test plays it as a player does, by the words on
   the buttons. A thread of its own asks the hub, one question after the other; while one is open the page's other buttons are grey, except
   those that leave.
3. **The UI crate gets a form, no framework:** a column of titles, texts, lines to type in, buttons and entries, drawn anew each frame from
   the caller's list. A page that is too high is drawn smaller. A long list has pages, which a controller's ray can turn too.
4. **An instance is a world of its own.** Going in makes a new `Runtime` with the avatar, the test world and the connection, leaving drops it with
   everything in it; the window, the renderer and the start screen stay. The alternative, adding and removing the network's, voice's and
   others' avatars' parts in a running world, would make every system ask whether it is there. The settings (ADR 0230) go along in memory,
   not by their file, so that a muted microphone stays so where nothing can be written.
5. **One key per PC, one file:** `device.key` in the client's data folder, made at the first sign-in, never replaced, whatever is in it. It
   signs the hub's name, so one is enough for all hubs. `hub.txt` has the address used last, where the next start signs in by itself.
6. **A link is an address too.** Pasted as the hub's address it leads there, and into its instance after signing in: who is new needs the
   link and an invite code.
7. **The link asks for its own new token.** `Link::renewing` gets a function for that. On `Refused(Token)` the network thread asks the hub,
   and joins again with the same seat key, so world, volumes and voices go on. It stops where the hub refuses (closed, banned, kicked,
   locked, no such device), waits and asks again where that may pass (`Error::again`), and gives up after three new tokens in a row that the
   node did not take. `Refused(Elsewhere)` ends it (ADR 0213, point 5); the list then offers the instance again, which is the question
   whether to take the player back.
8. **In an instance the page comes when asked for:** Escape, if the menu is closed, or the menu's entry Instance. By itself it comes while
   the first join takes its time and when a connection is lost for more than 3 s, and goes when that is over. The menu is still meanwhile.
9. **In the headset it is the same page on the menu's panel.** There is no keyboard there: every line has a button that pastes, so the link
   and codes come from the PC's clipboard. Typing a name for the first account is easier on the desktop, which the key then remembers.
10. **Secrets:** links and codes are only on the page and in the clipboard, when asked for. Types that hold them have no `Debug` or one
    without them, and an address that is none is not repeated in the error. Names from the hub lose control and direction characters and
    are cut at 40 letters.
11. **Until #308 the player is the `lean` avatar in the test world,** the microphone is sent while T is held, and nobody flies, as nodes
    drop that unless their host allows it (ADR 0147), and say nothing about it. A new link lets in 10 accounts for a day.
12. **The clipboard is `arboard`,** text only. On Windows it brings two crates under the Boost licence, which is now allowed in `deny.toml`: it
    asks for its text beside sources, not beside programs. Doing it with `windows-sys` would be 50 lines of `unsafe`, for one system.

Not chosen: a separate launcher window with a UI framework (a second renderer, nothing for VR); joining through ticket files; a page that
asks before every lost connection.

## Consequences

- `client/tests/start.rs` goes from an invite code and a link into the instance, with a real hub and node, and in and out with the viewer.
  `start::screen::tests::pictures_of_the_pages` makes pictures of the pages.
- Going in and out takes a frame of some tens of milliseconds or more: the sound output opens, fonts are read again on a thread.
- #308 adds pages for friends and avatars to `start::Page`, `page.rs` and the jobs; `Screen::new` gets the avatar by its `place`.
- A program with a console window opens one beside the client's when started by a double click.
- The key lies in the user's folder in plain text, as ADR 0215 expects: who can read the user's files is that person.
- No selecting, no undo, no input methods for other scripts: names, links and codes are ASCII. A chat needs more.
- A hub that does not answer holds the page for up to 30 s.
