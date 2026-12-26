"""Says whether the owner's usage limits leave room to start more work, and keeps sprint workers from starting when they don't (ADR 0237).

    python tools/limit.py        # prints the usage; exit code 1 when nothing new should start
    python tools/limit.py hook   # PreToolUse hook on Agent: refuses a sprint-worker then

Asks through one tiny Haiku call (3 s). When the usage can't be read, work may start.
"""
import json
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime

# From here on nothing new starts. A full 5-hour window was worth about $65 at list prices (2026-12-26): the rest covers three running workers
# and their merges (ADR 0237).
FULL = {"five_hour": 80, "seven_day": 95}


def windows():
    """Used percent and reset time of each limit; empty when unknown."""
    claude = shutil.which("claude")
    if not claude:
        return {}
    args = [claude, "-p", "reply ok", "--model", "haiku", "--output-format", "stream-json", "--verbose"]
    try:
        # Outside the repo: no project instructions, no hooks.
        out = subprocess.run(args, cwd=tempfile.gettempdir(), stdin=subprocess.DEVNULL, capture_output=True, timeout=40).stdout
    except (OSError, subprocess.TimeoutExpired):
        return {}
    found = {}
    for line in out.decode("utf-8", "replace").splitlines():
        if '"rate_limit_event"' not in line:
            continue
        try:
            info = json.loads(line)["rate_limit_info"].get("unifiedWindows", {})
            found.update({k: (v["utilization"] * 100, datetime.fromtimestamp(v["resetsAt"])) for k, v in info.items() if k in FULL})
        except (ValueError, KeyError, TypeError):
            continue
    return found


def verdict(found):
    """(may start, text)"""
    if not found:
        return True, "usage unknown"
    text = ", ".join(f"{k.replace('_', ' ')} limit {used:.0f}% used, resets {at:%a %H:%M}" for k, (used, at) in found.items())
    return all(used < FULL[k] for k, (used, _) in found.items()), text


def main():
    if sys.argv[1:] != ["hook"]:
        ok, text = verdict(windows())
        print(text if ok else f"{text}: start nothing new")
        sys.exit(not ok)
    try:
        call = json.load(sys.stdin).get("tool_input") or {}
    except json.JSONDecodeError:
        return
    if call.get("subagent_type") != "sprint-worker":
        return
    ok, text = verdict(windows())
    if not ok:
        reason = (f"No new worker (ADR 0237): {text}. Let the running ones finish, merge them, write STATUS.md and push. Then end the sprint "
                  "and tell the owner when the limit resets.")
        print(json.dumps({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason}}))


if __name__ == "__main__":
    main()
