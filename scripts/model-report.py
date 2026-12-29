"""Report on one chat of an open model, as one HTML page.

    python scripts/model-report.py --list
    python scripts/model-report.py --chat <id> --notes docs/model-runs/<x>.notes.json --out docs/model-runs/<x>.html

Numbers come from Bhippi's chats and OpenCode's own records, both opened
read-only, so a chat may be running. What cannot be counted (chapters, what
went wrong, how far each step got) is written by hand in the notes file.
"""
import argparse, base64, json, os, re, sqlite3, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
BHIPPI = Path(os.environ["APPDATA"]) / "BhippiOS" / "bhippi.db"
OPENCODE = Path.home() / ".local/share/opencode/opencode.db"


def ro(path):
    return sqlite3.connect(f"file:{path.as_posix()}?mode=ro", uri=True, timeout=20)


def short(text, most=170):
    text = re.sub(r"[A-Za-z]:\\Users\\[^\\\s\"']+", "~", str(text)).replace("\n", " ").strip()
    return text if len(text) <= most else text[: most - 1] + "…"


def about(name, state):
    """What a tool call was, in a few words."""
    given = state.get("input") or {}
    if not isinstance(given, dict):
        return short(given)
    name = name.replace("bhippi_", "")
    if name == "more_tools":
        name, given = given.get("name", name), given.get("arguments") or {}
        if not isinstance(given, dict):
            given = {}
    what = given.get("command") or given.get("path") or given.get("filePath") or given.get("pattern") \
        or given.get("topic") or given.get("url") or given.get("name") or ""
    if given.get("path") or given.get("filePath"):
        what = re.split(r"[\\/]", str(what))[-1]
    if name == "game_run" and given.get("frames"):
        what = f"{given['frames']} frames"
    return short(f"{name} {what}".strip(), 120)


def said(state):
    parts = state.get("content") or []
    text = " ".join(p.get("text", "") for p in parts if isinstance(p, dict))
    error = state.get("error")
    if error:
        text = error.get("message", "") if isinstance(error, dict) else str(error)
    return text


def failed(state):
    text = said(state)
    return state.get("status") == "error" or bool(re.search(
        r'"ok": false|"clean": false|CategoryInfo|FullyQualifiedErrorId|Traceback \(most recent', text))


def gather(chat, until=None):
    db = ro(BHIPPI)
    row = db.execute(
        "select planet_name, model, status, native_session_id from chats where id=? and agent_id='open-models'",
        (chat,)).fetchone()
    if not row:
        raise SystemExit("no open model's chat with that id (see --list)")
    name, model, status, session = row
    prompt = db.execute("select payload, ts from events where chat_id=? and type='user-message' order by seq limit 1",
                        (chat,)).fetchone()
    t0 = prompt[1]
    asked = json.loads(prompt[0])["text"]
    messages = db.execute("select count(*) from events where chat_id=? and type='user-message'", (chat,)).fetchone()[0]
    sessions = [json.loads(p)["native_session_id"] for p, in db.execute(
        "select payload from events where chat_id=? and type='session-ready' order by seq", (chat,))]
    if session and session not in sessions:
        sessions.append(session)
    tasks = [{"at": ts - t0, "items": json.loads(p)["items"]} for p, ts in db.execute(
        "select payload, ts from events where chat_id=? and type='plan-update' order by seq", (chat,))]

    oc = ro(OPENCODE)
    replies, squeezes = [], []
    for sid in dict.fromkeys(sessions):
        for mid, kind, data in oc.execute(
                "select id, type, data from session_message where session_id=? order by seq", (sid,)):
            data = json.loads(data)
            when = data.get("time", {})
            if kind == "compaction":
                squeezes.append({"at": when.get("created", t0) - t0, "end": (when.get("completed") or 0) - t0,
                                 "status": data.get("status"), "why": data.get("reason")})
            if kind != "assistant" or not when.get("completed"):
                continue
            if until and when["completed"] - t0 > until:
                continue
            used = data.get("tokens") or {}
            if not used.get("output"):
                continue  # refused by the server: nothing was answered
            cache = (used.get("cache") or {}).get("read", 0)
            first = when.get("firstToken") or when["completed"]
            reply = {"at": when["created"] - t0, "first": first - t0, "end": when["completed"] - t0,
                     "in": used.get("input", 0), "out": used.get("output", 0) + used.get("reasoning", 0),
                     "cache": cache, "finish": data.get("finish"), "think": 0, "thought": "", "say": "", "tools": []}
            think_from = think_to = None
            for ptype, pdata in oc.execute(
                    "select type, data from session_part where session_id=? and message_id=? order by ordinal", (sid, mid)):
                p = json.loads(pdata)
                if ptype == "reasoning":
                    pt = p.get("time", {})
                    think_from = think_from or pt.get("created")
                    think_to = pt.get("completed")
                    reply["thought"] += p.get("text", "")
                elif ptype == "text":
                    if think_to:
                        think_to = min(think_to, p.get("time", {}).get("created") or think_to)
                    reply["say"] += p.get("text", "")
                elif ptype == "tool":
                    st, pt = p.get("state", {}), p.get("time", {})
                    # OpenCode ends a thought with the answer; it ended where the call began.
                    if think_to:
                        think_to = min(think_to, pt.get("created") or think_to)
                    reply["tools"].append({"name": p["name"].replace("bhippi_", ""), "what": about(p["name"], st),
                                           "bad": failed(st), "said": short(said(st), 260) if failed(st) else "",
                                           "ms": max(0, (pt.get("completed") or 0) - (pt.get("ran") or pt.get("completed") or 0))})
            if think_from and think_to:
                reply["think"] = max(0, think_to - think_from)
            reply["chars"] = len(reply["thought"])
            reply["thought"] = short(reply["thought"], 300)
            reply["say"] = short(reply["say"], 300)
            replies.append(reply)
    if not replies:
        raise SystemExit("OpenCode has no finished reply for this chat yet")
    end = max([r["end"] for r in replies])
    if until:
        squeezes = [s for s in squeezes if s["at"] <= until]
    return {"name": name, "model": (model or "").split("/")[-1], "running": status == "running", "prompt": asked,
            "messages": messages, "tasks": tasks, "replies": replies, "squeezes": squeezes,
            "start": t0, "end": end, "made": int(time.time() * 1000)}


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--list", action="store_true")
    args.add_argument("--chat")
    args.add_argument("--notes")
    args.add_argument("--out")
    args.add_argument("--until", type=float, help="only the first so many minutes")
    a = args.parse_args()
    if a.list or not a.chat:
        for r in ro(BHIPPI).execute("select id, planet_name, model, status, datetime(created_at/1000,'unixepoch','localtime')"
                                    " from chats where agent_id='open-models' order by created_at desc limit 20"):
            print(*r, sep="  ")
        return
    data = gather(a.chat, a.until and a.until * 60000)
    notes = json.loads(Path(a.notes).read_text(encoding="utf8")) if a.notes else {}
    for shot in notes.get("pictures", []):
        file = Path(a.notes).parent / shot["file"]
        shot["src"] = "data:image/jpeg;base64," + base64.b64encode(file.read_bytes()).decode()
    page = (HERE / "model-report.html").read_text(encoding="utf8")
    text = json.dumps({"run": data, "notes": notes}, ensure_ascii=False).replace("</", "<\\/")
    out = Path(a.out or f"docs/model-runs/{data['model']}.html")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(page.replace("/*DATA*/null", text), encoding="utf8", newline="\n")
    r = data["replies"]
    print(f"{out}: {len(r)} replies, {sum(x['out'] for x in r)} written, {sum(x['in'] for x in r)} read, "
          f"{sum(x['cache'] for x in r)} reused, {(data['end'])/60000:.1f} min")


if __name__ == "__main__":
    main()
