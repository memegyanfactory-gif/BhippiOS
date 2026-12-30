"""What a metal looks like, worked out from its measured refractive index.

For every metal in crates/bhippi-material/measured/metals.json the mirrored
share of light is summed over the colours the eye sees (CIE 1931, in daylight
D65): once looking straight at it (F0), once at 81.8 degrees (a cosine of 1/7), where metals dip on
their way to white. The second is told as the share of what Schlick's curve
would give there (the way of Kutz, Hasan and Edmondson, "Novel aspects of the
Adobe Standard Material", 2021, and Hoffman's "Fresnel equations considered
harmful", 2019).

    python docs/materials/metals.py        # prints the table
"""
import cmath, json, math, os

HERE = os.path.dirname(os.path.abspath(__file__))
TABLE = os.path.join(HERE, '..', '..', 'crates', 'bhippi-material', 'measured', 'metals.json')


def eye(l):
    """CIE 1931, by the sums of Wyman, Sloan and Shirley (JCGT 2013)."""
    g = lambda x, a, m, s, t: a * math.exp(-0.5 * ((x - m) / (s if x < m else t)) ** 2)
    return (g(l, 1.056, 599.8, 37.9, 31.0) + g(l, 0.362, 442.0, 16.0, 26.7) + g(l, -0.065, 501.1, 20.4, 26.2),
            g(l, 0.821, 568.8, 46.9, 40.5) + g(l, 0.286, 530.9, 16.3, 31.1),
            g(l, 1.217, 437.0, 11.8, 36.0) + g(l, 0.681, 459.0, 26.0, 13.8))


# Daylight D65, every 20 nm from 380 (CIE).
D65 = [49.98, 82.75, 93.43, 104.86, 117.81, 115.92, 109.35, 104.79, 104.41, 100.0, 95.79, 90.01, 87.70, 83.70, 80.21, 78.28, 71.61, 61.60, 75.09]


def mirrored(n, k, c):
    m = complex(n, k); s2 = 1 - c * c; q = cmath.sqrt(m * m - s2)
    rs = (c - q) / (c + q); rp = (m * m * c - q) / (m * m * c + q)
    return 0.5 * (abs(rs) ** 2 + abs(rp) ** 2)


def shown(nk, c):
    xyz = [0.0] * 3; white = [0.0] * 3
    for (l, n, k), d in zip(nk, D65):
        for i, e in enumerate(eye(l)):
            xyz[i] += e * d * mirrored(n, k, c); white[i] += e * d
    f = lambda v: (3.2406 * v[0] - 1.5372 * v[1] - 0.4986 * v[2], -0.9689 * v[0] + 1.8758 * v[1] + 0.0415 * v[2], 0.0557 * v[0] - 0.2040 * v[1] + 1.0570 * v[2])
    y = white[1]; a, b = f([v / y for v in xyz]), f([v / y for v in white])
    return [p / q for p, q in zip(a, b)]


def all_():
    out = {}
    for key, m in json.load(open(TABLE, encoding='utf-8')).items():
        if 'nk' not in m:
            continue
        c = 1 / 7; f0 = shown(m['nk'], 1.0); f = shown(m['nk'], c)
        # Schlick there, and how much of it is really there.
        sch = [a + (1 - a) * (1 - c) ** 5 for a in f0]
        # Gold's red lies a little outside of what a screen can show: all of it a
        # little darker keeps the hue, where cutting only the red would turn it green.
        top = max(1.0, *f0)
        out[key] = {'name': m['name'], 'f0': [round(max(0, x) / top, 4) for x in f0], 'f82': [round(min(1, max(0, a / b)), 4) for a, b in zip(f, sch)], 'from': m.get('from', '')}
    return out


if __name__ == '__main__':
    for k, m in all_().items():
        print(f"{k:14s} F0 {m['f0']}  F82 {m['f82']}")
