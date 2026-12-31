"""Context size of the running Claude Code session: a status line, and a hook that says when to wrap up (ADR 0092), when to
hand a stuck problem to a fresh agent (ADR 0236), and keeps the PC awake while agents work (ADR 0209) and their builds at full speed (ADR 0326).

Reads the newest main-thread API usage from the end of the session transcript (input + cache read + cache write
tokens: what the next call re-reads).

    python tools/context.py statusline   # statusLine command: prints "ctx 254k/250k"
    python tools/context.py hook         # hook after each tool call, message and session start (ADR 0254): one note per band past the limit, one per 3 red cargo runs in a row
    python tools/context.py awake        # what the hook starts: keeps Windows from sleeping and runs unthrottle.py for half an hour, then ends

The limit is 250 k tokens (CIVBB_CONTEXT_LIMIT overrides it), 120 k for a subagent. Both read Claude Code's JSON on stdin.
"""
import json
import os
import re
import sys
import time


LIMIT = int(os.environ.get("CIVBB_CONTEXT_LIMIT", "250000"))
BAND = 100_000
WORKER_LIMIT = 120_000
STRIKES = 3
CARGO = re.compile(r"\bcargo (xtask (ci|test)|test|nextest|build|check|clippy)\b")
RED = re.compile(r"^Exit code [1-9]|\berror(\[E\d+\])?:|\bFAILED\b|\bFAIL\b|panicked at", re.M)


def context_tokens(transcript, subagent=False):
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
        if d.get("type") != "assistant" or (d.get("isSidechain") and not subagent):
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
    end = time.time() + AWAKE
    try:
        import unthrottle  # not at the top: the hook stays quick
        unthrottle.watch(end)
    except Exception:  # whatever it is, the holder stays, or the PC sleeps
        time.sleep(max(0.0, end - time.time()))


def once_per_step(name, step):
    """Whether `step` is higher than at the last call for `name`; remembers it."""
    tmp = os.environ.get("TEMP") or os.environ.get("TMPDIR") or "/tmp"  # tempfile's import costs 40 ms per call
    mark = os.path.join(tmp, f"civbb-{name}")
    try:
        with open(mark, encoding="utf-8") as f:
            last = int(f.read() or -1)
    except (OSError, ValueError):
        last = -1
    if step != last:
        with open(mark, "w", encoding="utf-8") as f:
            f.write(str(step))
    return step > last


def red_runs(data, who):
    """Cargo runs that failed in a row, this call included, or None if this call was none. A run in the background isn't seen."""
    if data.get("tool_name") != "Bash" or not CARGO.search((data.get("tool_input") or {}).get("command", "")):
        return None
    out = data.get("error") or data.get("tool_response") or ""
    if isinstance(out, dict):
        if out.get("backgroundTaskId"):
            return None
        out = f"{out.get('stdout', '')}\n{out.get('stderr', '')}"
    tmp = os.environ.get("TEMP") or os.environ.get("TMPDIR") or "/tmp"
    mark = os.path.join(tmp, f"civbb-red-{who}")
    n = 0
    if RED.search(str(out)):
        try:
            with open(mark, encoding="utf-8") as f:
                n = int(f.read() or 0)
        except (OSError, ValueError):
            pass
        n += 1
    with open(mark, "w", encoding="utf-8") as f:
        f.write(str(n))
    return n


def notes(data):
    """What the hook has to say to the agent that made this call."""
    session, agent = data.get("session_id", "x"), data.get("agent_id")
    who = f"{session}-{agent}" if agent else session
    red = red_runs(data, who)
    if red and red % STRIKES == 0:
        yield (f"{red} cargo runs in a row were red. If they failed on the same problem, you are out of tries (ADR 0236): "
               "stop now and hand off as your rules say, without another attempt. If each was a different, expected step, go on.")
    transcript, limit = data.get("transcript_path", ""), LIMIT
    if agent:  # the transcript named is the coordinator's
        name = agent if agent.startswith("agent-") else f"agent-{agent}"
        transcript, limit = os.path.join(transcript.removesuffix(".jsonl"), "subagents", f"{name}.jsonl"), WORKER_LIMIT
    n = context_tokens(transcript, bool(agent))
    if n is None or n < limit or not once_per_step(f"context-{who}", (n - limit) // BAND):
        return
    head = f"Context is {n // 1000}k tokens (limit {limit // 1000}k). Every call re-reads all of it: "
    if agent:
        yield head + "read nothing new, finish what is nearly done, or hand off as your rules say (ADR 0236)."
    else:
        yield head + ("finish the current issue (or the chain of dependent ones), run the end-of-session protocol, and leave "
                      "the rest to a new session (ADR 0092).")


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
        text = "\n".join(notes(data))
        if text:
            event = data.get("hook_event_name", "PostToolUse")
            print(json.dumps({"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}}))
    elif mode == "statusline":
        n = context_tokens(data.get("transcript_path", ""))
        print(f"ctx {n // 1000 if n else 0}k/{LIMIT // 1000}k")


if __name__ == "__main__":
    main()
