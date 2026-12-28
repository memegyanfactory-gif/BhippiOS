"""calls.py [folder or live.txt ...]: every tool call of real talks, by tool: right, failed, and what the failed ones said."""
import json, sys, collections
from pathlib import Path
sys.stdout.reconfigure(encoding="utf8")
OUT = Path("D:/BhippiBuild/local-models/live")
files = [Path(a) for a in sys.argv[1:]] or [OUT / "live.txt"]
files = [f / "live.txt" if f.is_dir() else f for f in files]
def name(e):  # what was called through more_tools counts as itself
    title = e["title"].split(" ")[0] if e["kind"] == "other" else e["kind"]
    try: given = json.loads(e.get("input") or "{}")
    except ValueError: given = {}
    if title.endswith("more_tools"):
        return "more: " + str(given.get("name")) + ("" if given.get("arguments") else " (asks)")
    return title.removeprefix("bhippi_")
total = collections.Counter(); bad = []
for f in files:
    print(f"== {f.parent.name}")
    for line in f.read_text(encoding="utf8", errors="replace").splitlines():
        if not line.startswith("TURN "): continue
        turn = json.loads(line[5:]); events = turn.get("events", [])
        if not events: continue
        calls, ends, use = {}, {}, collections.Counter()
        for e in events:
            if e["t"] == "tool-start": calls[e["tool_call_id"]] = e
            elif e["t"] == "tool-end": ends[e["tool_call_id"]] = e
            elif e["t"] == "usage":
                for k in ("input_tokens", "output_tokens", "cache_tokens"): use[k] += e.get(k) or 0
            elif e["t"] == "error": print("   ERROR", json.dumps(e)[:300])
        seen, failed = collections.Counter(), 0
        for i, e in calls.items():
            end = ends.get(i); n = name(e); text = (end or {}).get("output") or ""
            ok = bool(end and end["ok"]) and not (n == "bash" and "Exit code: " in text[-20:] and "Exit code: 0" not in text[-20:])
            total[n, ok] += 1
            seen[n, e.get("input")] += 1
            if not ok: failed += 1; bad.append((f.parent.name, n, (e.get("input") or "")[:260], text[:420] if end else "never ended"))
        again = sum(c - 1 for c in seen.values())
        print(f"   {turn['took_s']:6.0f} s  {len(calls):2} calls, {failed} failed, {again} said twice | read {use['input_tokens']} new + {use['cache_tokens']} kept, wrote {use['output_tokens']} | {turn['say'][:70]}")
print("\nBy tool (right / failed):")
for n in sorted({n for n, _ in total}): print(f"   {n}: {total[n, True]} / {total[n, False]}")
print("\nFailed:")
for b in bad: print("  ", *b, sep="\n      ")
