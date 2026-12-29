"""Deletes old debug build output of our own crates in the main checkout and every worktree; run at the start and the end of each sprint.

    python tools/clean.py            # deletes, prints what it freed
    python tools/clean.py --dry-run  # only measures

Cargo never removes what it built: six build folders reached 885 GB in six days (2026-12-29), 765 GB of it old versions of our crates
and incremental caches. Built dependencies stay (they are the slow part of a cold build, ADR 0164), as do release builds, `pack` and `scratch`.
Refuses while a build runs.
"""
import os
import shutil
import subprocess
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path


def building():
    tasks = subprocess.run(["tasklist", "/fo", "csv", "/nh"], capture_output=True, text=True, errors="replace", check=True).stdout.lower()
    return [name for name in ("cargo.exe", "rustc.exe", "cargo-nextest.exe") if f'"{name}"' in tasks]


def old_output():
    listed = subprocess.run(["git", "worktree", "list", "--porcelain"], capture_output=True, text=True, check=True, cwd=Path(__file__).parent).stdout
    for line in listed.splitlines():
        if line.startswith("worktree "):
            debug = Path(line.removeprefix("worktree ")) / "target" / "debug"
            for pattern in ("build/civbb*", "build/xtask*", "incremental/*"):
                yield from (str(p) for p in debug.glob(pattern) if p.is_dir() and not p.is_junction())


def size(folder):
    total, todo = 0, [folder]
    while todo:
        with os.scandir(todo.pop()) as entries:
            for e in entries:
                if e.is_dir(follow_symlinks=False):
                    todo.append(e.path)
                else:
                    total += e.stat(follow_symlinks=False).st_size
    return total


def delete(folder):
    """Bytes that were in the folder, and the first error if something in it stayed."""
    total, errors = size(folder), []
    shutil.rmtree(folder, onexc=lambda _call, _path, error: errors.append(str(error)))
    return total, errors[:1]


def measure(folder):
    return size(folder), []


def main():
    dry = sys.argv[1:] == ["--dry-run"]
    if sys.argv[1:] and not dry:
        sys.exit(__doc__)
    if not dry and (running := building()):
        sys.exit(f"clean: a build is running ({', '.join(running)}), nothing deleted")
    with ProcessPoolExecutor(8) as pool:
        results = list(pool.map(measure if dry else delete, old_output()))
    errors = [e for _, found in results for e in found]
    print(f"clean: {'would free' if dry else 'freed'} {sum(b for b, _ in results) / 2**30:.0f} GB in {len(results)} folders")
    if errors:
        sys.exit(f"clean: {len(errors)} folders not deleted completely, first: {errors[0]}")


if __name__ == "__main__":
    main()
