"""Light versions of pieces for the world (viewer/far.js), without a window.

    python docs/vehicles/viewer/far.py sedan-sport house-georgian ...
    python docs/vehicles/viewer/far.py --world        every piece data/world.js names
    python docs/vehicles/viewer/far.py --all          every piece of the page

Writes data/light/<id>.js (three steps of detail for a distance), data/light/<id>.near.js
(the finest) and the tiles of walls and roofs once each in data/tiles/. A piece
whose light version is newer than its file is passed over; --again makes it anyway.
"""
import base64, json, os, re, shutil, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from shot import BROWSERS, PAGE, Line

DATA = PAGE.parent / 'data'
LIGHT = DATA / 'light'
# What the plant maker writes for a distance (docs/plants/GUIDE.md, --far and --card).
PLANTS = Path(os.environ.get('BHIPPI_PLANTS', 'D:/BhippiBuild/plants'))
START = '''(async()=>{const c=document.createElement('canvas');c.width=c.height=64;window.G=new BV.Gpu(c);
window.makeOne=async(id,own)=>{const e=window.VEHICLES.find((v)=>v.id===id);if(!e)return JSON.stringify({error:'no piece of that name'});try{const b=await BV.unpack(await BV.fetchPiece(e)),glb=await BV.readGlb(b),r=await BV.makeFar(G,glb,e);for(const i of glb.images)i.close();if(own){const read=(t)=>BV.readGlb(Uint8Array.from(atob(t),(c)=>c.charCodeAt(0)).buffer),two=BV.joined(await read(own[0]),await read(own[1])),f=await BV.makeFar(G,two,e);r.far=f.far;Object.assign(r.pics,f.pics);for(const k of ['l1','l2','l3'])r.say[k]=f.say[k];}return JSON.stringify(r);}catch(x){return JSON.stringify({error:x.message+' '+(x.stack||'').split('\\n').slice(1,3).join(' ')});}};return 1;})()'''


def ids_of_world():
    text = (DATA / 'world.js').read_text(encoding='utf-8')
    world = json.loads(text[text.index('{'):text.rindex('}') + 1])
    return list(dict.fromkeys([s['id'] for s in world.get('sets', [])] + [m['id'] for m in world.get('moving', [])]))


def make(ids, again=False):
    if not again:
        ids = [i for i in ids if not (LIGHT / f'{i}.js').exists() or (DATA / f'{i}.js').exists() and (LIGHT / f'{i}.js').stat().st_mtime < (DATA / f'{i}.js').stat().st_mtime]
    if not ids:
        print('nothing to do')
        return 0
    exe = next((b for b in BROWSERS if os.path.exists(b)), None)
    if not exe:
        raise SystemExit('No Edge or Chrome was found.')
    home = tempfile.mkdtemp(prefix='page-far-')
    p = subprocess.Popen([exe, '--headless=new', f'--user-data-dir={home}', '--remote-debugging-port=0', '--ignore-gpu-blocklist', '--mute-audio', '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--disable-sync', '--js-flags=--max-old-space-size=6000', '--window-size=200,200', 'about:blank'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    bad = 0
    try:
        end, port = time.time() + 30, None
        while not port:
            try:
                port = ((Path(home) / 'DevToolsActivePort').read_text().split() or [None])[0]
            except OSError:
                pass
            if not port and time.time() > end:
                raise SystemExit('The browser did not start.')
            time.sleep(0.05)
        page = None
        while not page:
            page = next((t for t in json.load(urllib.request.urlopen(f'http://127.0.0.1:{port}/json')) if t['type'] == 'page'), None)
        line = Line(page['webSocketDebuggerUrl'])
        line.s.settimeout(240)
        for d in ('Page', 'Runtime'):
            line.ask(d + '.enable')
        run = lambda js: line.ask('Runtime.evaluate', expression=js, awaitPromise=True, returnByValue=True)['result'].get('value')
        fresh = lambda: (line.ask('Page.navigate', url=PAGE.as_uri() + '?hold'), wait(run), run(START))

        def wait(run):
            end = time.time() + 40
            while run('document.title') != 'ready':
                if time.time() > end:
                    raise SystemExit('The page did not start.')
                time.sleep(0.05)
        fresh()
        (DATA / 'tiles').mkdir(exist_ok=True)
        LIGHT.mkdir(exist_ok=True)
        for n, i in enumerate(ids):
            t = time.time()
            if n and n % 12 == 0:
                fresh()
            own = [PLANTS / k / f'{i}.{k}.glb' for k in ('far', 'card')]
            own = json.dumps([base64.b64encode(f.read_bytes()).decode() for f in own]) if all(f.exists() for f in own) else 'null'
            r = json.loads(run(f'makeOne({json.dumps(i)},{own})') or '{"error":"nothing came"}')
            if 'error' in r:
                print(f'{i}: {r["error"]}', flush=True)
                bad = 1
                continue
            for k in ('near', 'far'):
                (LIGHT / f"{i}{'.near' if k == 'near' else ''}.js").write_text(f'window.vehicleData("{i}.{k}","{r[k]}");\n', encoding='utf-8')
            for k, v in r['pics'].items():
                f = DATA / 'tiles' / f'{k}.js'
                if not f.exists():
                    f.write_text(f'window.vehicleData("tile.{k}","{v}");\n', encoding='utf-8')
            s = r['say']
            print(f"{i}: {s['l0']} {s['l1']} {s['l2']} {s['l3']} triangles, off by {s['err']} m, {s['kb']} KB, {time.time() - t:.1f} s ({s['look']} + {s['cut']} ms)", flush=True)
        try:
            line.ask('Browser.close')
        except (OSError, RuntimeError):
            pass
    finally:
        try:
            p.wait(5)
        except subprocess.TimeoutExpired:
            if os.name == 'nt':
                subprocess.run(['taskkill', '/F', '/T', '/PID', str(p.pid)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            else:
                p.kill()
        for _ in range(20):
            shutil.rmtree(home, ignore_errors=True)
            if not os.path.exists(home):
                break
            time.sleep(0.1)
    return bad


if __name__ == '__main__':
    args = sys.argv[1:]
    names = [a for a in args if not a.startswith('--')]
    if '--world' in args:
        names += ids_of_world()
    if '--all' in args:
        text = (DATA / 'index.js').read_text(encoding='utf-8')
        names += re.findall(r'"id":\s*"([^"]+)"', text)
    if not names:
        raise SystemExit(__doc__)
    sys.exit(make(list(dict.fromkeys(names)), '--again' in args))
