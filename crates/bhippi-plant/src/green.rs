//! One kind of leaves or flowers of a plant: its shoots, its pictures and its
//! materials.

use bhippi_formats::glb_scene::{SceneMaterial, SceneMesh, ScenePlant};

use crate::Book;
use crate::dress::{Dress, Green};
use crate::grow::{Grown, Shoot};
use crate::mesh::Mesh;
use crate::spec::*;
use crate::{fronds, leaf, spray, tuft};

/// How a plant is asked for.
#[derive(Clone, Copy)]
pub struct Ask {
    pub far: bool,
    /// The colour of thin shoots.
    pub twig: [f64; 3],
}

/// What leaves of this kind say of themselves.
fn plant(s: &Spec, o: &Leaves, l: &LeafSpec) -> ScenePlant {
    ScenePlant {
        kind: if l.petal { "petal" } else { "leaf" },
        through: l.through.map(|x| x as f32 * if l.petal { 1.0 } else { 0.72 }),
        under: [0.9, 0.7, 1.6].map(|k| (1.0 + k * l.under) as f32),
        // Evergreens keep their row in every season.
        seasons: if l.evergreen { 1 } else { 4 },
        season: match s.season.as_str() {
            _ if l.evergreen => 0,
            "spring" => 0,
            "autumn" => 2,
            _ => 1,
        },
        gone: match o.gone {
            Some(g) => g.map(|x| x as f32),
            None if l.petal => [0.04, 1.0, 1.0, 1.0, 1.0],
            None if l.evergreen => [0.0; 5],
            None => [0.14, 0.0, 0.10, 0.55, 1.0],
        },
        wind: s.wind as f32,
    }
}

/// Dresses the shoots and adds the materials. Gives the meshes and how many
/// leaves they are.
#[allow(clippy::too_many_arguments)]
pub fn dressed(
    book: &mut Book,
    s: &Spec,
    o: &Leaves,
    l: &LeafSpec,
    g: &Grown,
    shoots: &[Shoot],
    ask: Ask,
    thin: &mut Mesh,
) -> Result<(Vec<Mesh>, Vec<SceneMesh>, usize), String> {
    let paint = leaf::pictures(l, 256)?;
    // Far off a few large florets stand for many.
    let few = Leaves { per: (o.per / 8).max(4), size: o.size * 2.6, ..o.clone() };
    let many = shoots.len() > 600;
    let o = if ask.far && o.card && !many { &few } else { o };
    let mut green = Green::default();
    let mut picture = None;
    if s.habit == "fronds" && !l.petal {
        fronds::dress(s, l, g, &mut green, ask.far);
    } else if s.habit == "tuft" && !l.petal && std::ptr::eq(o, &s.leaf) {
        tuft::dress(s, o, l, g, &mut green, ask.far);
    } else if o.card && !(ask.far && many) {
        let (one, card) = spray::flat(l, &paint[0], 128)?;
        // Nobody sees the stalks of florets from far off.
        let mut unseen = Mesh::default();
        let thin = if ask.far { &mut unseen } else { thin };
        Dress::flat(s, o, l, card).cut(shoots, &mut green, thin);
        std::mem::swap(&mut green.leaf, &mut green.spray);
        picture = Some(one);
    } else if o.fine >= 1.0 && !ask.far {
        Dress::new(s, o, l).cut(shoots, &mut green, thin);
    } else {
        let summer = Spec { season: "summer".into(), ..s.clone() };
        let one = spray::draw(&Dress::new(&summer, o, l), &paint[0], ask.twig, 224)?;
        let most = match () {
            () if o.card => 1400,
            () if l.petal => 700,
            () if s.habit == "canes" || s.height < 6.0 => 1450,
            () => 2300,
        };
        Dress::new(s, o, l).shoots(shoots, &one, ask.far.then_some(most), &mut green, thin);
        picture = Some(one);
    }
    let name = if l.petal { "petal" } else { "leaf" };
    let like = SceneMaterial {
        base_color: [1.0; 4],
        roughness: l.rough as f32,
        double_sided: true,
        plant: Some(plant(s, o, l)),
        ..SceneMaterial::default()
    };
    let mut out = Vec::new();
    if !green.leaf.q.is_empty() {
        let c = book.picture(name, paint[0].jpeg(true, 90)?);
        let n = book.picture(&format!("{name}_relief"), paint[1].jpeg(false, 88)?);
        let m = book.material(SceneMaterial {
            name: name.into(),
            base_color_texture: Some(c),
            normal_texture: Some(n),
            ..like.clone()
        });
        out.push(green.leaf.scene(name, m));
    }
    if let (Some(one), false) = (picture, green.spray.q.is_empty()) {
        let c = book.picture(&format!("{name}_spray"), one.color);
        let n = book.picture(&format!("{name}_spray_relief"), one.normal);
        let m = book.material(SceneMaterial {
            name: format!("{name} spray"),
            base_color_texture: Some(c),
            normal_texture: Some(n),
            cutoff: 0.4,
            roughness: l.rough.max(0.72) as f32,
            ..like
        });
        out.push(green.spray.scene(&format!("{name}_sprays"), m));
    }
    Ok((vec![green.leaf, green.spray], out, green.n))
}
