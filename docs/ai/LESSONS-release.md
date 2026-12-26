# Lessons: dependencies, packing and scripts for users

Read before adding or updating a dependency, or touching `cargo xtask pack`.

- A dependency that links a Linux system library (gilrs: libudev, cpal: alsa) breaks the Ubuntu jobs of `ci.yml` and `fuzz.yml`
  (fuzz builds `civbb-client` too) though the Windows gate passes: apt-install its `-dev` package in both.
- After `cargo update` the Windows gate says nothing about crates only Linux builds (winit's Wayland side: `ab_glyph`, `owned_ttf_parser`): a patch
  release there broke `ci` and `fuzz` on Ubuntu (#259). Compile such a pair in a scratch crate, and look at `tools/ci.sh` after the push.
- Testing `.cmd` scripts from Git Bash: the Bash tool sets `NoDefaultCurrentDirectoryInExePath`, so `cmd //c x.cmd` isn't found: `unset`
  it first. `chcp` swallows redirected stdin and leaves later `set /p` empty: `chcp 65001 >nul <nul`. Feed answers from a file; a
  pipe loses all but the first. Windows' `tar.exe` crashed on file names with Japanese characters; `Compress-Archive` works (#257).
- The gate doesn't build the release notices: after adding a dependency run `cargo xtask pack`, which fails when a crate carries no
  licence text (`sonora-aec3`, #224).
- `ureq` stays at 3.4.2 and `rustls` at 0.23.46 in both lock files: 0.23.49 deprecates `ring::default_provider`, which fails under
  `-D warnings` (#275).
- `cargo xtask pack` builds `civbb` apart from client and node: in one cargo call its crates' features (the texture encoder) would be the
  client's too (#296).
