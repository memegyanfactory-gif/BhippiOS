"""live.py [messages.json]: a real talk with Qwen4 in the app's throwaway profile, beside the user's server."""
import io, sys, os, json, subprocess, tempfile, time
from pathlib import Path
sys.stdout.reconfigure(encoding='utf8')
HERE = Path(__file__).parent; OUT = Path(os.environ.get("CARGO_TARGET_DIR", "D:/BhippiBuild/local-models")) / "live"; OUT.mkdir(parents=True, exist_ok=True)
proj = Path(os.environ.get("LIVE_DIR") or tempfile.mkdtemp(prefix="lm-live-"))
if not os.environ.get("LIVE_DIR"):  # LIVE_DIR: a folder of your own, left as it is
    (proj / "calc.py").write_text("def add(a, b):\n    return a - b\n\ndef mul(a, b):\n    return a * b\n")
    (proj / "test_calc.py").write_text("from calc import add, mul\nassert add(2, 3) == 5\nassert mul(2, 3) == 6\nprint('ok')\n")
    (proj / "notes.txt").write_text("".join(f"line {i}: nothing here\n" for i in range(1500 if "find" in str(sys.argv) else 12)) + "the secret word is PELICAN\n")
    subprocess.run("git init -q && git add . && git -c user.name=Demo -c user.email=demo@example.invalid commit -qm start", shell=True, cwd=proj)
says = json.load(open(sys.argv[1])) if len(sys.argv) > 1 else ["Say hello in five words."]
e = dict(os.environ, BHIPPI_OFFLINE="0" if os.environ.get("BHIPPI_SMOKE_GET") else "1", BHIPPI_HANDS_TIED="1", BHIPPI_MODEL_PORTS_UP="700", BHIPPI_SMOKE_HOLD_MS="300",
         BHIPPI_SMOKE_SAY=json.dumps(says), BHIPPI_SMOKE_SAY_IN=str(proj))
import shutil
NAME = os.environ.get("LIVE_NAME")  # keeps this run in a folder of its own, for calls.py
if NAME: OUT = OUT / "runs" / NAME; OUT.mkdir(parents=True, exist_ok=True)
for d in ("live-shots", "live-req"):
    shutil.rmtree(OUT / d, ignore_errors=True); (OUT / d).mkdir()
e.update(BHIPPI_SMOKE_SAY_SHOTS=(OUT / "live-shots").as_posix(), BHIPPI_MODEL_REQUESTS=str(OUT / "live-req"), BHIPPI_SMOKE_SIZE="1100x760", BHIPPI_SMOKE_THEME="dark")
r = subprocess.run(["D:/BhippiBuild/local-models/debug/bhippi.exe", "--smoke"], env=e, cwd=proj, capture_output=True, text=True, errors="replace", timeout=float(os.environ.get("LIVE_LIMIT", 900)))
(OUT / "live.txt").write_text(r.stdout + "\n--- err\n" + r.stderr, encoding="utf8")
print("exit", r.returncode, "in", proj)
for l in r.stdout.splitlines():
    if not l.startswith("TURN "): continue
    t = json.loads(l[5:])
    ev = t.pop("events", [])
    print(json.dumps(t)[:700])
    for x in ev:
      if x["t"] not in ("thinking-delta","message-delta","status"): print("   ", json.dumps(x)[:330])
