"""What filled a session's context: characters by tool, and the largest results. Usage: context_use.py <transcript.jsonl>"""
import collections, json, sys

def size(c):
    if isinstance(c, str): return len(c)
    if isinstance(c, list): return sum(len(b.get("text", "")) for b in c if isinstance(b, dict))
    return 0

calls, by, big, first, last = {}, collections.Counter(), [], None, None
for line in open(sys.argv[1], encoding="utf-8"):
    try: m = json.loads(line)
    except ValueError: continue
    if m.get("isSidechain") or not m.get("timestamp"): continue  # a compaction leaves copies without a time
    msg = m.get("message") or {}
    u = msg.get("usage")
    if u:
        last = sum(u.get(k) or 0 for k in ("input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"))
        first = first or last
    for b in msg.get("content") if isinstance(msg.get("content"), list) else []:
        if b.get("type") == "tool_use":
            i = b["input"]
            calls[b["id"]] = i.get("description") or i.get("file_path") or b["name"]
            by["written by me"] += len(json.dumps(i, ensure_ascii=False))
        elif b.get("type") == "tool_result":
            n = size(b.get("content"))
            by["tool results"] += n
            by["pictures (a count)"] += sum(p.get("type") == "image" for p in b["content"]) if isinstance(b.get("content"), list) else 0
            big.append((n, calls.get(b.get("tool_use_id"), "?")))
print("tokens at first call", first, "now", last)
print(dict(by), "characters")
for n, what in sorted(big, reverse=True)[:14]: print(n, what[:90])
