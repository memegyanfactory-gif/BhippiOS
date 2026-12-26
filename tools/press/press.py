"""Presses every button of Bhippi in demo windows and reports what breaks.

    python tools/press/press.py build           make the copy and build it
    python tools/press/press.py run [screen..]  press (all screens by default)
    python tools/press/press.py report          crashes, hangs, buttons that did nothing

The copy lives in D:/BhippiBuild/press (BHIPPI_PRESS_DIR): this source, with
gpui changed to list what listens for the mouse (gpui_patch.py). The runs
use demo data and throwaway home folders, with BHIPPI_HANDS_TIED set: no
browser, folder, dialog, key store or clipboard of the user's is touched.
"""
import collections, json, os, re, shutil, subprocess, sys, threading, time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
BASE = Path(os.environ.get("BHIPPI_PRESS_DIR", "D:/BhippiBuild/press"))
SRC, OUT = BASE / "src", BASE / "out"
EXE = BASE / "target/debug/bhippi.exe"
AT_ONCE = int(os.environ.get("BHIPPI_PRESS_AT_ONCE", "4"))
SECS = int(os.environ.get("BHIPPI_PRESS_SECS", "200"))

CHATS = """panes home home-draft welcome first-run mix-bar mix-tree mix-tree-pinned mix-twelve mix-six mix-dense-ask
mix-more mix-named mix-picker mix-new-account mix-archived models modes claude picker-unavailable layout-multi layout-docked
layout-multi-rail layout-multi-terminal sidebar-full sidebar-rail sidebar-collapsed sidebar-states sidebar-mode-rail
sidebar-search sidebar-remove sidebar-chat-menu
sidebar-mode-full overview tasks-all tasks-team chat-rich chat-steps chat-tasks chat-plan-live chat-failed chat-qp-off
chat-qp-waiting chat-qp-empty chat-qp chat-qp-review chat-qp-paused chat-qp-done chat-qp-menu chat-qp-split mix-dense-qp mix-dense-qp-menu
chat-file-cards chat-file-view chat-file-view-diff chat-image-thumbs image-viewer chat-landing chat-widgets chat-permissions
chat-signed-out chat-not-installed chat-apps-headless chat-working chat-activity harness-notices composer-attachments
composer-long composer-mention composer-slash composer-queue composer-dictating message-actions edit-message rewind-menu
rewind-confirm subchat-tree subchat-folded subchat-dialog subagents subagents-commands plan-card question-card question-long
approval approval-rule approval-long approval-delete-chat approval-delete-archived apps-approval apps-approval-send
computer-stopped computer-banner handoff handoff-search handoff-existing handoff-card handoff-source handoff-report
brief-card delete-chat delete-chat-unsaved missing-worktree remove-worktree remove-worktree-stale archived-chats
archived-chats-confirm palette palette-query new-menu add-menu app-menu filter-menu machine-menu agents avatar-picker
new-project icon-picker icon-picker-row error-toast bypass-confirm update-badge usage usage-limits budget budget-reached
load-card right-cards env-worktrees topbar widgets workspaces organize panels-2 panels-3 panels-4 session-pr peer-notice
picture-png picture-gif picture-zoom picture-alpha tour-1 tour-6 picture-svg picture-exr
picture-exr-layers picture-dds picture-damaged picture-unsupported picture-side download-bar site-prompt status""".split()
SETTINGS = """general reset search about accounts agents allow-rules archived browser bypass chats computer computer-any
engine feedback git github harness keyboard keyboard-record mcp memory mobile models notifications orchestrator permissions
pet phone privacy projects provider-detail providers secrets subchats terminal updates updates-notes updates-ready voice
voice-devices voice-model voice-personality voice-sounds voice-wake""".split()
PANES = """session diff diff-split diff-search files files-md-code files-long code code-agents terminal terminal-missing
claude-voice dev-server browser browser-marker browser-offline editor-find editor-problems editor-wrap editor-close
editor-conflict editor-quickopen editor-menu editor-comment editor-attach editor-autosave""".split()
ENGINE = """pane-game pane-game-empty pane-game-examples pane-game-failed pane-game-inspector pane-game-tree
pane-game-content pane-game-prefab pane-game-held pane-game-hud pane-game-daylight pane-game-daylight-materials model-block
paint-clay nodes-graph nodes-node nodes-add nodes-close nodes-damaged nodes-terrain draw-sprite draw-tiles draw-shape
draw-ground draw-damaged viewer-model viewer-gltf viewer-fbx-anim viewer-files viewer-large viewer-untextured
pane-game-device pane-game-editor pane-game-error pane-game-hud-phone pane-game-hud-text pane-game-library
pane-game-library-item pane-game-menu-create pane-game-menu-object pane-game-menu-views pane-game-more pane-game-plan
pane-game-playing pane-game-views pane-game-inspector-error pane-game-inspector-mesh""".split()
PHONE = """pane-mobile pane-mobile-picker pane-mobile-picker-search pane-mobile-picker-custom pane-mobile-sheet
pane-mobile-sheet-landscape pane-mobile-iphone-14-landscape pane-mobile-pixel-fold-open pane-mobile-setup
pane-mobile-setup-license pane-mobile-setup-missing pane-mobile-big""".split()
VOICE = """orchestrator orchestrator-pill orchestrator-bar orchestrator-answer orchestrator-working orchestrator-review
orchestrator-docked voice-listening voice-conversation voice-thinking voice-speaking voice-ended voice-gist""".split()
SCREENS = CHATS + ["settings-" + s for s in SETTINGS] + ["pane-" + p for p in PANES] + ENGINE + PHONE + VOICE


def build():
    SRC.mkdir(parents=True, exist_ok=True)
    listed = subprocess.run(["git", "ls-files", "-z", "-c", "-o", "--exclude-standard"], cwd=REPO,
                            capture_output=True, check=True).stdout.decode().split("\0")
    keep = set()
    for name in filter(None, listed):
        a, b = REPO / name, SRC / name
        if not a.is_file():
            continue
        keep.add(b)
        if b.is_file() and b.stat().st_mtime == a.stat().st_mtime and b.stat().st_size == a.stat().st_size:
            continue
        b.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(a, b)
    for b in (p for d in ("app", "crates") for p in (SRC / d).rglob("*.rs")):
        if b not in keep:
            b.unlink()
    text = (REPO / "Cargo.toml").read_text(encoding="utf8")
    text = text.replace('gpui = { path = "vendor/gpui" }', 'gpui = { path = "../gpui" }')
    if (SRC / "Cargo.toml").read_text(encoding="utf8") != text:
        (SRC / "Cargo.toml").write_text(text, encoding="utf8", newline="\n")
    if not (BASE / "gpui/src").is_dir():
        subprocess.run([sys.executable, str(Path(__file__).with_name("gpui_patch.py")), str(BASE / "gpui")], check=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(BASE / "target"))
    env.setdefault("CARGO_BUILD_JOBS", "6")
    return subprocess.run(["cargo", "build", "--offline", "-p", "bhippi", "-p", "bhippi-fake-agent", "-p", "bhippi-player",
                           "--features", "bhippi/press"], cwd=SRC, env=env).returncode


def env_for(screen, home):
    e = dict(os.environ)
    for k in ("ANTHROPIC_API_KEY", "OPENAI_API_KEY", "GEMINI_API_KEY", "GITHUB_TOKEN", "GH_TOKEN", "ANDROID_HOME", "ANDROID_SDK_ROOT"):
        e.pop(k, None)
    for k, d in {"USERPROFILE": "", "HOME": "", "APPDATA": "AppData/Roaming", "LOCALAPPDATA": "AppData/Local",
                 "TEMP": "Temp", "TMP": "Temp"}.items():
        p = home / d
        p.mkdir(parents=True, exist_ok=True)
        e[k] = str(p)
    root = e.get("SystemRoot", r"C:\Windows")
    git = shutil.which("git")
    e["PATH"] = os.pathsep.join([root + r"\System32", root, root + r"\System32\WindowsPowerShell\v1.0", str(Path(git).parent)])
    dead = "http://127.0.0.1:9"
    e.update(HTTP_PROXY=dead, HTTPS_PROXY=dead, BHIPPI_OFFLINE="1", BHIPPI_HANDS_TIED="1", BHIPPI_SMOKE_SHOW=screen,
             WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--proxy-server=127.0.0.1:9",
             BHIPPI_SMOKE_HOLD_MS="300", BHIPPI_PRESS=str(OUT / f"{screen}.jsonl"), BHIPPI_PRESS_SECS=str(SECS),
             RUST_BACKTRACE="1", GIT_CONFIG_GLOBAL=str(home / "gitconfig"))
    (home / "gitconfig").write_text("[user]\nname = Demo\nemail = demo@example.invalid\n[init]\ndefaultBranch = main\n")
    return e


def tail(log):
    try:
        lines = log.read_text(encoding="utf8").splitlines()
        return json.loads(lines[-1]) if lines else {}
    except (OSError, ValueError):
        return {}


def known(screen):
    """The buttons that two other screens have had pressed: not again here."""
    n = collections.Counter()
    for f in OUT.glob("*.jsonl"):
        if ".bad." not in f.name and f.stem != screen:
            n.update({("R " if v["e"] == "right" else "") + v["key"] for v in lines(f) if v.get("e") in ("press", "right")})
    out = OUT / f"{screen}.skip"
    out.write_text("\n".join(k for k, c in n.items() if c >= 2), encoding="utf8", newline="\n")
    return out


def lines(f):
    try:
        text = f.read_text(encoding="utf8", errors="replace")
    except FileNotFoundError:
        return  # another presser is just starting that screen again
    for line in text.splitlines():
        try:
            yield json.loads(line)
        except ValueError:
            pass  # still being written


def one(screen, tries=6):
    """Presses one screen; after a crash or a hang it goes on past the button."""
    log, bad = OUT / f"{screen}.jsonl", OUT / f"{screen}.bad.jsonl"
    log.unlink(missing_ok=True), bad.unlink(missing_ok=True)
    note, more = "", False
    for n in range(tries):
        home = BASE / "home" / f"{screen}-{n}"
        skip = known(screen)
        err = OUT / f"{screen}.{n}.txt"
        with open(err, "w", encoding="utf8") as f:
            p = subprocess.Popen([str(EXE), "--smoke"], cwd=SRC, env=dict(env_for(screen, home), BHIPPI_PRESS_SKIP=str(skip)), stdout=f, stderr=f)
            began = moved = time.time()
            size, hung = log.stat().st_size if log.exists() else 0, False
            first = size
            while p.poll() is None:
                time.sleep(0.5)
                now = log.stat().st_size if log.exists() else 0
                if now != size:
                    size, moved = now, time.time()
                if time.time() - moved > (240 if size == first else 45) or time.time() - began > SECS + 400:
                    hung = True
                    subprocess.run(["taskkill", "/F", "/T", "/PID", str(p.pid)], capture_output=True)
                    p.wait()
        shutil.rmtree(home, ignore_errors=True)
        last = tail(log)
        text = err.read_text(encoding="utf8", errors="replace")
        if last.get("e") == "end":
            note = f"{last['presses']} pressed, {last['left']} left"
            if last["left"] and not more and last["presses"] > 5:
                more = True
                continue
            break
        why = "hang" if hung else f"exit {p.returncode}"
        panic = re.search(r"panicked at ([^\n]+)\n?([^\n]*)", text)
        with open(bad, "a", encoding="utf8") as f:
            f.write(json.dumps({"why": why, "after": last, "panic": panic and " ".join(panic.groups()), "log": err.name}) + "\n")
        note = f"{why} after {last.get('key', 'nothing')} {panic.group(1) if panic else ''}"
        if not last or last.get("e") == "start":
            break
    print(f"{screen}: {note}", flush=True)


def run(screens):
    OUT.mkdir(parents=True, exist_ok=True)
    if os.environ.get("BHIPPI_PRESS_GO_ON"):
        screens = [s for s in screens if tail(OUT / f"{s}.jsonl").get("e") != "end"]
    todo, lock = collections.deque(screens), threading.Lock()

    def work():
        while True:
            with lock:
                if not todo:
                    return
                s = todo.popleft()
            try:
                one(s)
            except Exception as e:  # one bad screen must not end this presser
                print(f"{s}: presser failed: {e!r}", flush=True)

    crew = [threading.Thread(target=work) for _ in range(AT_ONCE)]
    [t.start() for t in crew], [t.join() for t in crew]
    report()


def report():
    pressed, dead, slow, broken = set(), collections.defaultdict(set), {}, collections.defaultdict(set)
    for f in sorted(OUT.glob("*.jsonl")):
        name = f.name.split(".")[0]
        for v in lines(f):
            if ".bad." in f.name:
                broken[(v["why"], v["panic"] or "", (v["after"] or {}).get("key", ""))].add(name)
            elif v["e"] == "press":
                pressed.add(v["key"])
            elif v["e"] == "did":
                if v["same"] and v["moved"] is not None and v["moved"] < 40:
                    dead[v["key"]].add(name)
                if v["ms"] > 150:
                    slow[v["key"]] = max(slow.get(v["key"], 0), v["ms"])
    print(f"\n{len(pressed)} different buttons pressed on {len(list(OUT.glob('*[!d].jsonl')))} screens")
    print(f"\nCRASHES AND HANGS ({len(broken)})")
    for (why, panic, key), where in sorted(broken.items()):
        print(f"- {why} | {panic} | {key} | {', '.join(sorted(where))}")
    print(f"\nSLOW ({len(slow)})")
    for k, ms in sorted(slow.items(), key=lambda x: -x[1]):
        print(f"- {ms} ms {k}")
    print(f"\nDID NOTHING VISIBLE ({len(dead)})")
    for k, where in sorted(dead.items()):
        print(f"- {k} | {', '.join(sorted(where)[:3])}")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf8")
    what = sys.argv[1] if len(sys.argv) > 1 else "report"
    if what == "build":
        sys.exit(build())
    elif what == "run":
        run(sys.argv[2:] or SCREENS)
    else:
        report()
