//! What the Bhippi Renderer adds to a traced path that a light bake does not
//! need: surfaces with highlights, glass, lights sampled evenly over their size,
//! and the curve that turns scene light into a picture.
//!
//! Written from public papers (see `docs/research/rendering.md`): GGX with
//! height-correlated Smith masking and its refraction lobe (Walter 2007,
//! Heitz 2014), visible-normal
//! sampling by spherical caps (Dupuy and Benyoub 2023), multiple importance
//! sampling (Veach 1997), and the AgX base curve (Troy Sobotka).

use super::math::{add, cross, dot, normalize, scale, sub};

type V3 = [f32; 3];
const PI: f32 = std::f32::consts::PI;

/// Light arriving after a bounce is cut at this, so a lucky path does not
/// leave a bright dot (Kulla et al. 2018, §4.7.1). It loses a little energy.
const BOUNCED_MOST: f32 = 10.0;
/// The same once the path has met something as rough as this: light is spread
/// wide from there, so a bright dot cannot be real.
const SPREAD_MOST: f32 = 2.5;

/// A light's contribution after `bounce` bounces, kept from sparkling.
/// `dull`: the roughest surface the path met before.
pub(super) fn tame(v: V3, bounce: u32, dull: f32) -> V3 {
    let most = if dull >= BLURRED { SPREAD_MOST } else { BOUNCED_MOST };
    let top = v[0].max(v[1]).max(v[2]);
    if bounce == 0 || top <= most { v } else { scale(v, most / top) }
}

/// The `i`th point of the R2 sequence, moved by `shift`: any run of them
/// covers the square evenly, so penumbras come out smooth with few samples.
pub(super) fn even(i: u32, shift: [f32; 2]) -> [f32; 2] {
    let i = f64::from(i + 1);
    [
        (f64::from(shift[0]) + i * 0.754_877_666_246_692_8).fract() as f32,
        (f64::from(shift[1]) + i * 0.569_840_290_998_053_3).fract() as f32,
    ]
}

/// The same for a cube (the R3 sequence), for a choice and a direction.
pub(super) fn even3(i: u32, shift: V3) -> V3 {
    let i = f64::from(i + 1);
    let step = [0.819_172_513_396_164_4, 0.671_043_606_703_789_2, 0.549_700_477_901_970_2];
    [0, 1, 2].map(|k| (f64::from(shift[k]) + i * step[k]).fract() as f32)
}

/// Two directions that make a right-angled frame with `n`.
pub(super) fn frame(n: V3) -> (V3, V3) {
    let side = if n[0].abs() > 0.9 { [0., 1., 0.] } else { [1., 0., 0.] };
    let t = normalize(cross(side, n));
    (t, cross(n, t))
}

/// Below this index a shape does not bend light at all.
pub(super) const BENDS: f32 = 1.01;
/// Highlights on surfaces rougher than this are as blurred as matte ones:
/// lights are seen straight through glass from them (see `Scene::clear`).
const BLURRED: f32 = 0.3;

/// What a surface is made of at one point.
#[derive(Clone, Copy)]
pub(super) struct Skin {
    /// Linear RGB, 0 to 1.
    pub color: V3,
    pub metallic: f32,
    pub rough: f32,
    pub transmission: f32,
    pub ior: f32,
    /// A closed shape; else a thin pane.
    pub solid: bool,
    /// Seen from inside it.
    pub inside: bool,
}

/// How much unpolarised light a smooth boundary mirrors. `eta`: the index on
/// the light's own side over that behind. 1 is total internal reflection.
pub(super) fn dielectric(cos: f32, eta: f32) -> f32 {
    let k = 1. - eta * eta * (1. - cos * cos);
    if k <= 0. {
        return 1.;
    }
    let ct = k.sqrt();
    let rs = (eta * cos - ct) / (eta * cos + ct);
    let rp = (cos - eta * ct) / (cos + eta * ct);
    0.5 * (rs * rs + rp * rp)
}

/// How much a thin pane mirrors: both its faces, and all that goes to and
/// fro between them.
fn pane(cos: f32, ior: f32) -> f32 {
    let r = dielectric(cos, ior.recip());
    2. * r / (1. + r)
}

impl Skin {
    /// The tint light takes on at one crossing. A solid is crossed twice, so
    /// its colour is what comes out of it.
    fn tint(&self) -> V3 {
        let part = self.transmission * (1. - self.metallic);
        self.color.map(|c| part * if self.solid { c.max(0.).sqrt() } else { c })
    }

    /// What is left of a light behind one crossing, looking straight through
    /// at `cos` to the surface. An approximation: real glass bends the light
    /// and gathers it in bright spots.
    pub(super) fn shade(&self, cos: f32) -> V3 {
        let mirrored = match (self.solid, self.ior < BENDS) {
            (_, true) => 0.,
            (true, _) => dielectric(cos, self.ior.recip()),
            (false, _) => pane(cos, self.ior),
        };
        scale(self.tint(), 1. - mirrored)
    }
}

struct Glass {
    ior: f32,
    /// The index on the eye's side over that on the other. None: the light
    /// goes straight on (a thin pane).
    eta: Option<f32>,
    tint: V3,
}

/// Metallic-roughness surface at one point: the viewport's `shade`, with the
/// energy that goes into the highlight taken from the base colour, and glass.
///
/// The squared index that light gains on its way into glass is lost again on
/// its way out, so it is left out on both sides.
pub(super) struct Surface {
    n: V3,
    v: V3,
    nv: f32,
    f0: V3,
    diffuse: V3,
    alpha: f32,
    /// How often the next direction is chosen for the highlight or the glass.
    gloss: f32,
    color: V3,
    metallic: f32,
    glass: Option<Glass>,
    sharp: bool,
}

fn weight(c: V3) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

impl Surface {
    pub(super) fn new(n: V3, v: V3, skin: &Skin) -> Self {
        let Skin { metallic, rough, transmission, ior, solid, inside, .. } = *skin;
        let color = skin.color.map(|c| c.clamp(0., 1.));
        let plain = ((ior - 1.) / (ior + 1.)).powi(2);
        let glass = (transmission > 0.).then(|| Glass {
            ior,
            eta: (solid && ior >= BENDS).then_some(if inside { ior } else { ior.recip() }),
            tint: skin.tint(),
        });
        let mut s = Self {
            n,
            v,
            nv: dot(n, v).max(1e-4),
            f0: color.map(|a| plain + (a - plain) * metallic),
            diffuse: color.map(|a| a.min(0.95) * (1. - metallic) * (1. - transmission)),
            alpha: (rough * rough).max(0.0002),
            gloss: 1.,
            color,
            metallic,
            sharp: glass.is_some() || rough < BLURRED,
            glass,
        };
        if metallic < 1. && transmission < 1. {
            let (mirrored, through) = s.split(s.nv);
            // The matte part gets what the highlight leaves over, on the way
            // in and out, and no more (Kelemen and Szirmay-Kalos 2001).
            // Schlick's curve averages to f0 + (1 - f0) / 21 over all angles.
            let ahead = s.split(1.).0;
            s.diffuse = [0, 1, 2].map(|c| {
                let average = ahead[c] + (1. - ahead[c]) / 21.;
                s.diffuse[c] * (1. - mirrored[c]) / (1. - average).max(0.01)
            });
            let shine = weight(mirrored) + weight(through);
            s.gloss = (shine / (shine + weight(s.diffuse)).max(1e-6)).clamp(0.1, 0.9);
        }
        s
    }

    /// (mirrored, let through) by a facet met at `cos`.
    fn split(&self, cos: f32) -> (V3, V3) {
        let Some(g) = &self.glass else { return (fresnel(self.f0, cos), [0.; 3]) };
        let mirrored = match g.eta {
            Some(eta) => dielectric(cos, eta),
            None if g.ior < BENDS => 0.,
            None => pane(cos, g.ior),
        };
        let metal = fresnel(self.color, cos);
        (metal.map(|m| mirrored + (m - mirrored) * self.metallic), scale(g.tint, 1. - mirrored))
    }

    /// How often a facet met at `cos` mirrors instead of letting through.
    fn mirrors((mirrored, through): (V3, V3)) -> f32 {
        let (a, b) = (weight(mirrored), weight(through));
        if b <= 0. { 1. } else { a / (a + b) }
    }

    fn bell(&self, h: V3) -> f32 {
        let a2 = self.alpha * self.alpha;
        // The sine from a cross product keeps its digits for very smooth
        // surfaces, where 1 - cos² has none left.
        let (c, nh) = (cross(self.n, h), dot(self.n, h));
        let d = dot(c, c) + a2 * nh * nh;
        a2 / (PI * d * d).max(1e-20)
    }

    fn lambda(&self, cos: f32) -> f32 {
        let a2 = self.alpha * self.alpha;
        (a2 + (1. - a2) * cos * cos).sqrt()
    }

    /// The cosine between the surface and `l`.
    pub(super) fn cosine(&self, l: V3) -> f32 {
        dot(self.n, l)
    }

    /// Whether `l` is on the side the surface is seen from.
    pub(super) fn faces(&self, l: V3) -> bool {
        dot(self.n, l) > 0.
    }

    /// [`Self::parts`] added up: (light, density).
    #[cfg(test)]
    fn eval(&self, l: V3) -> (V3, f32) {
        let (soft, sharp, density) = self.parts(l);
        (add(soft, sharp), density)
    }

    /// Light sent to the eye per unit arriving from `l`, with the cosine, as
    /// its blurred and its sharp part; and the density [`Self::next`] picks
    /// `l` with. `l` may be behind the surface when it is glass.
    pub(super) fn parts(&self, l: V3) -> (V3, V3, f32) {
        const NONE: (V3, V3, f32) = ([0.; 3], [0.; 3], 0.);
        let nl = dot(self.n, l);
        let lv = self.lambda(self.nv);
        if nl < 0. {
            let Some(g) = &self.glass else { return NONE };
            let nl = -nl;
            let ll = self.lambda(nl);
            let (shape, density, split) = match g.eta {
                // A thin pane: the highlight, seen from behind.
                None => {
                    let h = normalize(add(self.v, add(l, scale(self.n, 2. * nl))));
                    let bell = self.bell(h);
                    (
                        bell * 0.5 / (nl * lv + self.nv * ll).max(1e-6) * nl,
                        bell * 0.5 / (self.nv + lv).max(1e-6),
                        self.split(dot(self.v, h).clamp(0., 1.)),
                    )
                }
                Some(eta) => {
                    let h = normalize(add(scale(self.v, eta), l));
                    let h = if dot(self.n, h) < 0. { scale(h, -1.) } else { h };
                    let (vh, lh) = (dot(self.v, h), dot(l, h));
                    if vh <= 0. || lh >= 0. {
                        return NONE;
                    }
                    let squeeze = -lh / (eta * vh + lh).powi(2).max(1e-12);
                    let seen = self.bell(h) * 2. / (self.nv + lv).max(1e-6) * vh * squeeze;
                    (seen * 2. * nl / (nl + ll).max(1e-6), seen, self.split(vh.min(1.)))
                }
            };
            let chance = 1. - Self::mirrors(split);
            return ([0.; 3], scale(split.1, shape), self.gloss * chance * density);
        }
        if nl <= 0. {
            return NONE;
        }
        let h = normalize(add(self.v, l));
        let split = self.split(dot(self.v, h).clamp(0., 1.));
        let bell = self.bell(h);
        // G2 / (4 nv nl), and G1(v) / (4 nv) for the density.
        let shape = bell * 0.5 / (nl * lv + self.nv * self.lambda(nl)).max(1e-6);
        let density = bell * 0.5 / (self.nv + lv).max(1e-6) * Self::mirrors(split);
        let shine = scale(split.0, shape * nl);
        let left = self.split(nl).0;
        let matte = [0, 1, 2].map(|c| self.diffuse[c] * (1. - left[c]) / PI * nl);
        let (soft, sharp) = if self.sharp { (matte, shine) } else { (add(matte, shine), [0.; 3]) };
        (soft, sharp, self.gloss * density + (1. - self.gloss) * nl / PI)
    }

    /// Where the path goes on: (direction, weight, density). `u` is uniform.
    pub(super) fn next(&self, u: V3) -> Option<(V3, V3, f32)> {
        let (t, b) = frame(self.n);
        let turn = std::f32::consts::TAU * u[1];
        let l = if u[0] < self.gloss {
            let a = self.alpha;
            let v = normalize([a * dot(self.v, t), a * dot(self.v, b), self.nv]);
            let z = (1. - u[2]) * (1. + v[2]) - v[2];
            let r = (1. - z * z).max(0.).sqrt();
            let h = normalize([a * (r * turn.cos() + v[0]), a * (r * turn.sin() + v[1]), z + v[2]]);
            let h = add(add(scale(t, h[0]), scale(b, h[1])), scale(self.n, h[2]));
            let vh = dot(self.v, h);
            let mirrored = normalize(sub(scale(h, 2. * vh), self.v));
            let up = dot(self.n, mirrored);
            // The part of `u` that chose this lobe is uniform again.
            let turned = if u[0] / self.gloss < Self::mirrors(self.split(vh.clamp(0., 1.))) {
                mirrored
            } else {
                match self.glass.as_ref()?.eta {
                    None if up > 0. => sub(mirrored, scale(self.n, 2. * up)),
                    None => return None,
                    Some(eta) => {
                        let k = 1. - eta * eta * (1. - vh * vh);
                        if k <= 0. {
                            return None;
                        }
                        normalize(sub(scale(h, eta * vh - k.sqrt()), scale(self.v, eta)))
                    }
                }
            };
            // A facet can send light to the wrong side of the whole surface.
            if (dot(self.n, turned) > 0.) != (turned == mirrored) {
                return None;
            }
            turned
        } else {
            let r = u[2].sqrt();
            let flat = add(scale(t, r * turn.cos()), scale(b, r * turn.sin()));
            normalize(add(flat, scale(self.n, (1. - u[2]).max(1e-6).sqrt())))
        };
        let (soft, sharp, density) = self.parts(l);
        (density > 1e-8).then(|| (l, scale(add(soft, sharp), 1. / density), density))
    }
}

fn fresnel(f0: V3, cos: f32) -> V3 {
    let edge = (1. - cos).clamp(0., 1.).powi(5);
    f0.map(|f| f + (1. - f) * edge)
}

/// Scene light as display sRGB values. AgX holds detail in deep shadow and
/// lets bright colours fade to white, where the old curve turned shadows
/// into one flat dark colour. A little saturation is given back.
pub fn display(light: [f32; 3]) -> [u8; 3] {
    let [r, g, b] = light.map(|v| if v.is_finite() { v.max(0.) } else { 0. });
    let inset = [
        0.842_479_06 * r + 0.078_433_6 * g + 0.079_223_745 * b,
        0.042_328_242 * r + 0.878_468_64 * g + 0.079_166_13 * b,
        0.042_375_655 * r + 0.078_433_6 * g + 0.879_143 * b,
    ];
    let curve = inset.map(|v| {
        let x = ((v.max(1e-10).log2() + 12.473_93) / 16.5).clamp(0., 1.);
        let (x2, x4) = (x * x, x * x * x * x);
        15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x
            - 0.002_32
    });
    let grey = 0.2126 * curve[0] + 0.7152 * curve[1] + 0.0722 * curve[2];
    let [r, g, b] = curve.map(|v| grey + (v - grey) * 1.2);
    let out = [
        1.196_879 * r - 0.098_020_88 * g - 0.099_029_74 * b,
        -0.052_896_85 * r + 1.151_903_1 * g - 0.098_961_18 * b,
        -0.052_971_636 * r - 0.098_043_45 * g + 1.151_073_7 * b,
    ];
    out.map(|v| (v.clamp(0., 1.) * 255.).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: V3 = [0., 0., 1.];

    fn skin(metallic: f32, rough: f32) -> Skin {
        let (transmission, ior) = (0., 1.5);
        Skin { color: [1.; 3], metallic, rough, transmission, ior, solid: true, inside: false }
    }

    fn leaning(tilt: f32) -> V3 {
        [tilt.sin(), 0., tilt.cos()]
    }

    /// Adds up (light, density) over every direction, in even cells.
    fn total(s: &Surface) -> (f64, f64) {
        let steps = 500;
        let (mut light, mut density) = (0f64, 0f64);
        for i in 0..2 * steps {
            let z = (i as f32 + 0.5) / steps as f32 - 1.;
            let r = (1. - z * z).sqrt();
            for j in 0..steps {
                let p = std::f32::consts::TAU * (j as f32 + 0.5) / steps as f32;
                let (l, d) = s.eval([r * p.cos(), r * p.sin(), z]);
                light += f64::from(l[0]);
                density += f64::from(d);
            }
        }
        let cell = std::f64::consts::TAU / f64::from(steps * steps);
        (light * cell, density * cell)
    }

    /// Every (direction, weight) that `count` even samples give.
    fn sampled(s: &Surface, count: u32) -> Vec<(V3, V3)> {
        (0..count)
            .filter_map(|i| s.next(even3(i, [0.3, 0.7, 0.1])).map(|(l, w, _)| (l, w)))
            .collect()
    }

    #[test]
    fn glass_keeps_energy_and_its_density_adds_up_to_one() {
        for solid in [true, false] {
            for inside in [false, true] {
                for tilt in [0.2f32, 0.6, 1.2] {
                    let glass = |rough| {
                        let skin = Skin { transmission: 1., solid, inside, ..skin(0., rough) };
                        Surface::new(UP, leaning(tilt), &skin)
                    };
                    let what = format!("solid {solid} inside {inside} tilt {tilt}");
                    let s = glass(0.5);
                    let (light, density) = total(&s);
                    assert!((0.7..1.02).contains(&light), "{what}: sends on {light}");
                    assert!((0.8..1.02).contains(&density), "{what}: density {density}");
                    let count = 40_000;
                    let found: f64 =
                        sampled(&s, count).iter().map(|(_, w)| f64::from(w[0])).sum::<f64>()
                            / f64::from(count);
                    assert!((found - light).abs() < 0.03, "{what}: {found} vs {light}");
                    // Clear glass loses nothing at all.
                    let clear = sampled(&glass(0.04), 4000);
                    let kept = clear.iter().map(|(_, w)| w[0]).sum::<f32>() / 4000.;
                    assert!((0.98..1.001).contains(&kept), "{what}: clear keeps {kept}");
                }
            }
        }
    }

    #[test]
    fn glass_bends_light_by_snells_law_and_traps_it_at_a_flat_angle() {
        let glass = |tilt: f32, inside, solid| {
            let skin = Skin { transmission: 1., inside, solid, ..skin(0., 0.) };
            sampled(&Surface::new(UP, leaning(tilt), &skin), 4000)
        };
        for (tilt, inside, ratio) in [(0.9f32, false, 1. / 1.5), (0.5, true, 1.5)] {
            let all = glass(tilt, inside, true);
            let through: Vec<_> = all.iter().filter(|(l, _)| l[2] < 0.).collect();
            let right = through.iter().filter(|(l, _)| (l[0] + tilt.sin() * ratio).abs() < 0.02);
            assert!(right.count() * 100 > through.len() * 95, "{tilt} {inside}");
            let mirrored = 1. - through.len() as f32 / all.len() as f32;
            let expected = dielectric(tilt.cos(), ratio);
            assert!((mirrored - expected).abs() < 0.02, "{mirrored} vs {expected}");
        }
        // Past 41.8 degrees nothing leaves glass.
        let left = glass(1.0, true, true).iter().filter(|(l, _)| l[2] < 0.).count();
        assert!(left < 5, "{left} got out");
        // A thin pane lets it go straight on, from either side.
        for inside in [false, true] {
            let all = glass(1.0, inside, false);
            let through: Vec<_> = all.iter().filter(|(l, _)| l[2] < 0.).collect();
            let straight = through.iter().filter(|(l, _)| dot(*l, leaning(1.0)) < -0.999);
            assert!(through.len() > 3000 && straight.count() * 100 > through.len() * 95);
        }
        assert!((dielectric(1., 1. / 1.5) - 0.04).abs() < 1e-4);
        assert_eq!(dielectric(0.5, 1.5), 1.);
    }

    #[test]
    fn metals_mirror_in_their_own_colour() {
        let gold = Skin { color: [1., 0.7, 0.3], ..skin(1., 0.1) };
        for (tilt, least_blue) in [(0.1f32, 0.28), (1.45, 0.5)] {
            let all = sampled(&Surface::new(UP, leaning(tilt), &gold), 4000);
            let mean = |c: usize| all.iter().map(|(_, w)| w[c]).sum::<f32>() / all.len() as f32;
            assert!(mean(0) > mean(1) && mean(1) > mean(2), "{tilt}");
            assert!(mean(2) > least_blue, "{tilt}: {}", mean(2));
        }
    }

    /// Under even light from everywhere a surface never sends back more than
    /// arrives, the density adds up to one, and sampling finds the same sum.
    #[test]
    fn surfaces_keep_energy_and_their_density_adds_up() {
        for (metallic, rough) in [(0., 0.1), (0., 0.5), (0., 1.), (1., 0.3), (1., 0.8)] {
            for tilt in [0.2f32, 0.8, 1.3] {
                let v = [tilt.sin(), 0., tilt.cos()];
                let s = Surface::new(UP, v, &skin(metallic, rough));
                let (mut sum, mut total) = (0f64, 0f64);
                let steps = 900;
                for i in 0..steps {
                    for j in 0..steps {
                        let z = (i as f32 + 0.5) / steps as f32;
                        let p = std::f32::consts::TAU * (j as f32 + 0.5) / steps as f32;
                        let r = (1. - z * z).sqrt();
                        let (light, density) = s.eval([r * p.cos(), r * p.sin(), z]);
                        sum += f64::from(light[0]);
                        total += f64::from(density);
                    }
                }
                let cell = std::f64::consts::TAU / f64::from(steps * steps);
                let (sum, total) = (sum * cell, total * cell);
                assert!(sum < 1.02, "{metallic} {rough} {tilt}: sends back {sum}");
                let count = 40_000;
                let (mut found, mut kept) = (0f64, 0u32);
                for i in 0..count {
                    let [a, b] = even(i, [0.3, 0.7]);
                    let c = (f64::from(i) * 0.437_016_024).fract() as f32;
                    if let Some((l, w, _)) = s.next([c, a, b])
                        && l[2] > 0.
                    {
                        found += f64::from(w[0]);
                        kept += 1;
                    }
                }
                // The density adds up to one, less what the highlight sends
                // below the surface: those samples are dropped. Seen from
                // above that is a² / (1 + a²), 0.29 at roughness 0.8.
                let kept = f64::from(kept) / f64::from(count);
                assert!((total - kept).abs() < 0.02, "{metallic} {rough} {tilt}: {total} {kept}");
                let found = found / f64::from(count);
                assert!((found - sum).abs() < 0.03, "{metallic} {rough} {tilt}: {found} vs {sum}");
            }
        }
    }

    #[test]
    fn even_points_fill_every_cell() {
        let mut cells = [0; 16];
        for i in 0..64 {
            let [x, y] = even(i, [0.41, 0.87]);
            cells[(y * 4.) as usize * 4 + (x * 4.) as usize] += 1;
        }
        assert!(cells.iter().all(|n| (2..=6).contains(n)), "{cells:?}");
    }

    #[test]
    fn the_curve_rises_and_keeps_shadow_detail() {
        let grey = |v: f32| display([v; 3])[1];
        assert_eq!(grey(0.), 0);
        assert!((115..140).contains(&grey(0.18)), "middle grey {}", grey(0.18));
        assert!(grey(0.01) >= grey(0.005) + 4 && grey(0.005) > grey(0.002));
        assert!(grey(16.) > 245);
        assert_eq!(display([f32::NAN; 3]), [0; 3]);
    }
}
