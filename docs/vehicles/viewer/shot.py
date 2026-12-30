"""Pictures of the vehicle viewer, without a window and without a sound.

    python docs/vehicles/viewer/shot.py out.png "id=gt&view=front34" [width height]
    python docs/vehicles/viewer/shot.py a.png "id=gt" b.png "id=gt&view=side" ... [width height]

The words after the picture's name are the page's own: id, with (a second
vehicle beside it), view (front34, side, front, rear, rear34, top, low34,
high34, wheel, paint, cabin, or yaw,pitch,distance,x,y,z,lens), mode, env
(studio, light, sunset, sunny, cloudy, night), ev (brighter or darker, in
stops), mud, dust, scratches, dents, water, wet, steer, color. spin=1.5 are the
metres driven: wheels and tracks stand as they do then; twist=0.3 lets the right
track run so much further and the left one less. sea=0 stands a boat on the
floor, lift=2 raises an aircraft by two metres, pose=turret:40,gun:12 moves
parts by their node or their name (degrees, metres, turns; both sides at once
without _l or _r), engine=0..1 is the engine. The lamps:
lights=off|day|low|high, brake=1, reverse=1, fog=1, turn=left|right|hazard
with phase=0..1, the moment of its flash (lit up to 0.55, running outwards up
to 0.3), flash=1 for emergency lights (phase is the moment in their round). Several pictures in one call share one browser and are much quicker.
Several calls may run at once. Uses only what Python and Edge (or Chrome) bring along.
"""
import base64, json, os, socket, struct, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

PAGE = Path(__file__).resolve().parent.parent / 'index.html'
BROWSERS = [r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe', r'C:\Program Files\Microsoft\Edge\Application\msedge.exe', r'C:\Program Files\Google\Chrome\Application\chrome.exe',
            '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge', '/usr/bin/google-chrome', '/usr/bin/chromium']


class Line:
    """The browser's own line for tools: JSON over a web socket."""

    def __init__(self, url):
        host, path = url[5:].split('/', 1)
        name, port = host.split(':')
        self.s = socket.create_connection((name, int(port)), 30)
        self.s.settimeout(120)
        key = base64.b64encode(os.urandom(16)).decode()
        self.s.sendall(f'GET /{path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n'.encode())
        got = b''
        while b'\r\n\r\n' not in got:
            got += self.s.recv(1)
        self.n = 0
        self.log = []

    def take(self, n):
        out = bytearray()
        while len(out) < n:
            b = self.s.recv(min(1 << 20, n - len(out)))
            if not b:
                raise OSError('the browser closed the line')
            out += b
        return bytes(out)

    def read(self):
        out = b''
        while True:
            a, b = self.take(2)
            n = b & 127
            if n == 126:
                n = struct.unpack('>H', self.take(2))[0]
            elif n == 127:
                n = struct.unpack('>Q', self.take(8))[0]
            data = self.take(n)
            if a & 15 in (0, 1, 2):
                out += data
            if a & 128 and a & 15 in (0, 1, 2):
                return json.loads(out)

    def ask(self, method, **params):
        self.n += 1
        data = json.dumps({'id': self.n, 'method': method, 'params': params}).encode()
        mask = os.urandom(4)
        n = len(data)
        head = bytes([129, 128 | n]) if n < 126 else bytes([129, 254]) + struct.pack('>H', n) if n < 65536 else bytes([129, 255]) + struct.pack('>Q', n)
        self.s.sendall(head + mask + bytes(c ^ mask[i & 3] for i, c in enumerate(data)))
        while True:
            m = self.read()
            if m.get('id') == self.n:
                if 'error' in m:
                    raise RuntimeError(m['error']['message'])
                return m['result']
            if m.get('method') == 'Runtime.exceptionThrown':
                d = m['params']['exceptionDetails']
                self.log.append((d.get('exception') or {}).get('description') or d.get('text'))
            elif m.get('method') == 'Runtime.consoleAPICalled' and m['params']['type'] in ('error', 'warning', 'assert'):
                self.log.append(' '.join(str(a.get('value') or a.get('description')) for a in m['params']['args']))
            elif m.get('method') == 'Log.entryAdded' and m['params']['entry']['level'] == 'error':
                self.log.append(m['params']['entry']['text'])


def turn(places=int(os.environ.get('BHIPPI_BROWSERS', 2))):
    """Waits for one of the places: more browsers at once and the PC's own screen lags."""
    files = [open(Path(tempfile.gettempdir()) / f'bhippi-browser-{i}.lock', 'w') for i in range(max(places, 1))]
    while True:
        for i, f in enumerate(files):
            try:
                if os.name == 'nt':
                    import msvcrt
                    msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
                else:
                    import fcntl
                    fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
                return i, f
            except OSError:
                pass
        time.sleep(0.2)


def shots(jobs, w=1600, h=900, angle='d3d11' if os.name == 'nt' else 'default', wait=float(os.environ.get('BHIPPI_WAIT', 60)), before=None):
    exe = next((b for b in BROWSERS if os.path.exists(b)), None)
    if not exe:
        raise SystemExit('No Edge or Chrome was found.')
    # Each place keeps its own folder: what the graphics card has compiled once is
    # there the next time, and the same picture is ten times quicker.
    nth, place = turn()
    home = Path(tempfile.gettempdir()) / f'bhippi-browser-{nth}'
    home.mkdir(exist_ok=True)
    (home / 'DevToolsActivePort').unlink(missing_ok=True)
    p = subprocess.Popen([exe, '--headless=new', f'--user-data-dir={home}', '--remote-debugging-port=0', f'--use-angle={angle}', '--ignore-gpu-blocklist', '--mute-audio', '--no-first-run', '--no-default-browser-check',
                          '--disable-extensions', '--disable-sync', '--hide-scrollbars', '--force-device-scale-factor=1', f'--window-size={w},{h}', 'about:blank'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    bad = 0
    try:
        port_file = Path(home) / 'DevToolsActivePort'
        end = time.time() + 30
        port = None
        while not port:
            # The browser may still be writing the file.
            try:
                port = (port_file.read_text().split() or [None])[0]
            except OSError:
                port = None
            if not port:
                if time.time() > end:
                    raise SystemExit('The browser did not start.')
                time.sleep(0.05)
        page = None
        while not page:
            page = next((t for t in json.load(urllib.request.urlopen(f'http://127.0.0.1:{port}/json')) if t['type'] == 'page'), None)
        line = Line(page['webSocketDebuggerUrl'])
        for d in ('Page', 'Runtime', 'Log'):
            line.ask(d + '.enable')
        line.ask('Emulation.setDeviceMetricsOverride', width=w, height=h, deviceScaleFactor=1, mobile=False)
        run = lambda js: line.ask('Runtime.evaluate', expression=js, awaitPromise=True, returnByValue=True)['result'].get('value')
        for i, (out, query) in enumerate(jobs):
            t = time.time()
            if i == 0:
                line.ask('Page.navigate', url=PAGE.as_uri() + '?ui=0&' + query)
            else:
                run(f'BV.go({json.dumps(query)}).then(()=>1)')
            title = ''
            while time.time() < t + wait:
                title = run('document.title') or ''
                if title == 'ready' or title.startswith('error'):
                    break
                time.sleep(0.04)
            if title != 'ready':
                bad = 1
                print(f'{out}: {title or "nothing came"}', file=sys.stderr)
            if before:
                before(run)
            Path(out).write_bytes(base64.b64decode(line.ask('Page.captureScreenshot', format='png')['data']))
            print(f'{out}  {time.time() - t:.1f} s')
        for text in dict.fromkeys(line.log):
            print('page:', text, file=sys.stderr)
            bad = 1
        try:
            line.ask('Browser.close')
        except (OSError, RuntimeError):
            pass
    finally:
        try:
            p.wait(5)
        except subprocess.TimeoutExpired:
            # Its helpers go with it, also on a busy computer.
            if os.name == 'nt':
                subprocess.run(['taskkill', '/F', '/T', '/PID', str(p.pid)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            else:
                p.kill()
            try:
                p.wait(20)
            except subprocess.TimeoutExpired:
                pass
        place.close()
    return bad


if __name__ == '__main__':
    args = sys.argv[1:]
    size = [1600, 900]
    if len(args) >= 4 and args[-1].isdigit() and args[-2].isdigit():
        size = [int(args[-2]), int(args[-1])]
        args = args[:-2]
    if not args or len(args) % 2:
        raise SystemExit(__doc__)
    sys.exit(shots(list(zip(args[::2], args[1::2])), *size))
