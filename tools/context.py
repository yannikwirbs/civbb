"""Context size of the running Claude Code session: a status line, and a hook that says when to wrap up (ADR 0092) and keeps
the PC awake while agents work (ADR 0209).

Reads the newest main-thread API usage from the end of the session transcript (input + cache read + cache write
tokens: what the next call re-reads).

    python tools/context.py statusline   # statusLine command: prints "ctx 254k/250k"
    python tools/context.py hook         # PostToolUse hook: one note per 100 k band once the context passes the limit
    python tools/context.py awake        # what the hook starts: keeps Windows from sleeping for half an hour, then ends

The limit is 250 k tokens (CIVBB_CONTEXT_LIMIT overrides it). Both read Claude Code's JSON on stdin.
"""
import json
import os
import sys
import time


LIMIT = int(os.environ.get("CIVBB_CONTEXT_LIMIT", "250000"))
BAND = 100_000


def context_tokens(transcript):
    try:
        with open(transcript, "rb") as f:
            f.seek(0, os.SEEK_END)
            f.seek(max(0, f.tell() - 1_000_000))
            lines = f.read().split(b"\n")
    except OSError:
        return None
    for line in reversed(lines):
        if b'"usage"' not in line or b'"assistant"' not in line:
            continue
        try:
            d = json.loads(line)
        except json.JSONDecodeError:
            continue
        if d.get("type") != "assistant" or d.get("isSidechain"):
            continue
        u = (d.get("message") or {}).get("usage") or {}
        return u.get("input_tokens", 0) + u.get("cache_read_input_tokens", 0) + u.get("cache_creation_input_tokens", 0)
    return None


AWAKE = 1800  # seconds a holder lives; the hook starts the next one once the last is AWAKE / 3 old


def stay_awake():
    """Has a process of its own keep Windows awake: a request ends with the process that made it, and one without
    ES_CONTINUOUS does nothing (ADR 0209). So the PC sleeps again half an hour after the work at the latest."""
    if sys.platform != "win32":
        return
    mark = os.path.join(os.environ.get("TEMP", "."), "civbb-awake")
    try:
        if time.time() - os.path.getmtime(mark) < AWAKE / 3:
            return
    except OSError:
        pass
    with open(mark, "w"):
        pass
    import subprocess  # 10 ms that most calls don't need
    subprocess.Popen([sys.executable, os.path.abspath(__file__), "awake"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                     stderr=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW, cwd=os.environ.get("TEMP"))


def hold_awake():
    import ctypes
    ctypes.windll.kernel32.SetThreadExecutionState(0x80000001)  # ES_CONTINUOUS | ES_SYSTEM_REQUIRED
    time.sleep(AWAKE)


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else ""
    if mode == "awake":
        return hold_awake()
    try:
        data = json.load(sys.stdin)
    except json.JSONDecodeError:
        data = {}
    if mode == "hook":
        stay_awake()  # subagents too
    if mode == "hook" and data.get("agent_id"):  # a subagent: the transcript is its coordinator's (ADR 0160)
        return
    n = context_tokens(data.get("transcript_path", ""))
    if mode == "statusline":
        print(f"ctx {n // 1000 if n else 0}k/{LIMIT // 1000}k")
        return
    if mode != "hook" or n is None or n < LIMIT:
        return
    band = (n - LIMIT) // BAND
    tmp = os.environ.get("TEMP") or os.environ.get("TMPDIR") or "/tmp"  # tempfile's import costs 40 ms per call
    mark = os.path.join(tmp, f"civbb-context-{data.get('session_id', 'x')}")
    try:
        with open(mark, encoding="utf-8") as f:
            if int(f.read() or -1) >= band:
                return
    except (OSError, ValueError):
        pass
    with open(mark, "w", encoding="utf-8") as f:
        f.write(str(band))
    note = (f"Context is {n // 1000}k tokens (limit {LIMIT // 1000}k, ADR 0092). Every call re-reads all of it: "
            "finish the current issue (or the chain of dependent ones), run the end-of-session protocol, and leave "
            "the rest to a new session.")
    print(json.dumps({"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": note}}))


if __name__ == "__main__":
    main()
