#!/usr/bin/env bash
# Prepares a worktree for a sprint worker without a cold build (ADR 0164) and prints its path.
# An existing one is moved to main and keeps its target; a new one gets main's built dependencies copied in. If main's
# target is a link to another drive, the new target goes beside it there, linked the same way.
# Refuses a worktree with uncommitted changes, or with commits that main lacks unless --merged says they were
# brought over with changes (a conflict resolved while cherry-picking).
# Usage: tools/slot.sh [--merged] <name under .claude/worktrees>
set -eu
merged=
if [ "${1:-}" = --merged ]; then merged=1; shift; fi
[ $# -eq 1 ] || { echo "usage: tools/slot.sh [--merged] <name>" >&2; exit 2; }
case $1 in *[!A-Za-z0-9-]*|'') echo "slot: name may hold letters, digits and - only" >&2; exit 2 ;; esac
main=$(cd "$(git rev-parse --git-common-dir)/.." && pwd)
slot=$main/.claude/worktrees/$1

if [ -e "$slot/.git" ]; then
  [ -z "$(git -C "$slot" status --porcelain)" ] || { echo "slot: $slot has uncommitted changes" >&2; exit 1; }
  missing=$(git -C "$slot" cherry main | grep '^+' || true)
  if [ -n "$missing" ] && [ -z "$merged" ]; then
    echo "slot: commits not on main (--merged if they were brought over changed):" >&2
    echo "$missing" >&2
    exit 1
  fi
  git -C "$slot" checkout -q -B "sprint/$1" main
else
  store=$(dirname "$(readlink -f "$main/target")")
  if [ "$store" != "$main" ] && [ -e "$store/$1" ]; then
    echo "slot: $store/$1 is left from an earlier worktree" >&2; exit 1
  fi
  git -C "$main" worktree add -q -B "sprint/$1" "$slot" main
  if [ "$store" != "$main" ]; then
    mkdir -p "$store/$1"
    MSYS_NO_PATHCONV=1 cmd /c mklink /J "$(cygpath -w "$slot/target")" "$(cygpath -w "$store/$1")" > /dev/null
  fi
  from=$main/target/debug/build
  if [ -d "$from" ]; then
    mkdir -p "$slot/target/debug/build"
    # Our own crates' ids depend on the path, so only dependencies are worth copying. Below 8 is success.
    rc=0
    MSYS_NO_PATHCONV=1 robocopy "$(cygpath -w "$from")" "$(cygpath -w "$slot/target/debug/build")" \
      /E /MT:16 /DCOPY:DAT /XD 'civbb*' 'xtask*' /R:1 /W:1 /NFL /NDL /NP /NJH /NJS > /dev/null || rc=$?
    [ $rc -lt 8 ] || { echo "slot: copying the dependencies failed (robocopy $rc)" >&2; exit 1; }
  fi
fi
echo "$slot"
