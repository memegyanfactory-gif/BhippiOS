//! What a metal looks like, worked out from its measured refractive index
//! (`measured/metals.json`), number for number as `docs/materials/metals.py`
//! does it for the page: the share of light that comes back, summed over the
//! colours the eye sees in daylight, straight on (F0) and at a cosine of 1/7,
//! where metals dip on their way to white (F82, told as the share of what
//! Schlick's curve gives there; after Kutz, Hasan and Edmondson, 2021).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::tone::Light;

#[derive(Clone, Debug, PartialEq)]
pub struct Metal {
    pub name: String,
    pub f0: Light,
    pub f82: Light,
    /// Where its numbers come from.
    pub from: String,
}

/// Daylight D65, every 20 nm from 380 (CIE).
const DAY: [f64; 19] = [
    49.98, 82.75, 93.43, 104.86, 117.81, 115.92, 109.35, 104.79, 104.41, 100.0, 95.79, 90.01,
    87.70, 83.70, 80.21, 78.28, 71.61, 61.60, 75.09,
];

/// How the eye takes one wavelength: the fits by Wyman, Sloan and Shirley to
/// the table of 1931 (JCGT 2013).
fn eye(nm: f64) -> Light {
    let g = |height: f64, middle: f64, below: f64, above: f64| {
        let t = (nm - middle) / if nm < middle { below } else { above };
        height * (-0.5 * t * t).exp()
    };
    [
        g(1.056, 599.8, 37.9, 31.0) + g(0.362, 442.0, 16.0, 26.7) + g(-0.065, 501.1, 20.4, 26.2),
        g(0.821, 568.8, 46.9, 40.5) + g(0.286, 530.9, 16.3, 31.1),
        g(1.217, 437.0, 11.8, 36.0) + g(0.681, 459.0, 26.0, 13.8),
    ]
}

/// The share of light that a bare surface of index n + ik gives back at the
/// cosine `c`, the middle of both polarisations.
pub fn fresnel(n: f64, k: f64, c: f64) -> f64 {
    let (re, im) = (n * n - k * k, 2.0 * n * k);
    let a = re - (1.0 - c * c);
    let long = a.hypot(im);
    let q = (((long + a) * 0.5).max(0.0).sqrt(), ((long - a) * 0.5).max(0.0).sqrt());
    let share = |x: f64, y: f64| {
        ((x - q.0).powi(2) + (y - q.1).powi(2)) / ((x + q.0).powi(2) + (y + q.1).powi(2))
    };
    0.5 * (share(c, 0.0) + share(re * c, im * c))
}

fn rgb([x, y, z]: Light) -> Light {
    [
        3.2406 * x - 1.5372 * y - 0.4986 * z,
        -0.9689 * x + 1.8758 * y + 0.0415 * z,
        0.0557 * x - 0.2040 * y + 1.0570 * z,
    ]
}

/// The colour in daylight at the cosine `c`; `nk` holds nanometres, n and k.
fn shown(nk: &[[f64; 3]], c: f64) -> Light {
    let (mut seen, mut white) = ([0.0; 3], [0.0; 3]);
    for ([l, n, k], day) in nk.iter().zip(DAY) {
        let back = fresnel(*n, *k, c);
        for (i, e) in eye(*l).into_iter().enumerate() {
            seen[i] += e * day * back;
            white[i] += e * day;
        }
    }
    let y = white[1];
    let (a, b) = (rgb(seen.map(|v| v / y)), rgb(white.map(|v| v / y)));
    [0, 1, 2].map(|i| a[i] / b[i])
}

pub fn metals() -> &'static BTreeMap<String, Metal> {
    #[derive(Deserialize)]
    struct Row {
        name: String,
        nk: Option<Vec<[f64; 3]>>,
        #[serde(default)]
        from: String,
    }
    static ALL: OnceLock<BTreeMap<String, Metal>> = OnceLock::new();
    ALL.get_or_init(|| {
        let rows: BTreeMap<String, Row> =
            serde_json::from_str(include_str!("../measured/metals.json")).unwrap_or_default();
        let short = |x: f64| (x * 1e4).round() / 1e4;
        rows.into_iter()
            .filter_map(|(key, row)| {
                let nk = row.nk?;
                let c = 1.0 / 7.0;
                let (f0, low) = (shown(&nk, 1.0), shown(&nk, c));
                // Gold's red lies a little outside of what a screen can show:
                // all of it a little darker keeps the hue.
                let top = f0.into_iter().fold(1.0, f64::max);
                let f82 = [0, 1, 2].map(|i| {
                    let schlick = f0[i] + (1.0 - f0[i]) * (1.0 - c).powi(5);
                    short((low[i] / schlick).clamp(0.0, 1.0))
                });
                let f0 = f0.map(|x| short(x.max(0.0) / top));
                Some((key, Metal { name: row.name, f0, f82, from: row.from }))
            })
            .collect()
    })
}
