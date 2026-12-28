# 0269: Outdated packages stay and take no room

Status: accepted
Date: 2026-12-28

## Context

After a new `civbb_format::FORMAT_VERSION` no client reads packages uploaded before (issue #291). Migrating them is #216. Until then
they filled their account's quota, so that whoever rebuilt their avatars could be refused.

## Decision

- Old packages are kept, not deleted, and served as before; a client refuses them itself (`PackageError::FormatVersion`).
- The hub's database notes each package's format version. Uploads get the current one, which is all the checker lets pass. Rows from
  before are filled at the hub's start from the files; 0 if a file can't be read, and the start does not fail for it.
- Whether a package is `outdated` is computed when it is read (noted version other than the binary's), not stored: a new hub binary
  outdates the older ones by itself.
- Outdated packages count neither against the number nor the bytes of an account. They have no limit of their own: those of one version
  are bounded by the quota of its time.
- The API, `civbb uploads` and the start screen say which are outdated; the start screen does not offer them.
- Not built: migration, removal after a time, notices to owners.

## Consequences

An account can upload its rebuilt avatars at once. The disk an account can take grows by one quota with every format version. This has to
be revisited before strangers can upload (#314), with migration (#216) or removal.
