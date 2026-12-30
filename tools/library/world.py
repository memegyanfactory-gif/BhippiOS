"""Lays out the ready-made world from the pieces of the library and nothing else:
a harbour town with its streets, an airfield, an army camp, a building site, a
farm, a launch site and the open sea.

    python tools/library/world.py            writes docs/vehicles/data/world.js, and the
                                             world of the project template "Ready World"
    python tools/library/world.py --all      also names pieces that have no light version yet

Metres and degrees; y up, x east, z south; yaw 0 looks south. See "World" in
docs/vehicles/CONTRACT.md. Pieces without a light version (viewer/far.py) are
left out, so it can be run again and again while more of them are made.
"""
import json, math, random, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / 'docs/vehicles/data'
LIGHT = DATA / 'light'
TOWN = ROOT / 'crates/bhippi-game/templates/world/world/town.json'
ALL = '--all' in sys.argv
R = random.Random(7)

SIZE = 1600            # the ground, both ways
STEP = 10
H = 3.0                # the town stands so high above the sea
QUAY = 300             # the water's edge in the south
XS = ZS = [-200, -100, 0, 100, 200]
HALF = 5.75            # half a street with its footways
LANE = 1.75

cards = {}
for f in DATA.glob('*.card.json'):
    c = json.loads(f.read_text(encoding='utf-8'))
    facts = c.get('facts') or {}
    if isinstance(facts, str):
        facts = json.loads(facts)
    cards[f.name[:-10]] = (c.get('section', 'vehicles'), c.get('category'), facts.get('size_m') or [4, 2, 4])

sets, moving, paint, missing, taken = {}, [], [], set(), []


def there(id):
    if id in cards and (ALL or (LIGHT / f'{id}.js').exists()):
        return True
    missing.add(id)
    return False


def size(id):
    return cards[id][2] if id in cards else [4, 2, 4]


def of(category):
    return sorted(i for i, c in cards.items() if c[0] == 'vehicles' and c[1] == category)


def put(id, x, z, yaw=0, y=None, scale=None, colour=None):
    if not there(id):
        return False
    a = [round(x, 2), None if y is None else round(y, 3), round(z, 2), round(yaw % 360, 1)]
    if scale is not None or colour:
        a.append(round(scale or 1, 3))
    if colour:
        a.append(colour)
    sets.setdefault(id, []).append(a)
    return True


def turned(id, yaw):
    """How wide (x) and deep (z) a piece is as it stands."""
    w, _, d = size(id)
    s, c = abs(math.sin(math.radians(yaw))), abs(math.cos(math.radians(yaw)))
    return w * c + d * s, w * s + d * c


def room(x, z, w, d, gap=0.4):
    r = (x - w / 2 - gap, z - d / 2 - gap, x + w / 2 + gap, z + d / 2 + gap)
    return all(r[2] <= t[0] or r[0] >= t[2] or r[3] <= t[1] or r[1] >= t[3] for t in taken)


def claim(id, x, z, yaw=0, gap=0.4, **more):
    """Puts a piece where nothing else stands."""
    if not there(id):
        return False
    w, d = turned(id, yaw)
    if not room(x, z, w, d, gap):
        return False
    taken.append((x - w / 2, z - d / 2, x + w / 2, z + d / 2))
    return put(id, x, z, yaw, **more)


def ground(kind, **shape):
    paint.append({'kind': kind, **shape})


def rect(kind, x0, z0, x1, z1):
    ground(kind, rect=[x0, z0, x1, z1])


# ---------------------------------------------------------------- the ground
def ease(a, b, x):
    t = min(1, max(0, (x - a) / (b - a)))
    return t * t * (3 - 2 * t)


def swell(x, z):
    return (math.sin(x * 0.0113 + 1.3) * math.cos(z * 0.0097 - 0.4) + 0.6 * math.sin(x * 0.021 - z * 0.017 + 2.1)
            + 0.35 * math.sin(x * 0.043 + z * 0.037) + 0.2 * math.cos(x * 0.071 - z * 0.059 + 1))


def height(x, z):
    y = H
    # Hills to the north and the west.
    up = max(ease(-610, -800, z), 0.75 * ease(-660, -800, x) * ease(330, 180, z), 0.8 * ease(690, 800, x) * ease(330, 180, z))
    y += up * (46 + 17 * swell(x, z))
    # The coast: a beach in the west, a quay before the town, rocks in the east.
    if x < -330:
        y = min(y, H - (z - 236) * 0.042) if z > 236 else y
        y = max(y, -14)
    elif x < 336:
        y = -14 if z > QUAY + 1 else y
    else:
        cliff = 5 + 3 * swell(x * 1.7, z)
        if z > 200:
            y = y + (cliff - 0) * ease(200, 262, z) * ease(336, 420, x)
        edge = 300 + 14 * math.sin(x * 0.03) + 8 * math.sin(x * 0.071)
        y = y - (y + 14) * ease(edge - 6, edge + 34, z)
    return y


n = SIZE // STEP + 1
heights = [round(height(-SIZE / 2 + i * STEP, -SIZE / 2 + k * STEP), 2) for k in range(n) for i in range(n)]


def level(x, z):
    fx, fz = (x + SIZE / 2) / STEP, (z + SIZE / 2) / STEP
    i, k = min(n - 2, max(0, int(fx))), min(n - 2, max(0, int(fz)))
    u, v = fx - i, fz - k
    a, b, c, d = heights[k * n + i], heights[k * n + i + 1], heights[(k + 1) * n + i], heights[(k + 1) * n + i + 1]
    return a + (b - a) * u + (d - b) * v if u > v else a + (d - c) * u + (c - a) * v


ground('meadow')
ground('forest', poly=[[-800, -800], [800, -800], [800, -640], [500, -625], [200, -640], [-150, -622], [-480, -640], [-800, -630]])
ground('forest', poly=[[-800, -640], [-690, -640], [-672, -300], [-700, 40], [-680, 170], [-800, 180]])
ground('forest', poly=[[800, -640], [712, -640], [700, -200], [715, 170], [800, 200]])
ground('sand', poly=[[-800, 222], [-560, 232], [-330, 238], [-330, 800], [-800, 800]])
ground('sand', poly=[[-330, 302], [336, 302], [336, 800], [-330, 800]])
ground('rock', poly=[[336, 246], [520, 262], [800, 240], [800, 800], [336, 800]])
rect('concrete', -330, 206, 336, 312)
rect('lawn', -206, -206, 206, 206)

# ---------------------------------------------------------------- streets
def street(x, z, along_x):
    return put(R.choice(['road-straight', 'road-straight', 'road-straight-b', 'road-straight-c']) if there('road-straight-b') and there('road-straight-c') else 'road-straight', x, z, 90 if along_x else 0, y=H)


exits = {(0, -200), (-200, 0), (200, 0)}
for i, x in enumerate(XS):
    for k, z in enumerate(ZS):
        west, east, north, south = i == 0, i == 4, k == 0, k == 4
        sides = west + east + north + south
        if sides == 2:
            put('road-bend', x, z, {(1, 1): -90, (0, 1): 180, (0, 0): 90, (1, 0): 0}[(west, north)], y=H)
        elif sides == 1 and (x, z) not in exits:
            put('road-t', x, z, 0 if south else 180 if north else 270 if west else 90, y=H)
        else:
            put('road-cross', x, z, 0, y=H)
        # What lies between it and the next ones.
        for s in range(4):
            zebra = s == 1 and (i + k) % 2 == 0
            if i < 4:
                (put('road-zebra', x + 20 + 20 * s, z, 90, y=H) if zebra else street(x + 20 + 20 * s, z, True))
            if k < 4:
                (put('road-zebra', x, z + 20 + 20 * s, 0, y=H) if zebra and there('road-zebra') else street(x, z + 20 + 20 * s, False))
for s in range(4):
    street(0, -220 - 20 * s, False)
    street(-220 - 20 * s, 0, True)
    street(220 + 20 * s, 0, True)
put('road-end', 0, -290, 0, y=H)
put('road-end', -300, 0, 90, y=H)
put('road-end', 300, 0, 270, y=H)

WALK = H + 0.12
for x in XS:
    for z0 in ZS[:-1]:
        for s, t in ((1, 24), (-1, 48), (1, 72)):
            put('lamp-post-modern' if abs(x) < 150 else 'lamp-post-old', x + s * 4.05, z0 + t, -90 * s, y=WALK)
        for s, t in ((-1, 32), (1, 40), (-1, 60), (1, 64), (-1, 76)):
            if x in (-100, 0, 100):
                put(R.choice(['linden', 'plane'] if x == 0 else ['linden', 'birch', 'maple']), x + s * 5.0, z0 + t, R.uniform(0, 360), y=WALK, scale=R.uniform(0.62, 0.8))
for z in ZS:
    for x0 in XS[:-1]:
        for s, t in ((1, 24), (-1, 48), (1, 72)):
            put('lamp-post-modern' if abs(z) < 150 else 'lamp-post-old', x0 + t, z + s * 4.05, 180 if s > 0 else 0, y=WALK)
        for s, t, id in ((1, 34, 'bin-steel'), (-1, 36, 'bench-park'), (1, 58, 'bench-park'), (-1, 62, 'post-box' if x0 in (-100, 100) else 'bin-steel'), (1, 66, 'phone-box' if (x0, z) in ((0, 0), (-100, 100)) else 'hydrant')):
            put(id, x0 + t, z + s * 5.2, 180 if s > 0 else 0, y=WALK)
for x in XS[1:4]:
    for z in ZS[1:4]:
        # One signal before each stop line, on the driver's right.
        put('traffic-light', x + 4.6, z + 8.6, 0, y=WALK)
        put('traffic-light', x - 4.6, z - 8.6, 180, y=WALK)
        put('traffic-light', x + 8.6, z - 4.6, 90, y=WALK)
        put('traffic-light', x - 8.6, z + 4.6, 270, y=WALK)

# ---------------------------------------------------------------- the blocks
PAINTS = ['#7a1218', '#1d2f4f', '#c9ccd0', '#15171a', '#e8e6df', '#5d6a70', '#274636', '#b5832a', '#8c2f1c', '#3c5a78', '#8d9196', '#d8c7a4']
OWN = {'taxi', 'police-sedan', 'suv-police', 'hatch-rally', 'race-gt', 'formula', 'prototype-lm', 'drift-coupe', 'time-attack', 'track-day', 'touring-car', 'stock-car', 'rally-raid', 'hill-climb', 'oval-racer', 'land-speed-car', 'dragster', 'formula-junior', 'hot-rod', 'hatch-delivery', 'hatch-school', 'robotaxi'}


def colour(id):
    return None if id in OWN or cards[id][1] not in ('cars', 'offroad', 'sports') or R.random() < 0.35 else R.choice(PAINTS)


def block(i, k, north=(), south=(), west=(), east=(), back=1.2, gap=2.0):
    """Rows of buildings that face the four streets round a block."""
    cx, cz = -150 + 100 * i, -150 + 100 * k
    edge = 50 - HALF
    for ids, yaw in ((north, 180), (south, 0), (west, 270), (east, 90)):
        ids = [a for a in ids if there(a)]
        long = sum(size(a)[0] for a in ids) + gap * max(0, len(ids) - 1)
        at = -long / 2
        for a in ids:
            w, _, d = size(a)
            mid, out = at + w / 2, edge - back - d / 2
            x, z = {180: (cx + mid, cz - out), 0: (cx + mid, cz + out), 270: (cx - out, cz + mid), 90: (cx + out, cz + mid)}[yaw]
            if not claim(a, x, z, yaw, gap=-0.06):
                print(f'no room for {a} in block {i},{k}')
            at += w + gap
    return cx, cz


def park(x0, z0, x1, z1, ids, wide=3.0, long=6.2, kind='asphalt'):
    """A car park: rows of bays with a lane between two of them."""
    rect(kind, x0, z0, x1, z1)
    ids = [a for a in ids if there(a)]
    z, row, k = z0 + long / 2 + 0.4, 0, 0
    while z + long / 2 < z1 and k < len(ids):
        x = x0 + 1.0
        while k < len(ids):
            w = max(wide, turned(ids[k], 0)[0] + 0.9)
            if x + w > x1:
                break
            if claim(ids[k], x + w / 2, z, 0 if row % 2 == 0 else 180, gap=0.0, colour=colour(ids[k])):
                k += 1
            x += w
        z += long + (6.5 if row % 2 == 0 else 0.8)
        row += 1
    return ids[k:]


def green(cx, cz, ids, count, r=36, low=0.8, high=1.1):
    """Plants where nothing else stands."""
    ids, done = [a for a in ids if there(a)], 0
    for _ in range(count * 12):
        if done >= count or not ids:
            break
        a = R.choice(ids)
        x, z, s = cx + R.uniform(-r, r), cz + R.uniform(-r, r), R.uniform(low, high)
        w = size(a)[0] * (0.45 if size(a)[1] > 5 else 0.95) * s
        if room(x, z, w, w, 0.3):
            taken.append((x - w / 2, z - w / 2, x + w / 2, z + w / 2))
            put(a, x, z, R.uniform(0, 360), scale=s)
            done += 1


family = ['estate', 'suv-crossover', 'minivan', 'car-city', 'hatch-compact', 'sedan-electric', 'suv-lux', 'coupe', 'pickup', 'offroad-4x4', 'sedan-sport', 'suv-box', 'estate-sport', 'car-kei', 'sedan-lux', 'taxi']
some = lambda k: [R.choice(family) for _ in range(k)]
gardens = ['apple', 'cherry', 'birch', 'maple', 'boxwood', 'boxwood', 'rose', 'hydrangea', 'lilac', 'lavender', 'grass-tuft', 'daisies']

for i, k in ((1, 0), (2, 0), (1, 1), (2, 1), (2, 2), (3, 2), (1, 3), (2, 3), (3, 3), (0, 0)):
    rect('paving', -200 + 100 * i + HALF, -200 + 100 * k + HALF, -100 + 100 * i - HALF, -100 + 100 * k - HALF)
cx, cz = block(0, 0, north=['hospital'], south=['fire-station', 'police-station'])
park(cx - 40, cz - 9, cx + 12, cz + 22, ['ambulance', 'ambulance', 'van-police', 'truck-fire', 'truck-ladder', 'police-sedan', 'suv-police', 'bike-police'] + some(6), long=9)
ground('concrete', circle=[cx + 28, cz + 4, 11])
claim('helicopter-medevac', cx + 28, cz + 4, 200)
cx, cz = block(1, 0, north=['museum-classical', 'flats-haussmann'], south=['flats-haussmann'] * 4, west=['flats-haussmann'], east=['flats-haussmann'])
green(cx, cz, ['linden', 'birch', 'boxwood', 'hedge-straight'], 14, 22)
cx, cz = block(2, 0, north=['flats-tenement'] * 5, south=['shops-highstreet'] * 3, west=['flats-tenement'], east=['flats-tenement'])
park(cx - 22, cz - 18, cx + 24, cz + 16, some(14))
cx, cz = block(3, 0, north=['rowhouse-brownstone'] * 11, south=['rowhouse-brownstone'] * 11, east=['flats-mediterranean'] * 2, west=['flats-mediterranean'] * 2, gap=0.02)
green(cx, cz, gardens, 26, 25)
cx, cz = block(0, 1, north=['house-victorian', 'house-georgian', 'house-victorian', 'house-georgian'], south=['house-georgian', 'house-victorian', 'house-medieval', 'house-victorian'], back=5, gap=9)
green(cx, cz, gardens, 40, 42)
cx, cz = block(1, 1, north=['office-modern', 'tower-glass'], south=['tower-artdeco', 'office-modern'], back=4, gap=8)
park(cx - 40, cz - 14, cx + 40, cz + 12, some(24))
cx, cz = block(2, 1, north=['shops-highstreet'] * 3, south=['tower-glass', 'flats-brutalist'], east=['flats-haussmann'], back=2.5, gap=3)
park(cx - 38, cz - 14, cx + 24, cz + 12, some(20))
cx, cz = -150 + 300, -150 + 100
claim('church-gothic', cx, cz + 14, 0)
rect('gravel', cx - 3, cz + 36, cx + 3, cz + 45)
green(cx, cz, ['oak', 'linden', 'beech', 'yew-cone', 'cypress', 'birch'], 20, 40)
cx, cz = block(0, 2, north=['house-modern', 'house-japanese', 'house-modern'], south=['farmhouse', 'house-modern', 'house-georgian'], back=6, gap=10)
green(cx, cz, gardens + ['japanese-maple', 'bamboo'], 40, 42)
# The square: paving, trees in rows, benches, all the two-wheelers.
cx, cz = -50, 50
rect('paving', cx - 44.25, cz - 44.25, cx + 44.25, cz + 44.25)
ground('lawn', circle=[cx, cz, 15])
for a in range(8):
    t = math.radians(45 * a + 22.5)
    put('linden', cx + 24 * math.sin(t), cz + 24 * math.cos(t), 45 * a, scale=0.8)
    put('bench-park', cx + 17.4 * math.sin(t), cz + 17.4 * math.cos(t), math.degrees(t))
for a in range(26):
    t = math.radians(360 / 26 * a)
    put(['rose', 'lavender', 'tulips', 'hydrangea'][a % 4], cx + 12.6 * math.sin(t), cz + 12.6 * math.cos(t), 14 * a)
put('oak', cx, cz, 40)
two = [a for a in of('bikes') if there(a)]
for q, a in enumerate(two):
    s = q % 2
    claim(a, cx - 36 + 72 * ((q // 2) / max(1, (len(two) - 1) // 2)), cz + (36.5 if s else -36.5), 180 * s, gap=0)
for q, a in enumerate(['food-truck', 'van-ice-cream']):
    claim(a, cx + (38 if q else -38), cz + 3, 270 if q else 90)
cx, cz = block(2, 2, north=['shops-highstreet'] * 3, south=['shops-highstreet'] * 3, east=['flats-tenement'] * 2, west=['flats-tenement'] * 2)
park(cx - 26, cz - 24, cx + 26, cz + 24, some(24))
cx, cz = block(3, 2, north=['flats-panel', 'flats-panel'], south=['flats-panel', 'flats-brutalist'], back=4, gap=2)
park(cx - 40, cz - 20, cx + 40, cz + 18, some(34))
cx, cz = block(0, 3, north=['house-georgian', 'cabin-log', 'house-victorian', 'house-adobe'], south=['house-japanese', 'house-modern', 'cottage-thatched'], back=6, gap=9)
green(cx, cz, gardens + ['willow', 'poplar'], 40, 42)
cx, cz = block(1, 3, north=['school-brick'], south=['warehouse-brick', 'warehouse-brick'], back=4, gap=6)
park(cx - 40, cz - 12, cx + 40, cz + 14, ['bus-school', 'bus-school'] + some(18), long=11)
cx, cz = block(2, 3, north=['office-modern', 'office-modern'], south=['warehouse-brick', 'warehouse-brick'], back=3, gap=8)
park(cx - 40, cz - 12, cx + 40, cz + 14, some(26))
cx, cz = block(3, 3, north=['flats-brutalist', 'flats-mediterranean', 'flats-mediterranean'], south=['warehouse-brick', 'warehouse-brick'], back=3, gap=6)
park(cx - 40, cz - 12, cx + 40, cz + 14, some(26))

# ---------------------------------------------------------------- traffic: one ring round every block, on its own lane
cars = ['taxi', 'sedan-sport', 'bus-city', 'estate', 'suv-lux', 'van-parcel', 'bus-double', 'coupe', 'suv-crossover', 'garbage-truck', 'hatch-compact', 'taxi', 'bike-naked', 'sedan-electric', 'police-sedan', 'pickup', 'truck-fire', 'convertible', 'scooter-city', 'car-1960s', 'ambulance', 'minivan', 'robotaxi', 'bus-bendy', 'roadster', 'truck-mixer', 'gt-coupe', 'bus-coach', 'muscle', 'van-cargo', 'suv-electric', 'limo-stretch', 'supercar', 'semi', 'car-1950s', 'bike-cruiser', 'offroad-4x4', 'truck-tanker', 'targa', 'spider', 'minibus', 'hatch-rally', 'car-city', 'truck-tow', 'sedan-lux', 'bus-school', 'lowrider', 'police-unmarked']
cars = [a for a in cars if there(a)]
q = 0
for k in range(4):
    for i in range(4):
        cx, cz, o = -150 + 100 * i, -150 + 100 * k, 50 - LANE
        c = 7.5
        way = [[cx - o + c, cz - o], [cx + o - c, cz - o], [cx + o, cz - o + c], [cx + o, cz + o - c], [cx + o - c, cz + o], [cx - o + c, cz + o], [cx - o, cz + o - c], [cx - o, cz - o + c]]
        way = [[round(x, 2), H, round(z, 2)] for x, z in way]
        for s in range(4):
            if cars:
                moving.append({'id': cars[q % len(cars)], 'p': way, 'speed': 8.5, 'loop': True, 'start': round(s * 93 + R.uniform(0, 30), 1)})
                q += 1

# ---------------------------------------------------------------- the airfield
rect('concrete', -470, -466, 470, -306)
rect('asphalt', -640, -572, 640, -522)
rect('asphalt', -470, -500, 470, -480)
for x in (-460, -240, 0, 240, 460):
    rect('asphalt', x - 10, -524, x + 10, -460)
for x in range(-560, 561, 60):
    rect('concrete', x - 15, -547.5, x + 15, -546.5)
for s in (-1, 1):
    rect('concrete', -630, -547 + s * 22 - 0.5, 630, -547 + s * 22 + 0.5)
    for q in range(8):
        rect('concrete', s * 600 - 15, -565 + q * 5, s * 600 + 15, -563 + q * 5)


def rows(ids, x0, x1, z, gap, deep, yaw=0, step=None, **more):
    """Pieces side by side; a new row behind when one is full."""
    x, far = x0, 0
    for a in [a for a in ids if there(a)]:
        w, d = turned(a, yaw)
        if x + w > x1 and x > x0:
            x, z, far = x0, z + deep * (step or far + gap), 0
        claim(a, x + w / 2, z + deep * d / 2, yaw, gap=0, **more)
        x, far = x + w + gap, max(far, d)
    return z + deep * far


large = [a for a in of('planes') + of('jets') if max(size(a)[0], size(a)[2]) > 30]
small = [a for a in of('planes') + of('jets') if a not in large]
rows(sorted(large, key=lambda a: -size(a)[2]), -466, 150, -462, 5, 1)
south = -312
for ids, x0, x1 in ((of('helicopters'), -466, -150), (sorted([a for a in small if a in of('jets')], key=lambda a: -size(a)[2]), -130, 150), (sorted([a for a in small if a in of('planes')], key=lambda a: -size(a)[2]), 166, 466)):
    rows(ids, x0, x1, south, 4, -1, 0)
for x, a in ((-30, 'airport-tug'), (20, 'airport-tug'), (34, 'truck-tanker'), (48, 'bus-coach'), (60, 'truck-fire')):
    claim(a, x - 380, -392, 90)
moving.append({'id': 'airliner', 'p': [[-760, 90, -547], [-420, 30, -547], [-120, 3, -547], [520, 3, -547], [620, 8, -500], [700, 60, -300], [600, 150, 200], [0, 220, 520], [-600, 200, 300], [-790, 130, -300]], 'speed': 55, 'loop': True, 'start': 200})
for q, (a, y, r, s) in enumerate((('helicopter-police', 75, 150, 24), ('helicopter-news', 95, 230, 27), ('helicopter-rescue', 60, 330, 30), ('prop-biplane', 120, 420, 38), ('jet-multirole', 170, 620, 120), ('jet-stealth', 185, 640, 120), ('prop-seaplane', 105, 300, 40), ('helicopter-coastguard', 45, 280, 28))):
    if there(a):
        mx, mz = ((0, 0), (0, 0), (-120, 120), (0, -60), (0, 0), (30, 20), (80, 420), (-80, 430))[q]
        moving.append({'id': a, 'p': [[round(mx + r * math.cos(t), 1), y, round(mz + 0.72 * r * math.sin(t), 1)] for t in (math.radians(30 * n + 20 * q) for n in range(12))], 'speed': s, 'loop': True, 'start': 100 * q})
for q, a in enumerate([a for a in of('flying') if there(a) and a not in ('jetpack', 'hover-board')]):
    o = 50 * (1 + q % 2) + 8
    way = [[-o, -o], [o, -o], [o, o], [-o, o]]
    moving.append({'id': a, 'p': [[x, 24 + 4 * (q % 4), z] for x, z in way], 'speed': 16, 'loop': True, 'start': 47 * q})

# ---------------------------------------------------------------- the army's camp, west of the town
rect('gravel', -650, -130, -326, 118)
rows(sorted(of('army'), key=lambda a: size(a)[2]), -560, -400, 88, 4.2, -1, 0)
for x in range(-648, -326, 3):
    for z, yaw in ((-128, 180), (116, 0)):
        put('fence-wire', x, z, yaw)
for z in range(-126, 117, 3):
    if abs(z) > 9:
        put('fence-wire', -328, z, 90)
    put('fence-wire', -649, z, 270)
for q in range(7):
    put('sandbags', -350, -30 + q * 4 + (24 if q > 3 else 0), 90)
for q in range(6):
    claim('container-green', -638 + q * 4, 100, 0)

# ---------------------------------------------------------------- cars, race cars, trucks: the meet east of the town
rect('asphalt', 318, -200, 690, 190)
left = rows(of('sports') + of('cars') + of('offroad'), 336, 470, -24, 1.5, -1, 0, step=9.5)
rows(of('trucks'), 336, 560, 178, 2.0, -1, 0, step=17.5)
for x in range(330, 690, 24):
    put('lamp-post-double', x, 0, 0)

# ---------------------------------------------------------------- the building site and the farm
rect('earth', -640, 124, -330, 226)
rows([a for a in of('machines') if a not in ('combine', 'harvester', 'tractor', 'sprayer', 'mower', 'golf-cart', 'snow-groomer', 'airport-tug')], -560, -360, 206, 5, -1, 0)
for q in range(8):
    claim(['container-red', 'container-blue', 'crates', 'drums', 'cones', 'barrier-works', 'pallets', 'dumpster'][q], -638 + q * 9, 180, 0)
rect('field', -560, -470 + 180, -330, -150)
rows(['combine', 'harvester', 'tractor', 'sprayer', 'mower', 'golf-cart', 'snow-groomer'], -540, -350, -240, 14, 1, 20, step=20)
claim('barn-red', -590, -190, 90)
claim('farmhouse', -590, -230, 90)
for x in range(-560, -330, 3):
    put('fence-ranch', x, -148, 0)
for x in range(-558, -332, 6):
    for z in range(-288, -252, 4):
        put('wheat', x + R.uniform(-1, 1), z + R.uniform(-1, 1), R.uniform(0, 360), scale=R.uniform(1.0, 1.4))

# ---------------------------------------------------------------- the launch site in the north-east
rect('concrete', 500, -500, 690, -214)
pads = [('rocket-moon', 540, -450), ('rocket-heavy', 610, -450), ('rocket-orbital', 660, -450), ('rocket-booster', 520, -385), ('rocket-small', 560, -385), ('shuttle-space', 600, -390)]
for a, x, z in pads:
    ground('asphalt', circle=[x, z, 24 if a == 'rocket-moon' else 14])
    claim(a, x, z, 0)
hover = {'alien-mothership': (640, 190, -640), 'carrier-space': (0, 330, -760), 'cruiser-space': (-520, 260, -660), 'station': (300, 300, -700), 'alien-cigar': (-700, 150, -100), 'ufo-saucer': (-450, 42, -215), 'alien-triangle': (-395, 60, -260), 'alien-sphere': (-510, 55, -275), 'alien-fighter': (-430, 74, -180)}
for a, (x, y, z) in hover.items():
    put(a, x, z, 30, y=y)
rows([a for a in of('space') if a not in hover and a not in {p[0] for p in pads}], 508, 684, -360, 5, 1, 0)

# ---------------------------------------------------------------- the harbour and the sea
rect('asphalt', -326, 208, 332, 216)
rect('asphalt', -326, 284, 332, 294)
for bx in (-300, -262, -224, 60, 98, 136, 174, 212, 250, 288):
    for row, (z, id2) in enumerate(((228, 'container-blue'), (244, None), (260, 'container-blue'), (274, None))):
        for q in range(10):
            top = R.choice([1, 2, 2, 3, 3])
            for tier in range(top):
                if id2:
                    put(id2, bx + q * 2.62, z, 0, y=H + 2.6 * tier)
                else:
                    a = R.choice(['container-red', 'container-green'])
                    put(a, bx + q * 2.62, z, 0, y=H + 2.6 * tier)
for q, a in enumerate(['forklift', 'telehandler', 'trailer-container', 'tractor-cabover', 'crane-mobile', 'truck-crane', 'semi']):
    claim(a, -120 + q * 22, 289, 90)
for x in range(-320, 330, 6):
    put('bollard-iron', x, QUAY - 0.8, 0)
for x in range(-316, 330, 32):
    put('lamp-post-double', x, 281, 0)
for x in range(-320, 330, 10):
    put('road-rail', x, 296.2, 90, y=H)
claim('warehouse-brick', -120, 244, 180)
claim('warehouse-brick', -70, 244, 180)
claim('warehouse-brick', -20, 244, 180)
for q, a in enumerate(['truck-fridge', 'trailer-box', 'van-box', 'truck-skip', 'forklift', 'trailer-curtain', 'pallets', 'crates', 'drums']):
    claim(a, -138 + q * 15, 266, 0)
berth = [('ship-container', 196, 326), ('cruise-ship', -172, 332), ('yacht-super', 404, 344)]
for a, x, z in berth:
    claim(a, x, z, 90, y=0)
ships = sorted([a for a in of('ships') if a not in ('ship-container', 'cruise-ship', 'yacht-super')], key=lambda a: -size(a)[2])
x, z, far = -780, 440, 0
for a in [a for a in ships if there(a)]:
    w, _, d = size(a)
    if x + d > 790:
        x, z, far = -780, z + far + 40, 0
    if z + w / 2 > 790:
        break
    claim(a, x + d / 2, z + w / 2, 90, y=0)
    x, far = x + d + 45, max(far, w)
boats = [a for a in of('boats') if there(a) and a != 'yacht-super']
for q, a in enumerate(boats):
    # A marina before the beach.
    claim(a, -640 + (q % 19) * 17, 345 + (q // 19) * 42, 0 if q // 19 else 180, y=0)
for q, a in enumerate([a for a in ('speedboat', 'jetski', 'boat-police', 'sail-cruiser', 'boat-rib', 'sail-catamaran', 'yacht', 'jetski-wake') if there(a)]):
    r = 40 + 14 * q
    moving.append({'id': a, 'p': [[round(-60 + 40 * (q % 5) + 2.2 * r * math.cos(t), 1), 0, round(395 + 0.35 * r * math.sin(t), 1)] for t in (math.radians(45 * n) for n in range(8))], 'speed': 4 if a.startswith('sail') else 11, 'loop': True, 'start': 60 * q})
for q in range(26):
    x = -770 + q * 17 + R.uniform(-5, 5)
    put('coconut' if there('coconut') else 'date-palm', x, 246 + R.uniform(-8, 8), R.uniform(0, 360), scale=R.uniform(0.8, 1.1))
rocks = [a for a in ('stone-boulder-l', 'stone-group', 'stone-cliff-lime', 'stone-granite-l', 'stone-stack') if there(a)]
for q in range(40):
    if rocks:
        x, z = R.uniform(345, 780), R.uniform(292, 326)
        put(R.choice(rocks), x, z, R.uniform(0, 360), scale=R.uniform(0.8, 1.6))

# ---------------------------------------------------------------- woods
wood = [a for a in ('spruce', 'pine', 'fir', 'larch', 'birch', 'beech', 'oak', 'maple') if there(a)]
trees = 0
while wood and trees < 3200:
    x, z = R.uniform(-795, 795), R.uniform(-795, 236)
    out = z < -618 or x < -684 or x > 706
    if not out or level(x, z) < 1:
        continue
    pines = swell(x * 1.3, z * 1.3) > -0.2
    kinds = [a for a in wood if (a in ('spruce', 'pine', 'fir', 'larch')) == pines] or wood
    put(R.choice(kinds), x, z, R.uniform(0, 360), scale=R.uniform(0.75, 1.25))
    trees += 1
for _ in range(260):
    x, z = R.uniform(-680, 700), R.uniform(-612, 230)
    if (abs(x) < 300 and -306 < z) or (-476 < x < 476 and z > -510 and z < -300) or (z < -515) or (x < -322 and z > -300) or (x > 312 and z > -206) or (x > 494 and z < -210):
        continue
    if there('grass-tall'):
        put(R.choice([a for a in ('grass-tall', 'birch', 'oak', 'hazel', 'poplar') if there(a)]), x, z, R.uniform(0, 360), scale=R.uniform(0.8, 1.2))

views = [
    {'n': 'Main street, morning', 'at': [-46, H + 2.4, 4.4], 'to': [40, H + 6.5, -4], 'time': 9.4},
    {'n': 'The town from the harbour', 'at': [18, 104, 500], 'to': [8, 6, 90], 'time': 17.6},
    {'n': 'The square at noon', 'at': [-76, H + 1.8, 74], 'to': [-30, H + 5, 30], 'time': 12.6},
    {'n': 'Quay and container ship', 'at': [14, H + 9, 290], 'to': [150, 17, 301], 'time': 16.6},
    {'n': 'The airfield', 'at': [46, 9.5, -292], 'to': [-20, 3, -352], 'time': 9.4},
    {'n': 'Airliners', 'at': [-440, 13, -374], 'to': [-300, 7, -440], 'time': 10.5},
    {'n': 'The car meet', 'at': [352, H + 4.2, -8], 'to': [404, H, -58], 'time': 16.6},
    {'n': 'The camp', 'at': [-536, H + 6.2, 103], 'to': [-500, H + 1, 60], 'time': 8.6},
    {'n': 'The launch site', 'at': [476, 12, -330], 'to': [570, 46, -440], 'time': 18.6},
    {'n': 'The fleet', 'at': [-420, 62, 392], 'to': [120, 6, 560], 'time': 17.7},
    {'n': 'Town at night', 'at': [-118, 34, 128], 'to': [30, 16, -40], 'time': 21.6},
    {'n': 'Rain in the street', 'at': [2.4, H + 1.9, 86], 'to': [-1.5, H + 5, -40], 'time': 15.5, 'rain': True},
    {'n': 'The building site', 'at': [-452, H + 7, 226], 'to': [-470, H + 2, 170], 'time': 11.5},
    {'n': 'Visitors over the field', 'at': [-392, H + 2.2, -176], 'to': [-462, 26, -236], 'time': 19.3},
]
world = {
    'name': 'Harbour town',
    'about': 'Every vehicle, building, road, plant and stone of the library in one place: a town by the sea with its harbour, an airfield, a camp, a building site, a farm and a launch site',
    'size': [SIZE, SIZE], 'water': 0.0,
    'ground': {'step': STEP, 'heights': heights, 'paint': paint},
    'sets': [{'id': a, 'at': v} for a, v in sorted(sets.items())],
    'moving': moving, 'views': views,
}
(DATA / 'world.js').write_text('window.worldData(' + json.dumps(world, separators=(',', ':')) + ');\n', encoding='utf-8', newline='\n')
# The same one for the project template "Ready World": one line for each piece, way and view.
row = lambda v: json.dumps(v, separators=(',', ':'), ensure_ascii=False)
rows = lambda all: '[\n  ' + ',\n  '.join(map(row, all)) + '\n ]'
TOWN.write_text('{' + ',\n '.join(f'{row(k)}: {rows(v) if k in ("sets", "moving", "views") else row(v)}' for k, v in world.items()) + '}\n', encoding='utf-8', newline='\n')
used = set(sets) | {m['id'] for m in moving}
vehicles = [a for a in cards if cards[a][0] == 'vehicles' and not a.startswith('codex-')]
print(len(used), 'different pieces,', sum(map(len, sets.values())), 'standing,', len(moving), 'moving;', sum(a in used for a in vehicles), 'of', len(vehicles), 'vehicles')
print('without a light version:', len(missing))
print('vehicles not placed though ready:', [a for a in vehicles if a not in used and (LIGHT / f'{a}.js').exists()])
