#!/usr/bin/env bash
# Brings a finished sprint worker's branch onto main: cherry-pick, code map, format, gate, push (ADR 0206). Read its report and
# `git diff main...sprint/<name>` first. Stops at the first problem and says what is left to do. Takes minutes: background it.
# Changes under docs/ (lessons, ADR list) that wait in the main checkout are committed first, with the message given.
# Usage: tools/merge.sh [--no-push] <worktree name> [message for waiting docs]
#   --no-push: stop after the gate, for parity; `git push` afterwards runs no second gate on the same tree.
set -eu
push=1
if [ "${1:-}" = --no-push ]; then push=; shift; fi
[ $# -ge 1 ] && [ $# -le 2 ] || { sed -n '2,7p' "$0" >&2; exit 2; }
cd "$(git rev-parse --git-common-dir)/.."
branch=sprint/$1 map=docs/ai/CODEMAP.md
die() { echo "merge: $*" >&2; exit 1; }
[ "$(git branch --show-current)" = main ] || die "the main checkout is not on main"
git rev-parse -q --verify "$branch" > /dev/null || die "no branch $branch"
[ -z "$(git -C ".claude/worktrees/$1" status --porcelain)" ] || die "$1 has uncommitted changes"

if [ -n "$(git status --porcelain -- docs)" ]; then
  [ $# -eq 2 ] || die "docs/ has changes: give their commit message"
  git add docs && git commit -qm "$2"
fi
[ -z "$(git status --porcelain)" ] || die "main has uncommitted changes outside docs/"

# Commits main has already are left out, also those whose conflict was resolved by hand: they are other patches with the same subject.
have=$(git log --format=%s "$(git merge-base main "$branch")..main")
picks=$(for c in $(git cherry main "$branch" | sed -n 's/^+ //p'); do
  grep -qxF -- "$(git log -1 --format=%s "$c")" <<< "$have" || echo "$c"
done)
[ -n "$picks" ] || die "nothing on $branch that main lacks"
for c in $picks; do
  git cherry-pick "$c" > /dev/null 2>&1 && continue
  conflicts=$(git diff --name-only --diff-filter=U)
  [ "$conflicts" = "$map" ] || die "$(git log -1 --format='%h %s' "$c") stopped; conflicts: ${conflicts:-none}. Resolve and \
\`git cherry-pick --continue\` (or --abort), then run this again"
  git checkout -q --ours "$map" && cargo xtask codemap 2> /dev/null && git add "$map"
  git -c core.editor=true cherry-pick --continue > /dev/null
done
cargo xtask codemap 2> /dev/null
cargo fmt --all
[ -z "$(git status --porcelain)" ] || git commit -qam "docs: code map"
cargo xtask ci || die "the gate is red on main, nothing pushed"
[ -n "$push" ] || { echo "merge: $(echo "$picks" | wc -l) commits of $branch on main, not pushed"; exit 0; }
git push -q origin main || die "not pushed"
echo "merge: $(echo "$picks" | wc -l) commits of $branch pushed, main is $(git rev-parse --short HEAD)"
