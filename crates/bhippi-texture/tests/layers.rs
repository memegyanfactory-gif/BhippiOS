//! G3.10 layer stack (acceptance C14): fills, masks, folders and the blend
//! of every mode in every channel against the documented formulas; the
//! stack as text commands.

mod common;

use bhippi_texture::layers::{LayerSource, MaskOp, MaskSource};
use bhippi_texture::{BlendMode, Channel, Image, Layer, LayerStack, Mask, TextureDoc};
use common::*;

const COLOUR: Channel = Channel::BaseColor;
const ROUGH: Channel = Channel::Roughness;

/// The documented table, written out again by hand for the test.
fn formula(mode: BlendMode, a: f32, b: f32) -> f32 {
    match mode {
        BlendMode::Normal | BlendMode::NormalDetail => b,
        BlendMode::Multiply => a * b,
        BlendMode::Screen => a + b - a * b,
        BlendMode::Overlay if a < 0.5 => 2.0 * a * b,
        BlendMode::Overlay => 2.0 * a + 2.0 * b - 2.0 * a * b - 1.0,
        BlendMode::SoftLight => a * a - 2.0 * a * a * b + 2.0 * a * b,
        BlendMode::Add => (a + b).min(1.0),
        BlendMode::Subtract => (a - b).max(0.0),
        BlendMode::Darken => a.min(b),
        BlendMode::Lighten => a.max(b),
        BlendMode::Difference => (a - b).abs(),
        BlendMode::LinearBurn => (a + b - 1.0).max(0.0),
        BlendMode::Disabled => a,
    }
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.map(|x| x / l)
}

/// What one texel should be: `b` over `a` at weight `w`.
fn expected(c: Channel, mode: BlendMode, a: [f32; 3], b: [f32; 3], w: f32) -> Vec<f32> {
    if c != Channel::Normal {
        return (0..c.components() as usize)
            .map(|i| a[i] + (formula(mode, a[i], b[i]) - a[i]) * w)
            .collect();
    }
    let dec = |v: [f32; 3]| v.map(|x| x * 2.0 - 1.0);
    let (na, nb) = (unit(dec(a)), dec(b));
    let ea = na.map(|x| 0.5 + 0.5 * x);
    let top = match mode {
        BlendMode::Disabled => na,
        BlendMode::NormalDetail => [na[0] + nb[0], na[1] + nb[1], na[2] * nb[2]],
        _ => [0, 1, 2].map(|i| formula(mode, ea[i], b[i]) * 2.0 - 1.0),
    };
    unit([0, 1, 2].map(|i| na[i] + (top[i] - na[i]) * w)).map(|x| 0.5 + 0.5 * x).to_vec()
}

#[test]
fn every_blend_mode_in_every_channel_follows_its_formula() {
    let mut checked = 0;
    for mode in BlendMode::ALL {
        for c in Channel::ALL {
            for (a, b) in [(0.2, 0.7), (0.8, 0.3), (0.6, 0.9), (0.0, 1.0), (1.0, 0.0), (0.5, 0.5)] {
                for w in [0.0, 0.35, 1.0] {
                    let (a, b) = ([a, 0.4, 0.9], [b, 0.6, 0.8]);
                    let top = Layer::fill("layer", &[(c, &b)])
                        .with_blend(c, mode)
                        .with_opacity(w)
                        .with_mask(Mask::image(Image::filled(2, 2, &[1.0])));
                    let stack = LayerStack { layers: vec![Layer::fill("below", &[(c, &a)]), top] };
                    let got = stack.evaluate(2, None).get(c).get(1, 1).to_vec();
                    let want = expected(c, mode, a, b, w);
                    assert_eq!(got.len(), want.len());
                    for (g, v) in got.iter().zip(&want) {
                        assert!(
                            (g - v).abs() < 2e-5,
                            "{mode:?} {c:?} {a:?} {b:?} {w}: {got:?} {want:?}"
                        );
                    }
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 13 * 8 * 6 * 3);
}

#[test]
fn an_empty_stack_is_the_default_material() {
    let set = LayerStack::new().evaluate(4, None);
    for c in Channel::ALL {
        assert_eq!(set.get(c).channels, c.components());
        assert_eq!(set.get(c).get(3, 0), c.default_value());
    }
}

#[test]
fn a_mask_lets_the_layer_through_where_it_is_white() {
    let mut mask = Image::new(4, 4, 1);
    mask.set(1, 2, &[1.0]);
    mask.set(2, 2, &[0.25]);
    let fill = Layer::fill("f", &[(ROUGH, &[1.0])]);
    let run = |m: Mask| {
        let stack = LayerStack { layers: vec![fill.clone().with_mask(m)] };
        stack.evaluate(4, None).get(ROUGH).data.clone()
    };
    let out = run(Mask::image(mask.clone()));
    assert_eq!((out[9], out[10], out[0]), (1.0, 0.625, 0.5));
    let out = run(Mask { invert: true, ..Mask::image(mask.clone()) });
    assert_eq!((out[9], out[10], out[0]), (0.5, 0.875, 1.0));
}

#[test]
fn mask_parts_combine_by_their_operation() {
    for (op, want) in [
        (MaskOp::Replace, 0.5),
        (MaskOp::Multiply, 0.4),
        (MaskOp::Add, 1.0),
        (MaskOp::Subtract, 0.3),
        (MaskOp::Max, 0.8),
        (MaskOp::Min, 0.5),
    ] {
        let parts = vec![(MaskSource::Value(0.8), MaskOp::Replace), (MaskSource::Value(0.5), op)];
        let got = Mask { parts, invert: false }.evaluate(1, None)[0];
        assert!((got - want).abs() < 1e-6, "{op:?}: {got}");
    }
}

#[test]
fn channels_have_their_own_blend_and_opacity() {
    let below = Layer::fill("b", &[(COLOUR, &[0.8, 0.4, 0.2]), (ROUGH, &[0.2])]);
    let top = Layer::fill("t", &[(COLOUR, &[0.5, 0.5, 0.5]), (ROUGH, &[1.0])])
        .with_blend(COLOUR, BlendMode::Multiply)
        .with_channel_opacity(ROUGH, 0.5)
        .with_opacity(0.5);
    let set = LayerStack { layers: vec![below, top] }.evaluate(1, None);
    for (got, want) in set.get(COLOUR).data.iter().zip([0.6, 0.3, 0.15]) {
        assert!((got - want).abs() < 1e-6);
    }
    assert!((set.get(ROUGH).data[0] - 0.4).abs() < 1e-6);
    // A channel no layer gives stays as it was.
    assert_eq!(set.get(Channel::Metallic).data[0], 0.0);
}

#[test]
fn a_folder_mixes_its_result_in_by_its_own_mask() {
    let inner = vec![
        Layer::fill("a", &[(ROUGH, &[0.9])]),
        Layer::fill("b", &[(ROUGH, &[0.5])]).with_blend(ROUGH, BlendMode::Multiply),
    ];
    let folder = Layer::group("g", inner.clone()).with_opacity(0.5);
    let below = Layer::fill("below", &[(ROUGH, &[0.1]), (Channel::Metallic, &[1.0])]);
    let set = LayerStack { layers: vec![below.clone(), folder.clone()] }.evaluate(2, None);
    // Inside: 0.9 · 0.5 = 0.45; half of it over 0.1.
    assert!((set.get(ROUGH).data[0] - 0.275).abs() < 1e-6);
    assert_eq!(set.get(Channel::Metallic).data[0], 1.0);
    // At full opacity a folder changes nothing about its layers.
    let open = LayerStack { layers: vec![below.clone(), folder.with_opacity(1.0)] };
    let flat = LayerStack { layers: [vec![below], inner].concat() };
    assert_eq!(open.evaluate(2, None), flat.evaluate(2, None));
}

#[test]
fn image_layers_of_another_size_are_resampled_and_hidden_layers_skipped() {
    let mut img = Image::new(2, 1, 1);
    img.set(1, 0, &[1.0]);
    let l = Layer::images("i", vec![(ROUGH, img)]);
    let set = LayerStack { layers: vec![l.clone()] }.evaluate(4, None);
    assert_eq!(&set.get(ROUGH).data[..4], &[0.0, 0.25, 0.75, 1.0]);
    let hidden = LayerStack { layers: vec![Layer { visible: false, ..l }] };
    assert_eq!(hidden.evaluate(4, None), LayerStack::new().evaluate(4, None));
}

const TEXT: &str = "\
uv_unwrap hard_angle=40 resolution=64 padding=2
bake resolution=64 ao_samples=8 thickness_samples=4
material_apply name=rusty_iron
layer_add_group name=weather
layer_add_fill name=snow folder=weather base_color=[0.9, 0.92, 0.95] roughness=0.8
mask_generator layer=snow kind=dust amount=0.4 noise_strength=0.3
mask_value layer=snow value=0.5 op=multiply
channel_set layer=snow channel=roughness blend=lighten opacity=0.5
layer_add_fill name=tint base_color=0.5
channel_set layer=tint channel=base_color blend=overlay
layer_move layer=tint index=1
layer_set layer=weather opacity=0.75
";

#[test]
fn a_stack_is_saved_as_its_commands_and_read_back_the_same() {
    let mut doc = TextureDoc::from_text(prop(), TEXT).unwrap();
    assert_eq!(doc.to_text(), TEXT);
    let again = TextureDoc::from_text(prop(), &doc.to_text()).unwrap();
    assert_eq!(again.stack(), doc.stack());
    assert_eq!(again.bakes(), doc.bakes());
    assert_eq!(again.textures(64).unwrap(), doc.textures(64).unwrap());

    let names: Vec<&str> = doc.stack().layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["rusty_iron", "tint", "weather"]);
    let LayerSource::Group(inner) = &doc.stack().layers[2].source else { panic!() };
    assert_eq!((inner[0].name.as_str(), inner[0].mask.parts.len()), ("snow", 2));
    assert_eq!(inner[0].blend(ROUGH), BlendMode::Lighten);

    // Undo walks back to the start.
    while doc.undo().is_some() {}
    assert!(doc.uv().is_none() && doc.stack().layers.is_empty());
    assert_eq!(doc.to_text(), "");
}

#[test]
fn bad_commands_name_the_fault_and_change_nothing() {
    let mut doc = TextureDoc::from_text(cube(), "layer_add_fill name=base roughness=0.5").unwrap();
    for (line, code, place, near) in [
        ("layer_add_fil name=a", "unknown_command", "`layer_add_fil`", "layer_add_fill"),
        ("layer_add_fill name=a rougness=1", "unknown_parameter", ".rougness", "roughness"),
        ("layer_add_fill roughness=1", "missing_parameter", ".name", ""),
        ("layer_add_fill name=a", "missing_parameter", "", ""),
        ("layer_add_fill name=a roughness=wet", "wrong_type", ".roughness", ""),
        ("layer_add_fill name=a base_color=[1, 2]", "wrong_type", ".base_color", ""),
        ("layer_add_fill name=a roughness=2", "out_of_range", ".roughness", ""),
        ("layer_add_fill name=a ao=1 ao=1", "repeated_parameter", ".ao", ""),
        ("layer_add_fill name=base ao=1", "name_taken", ".name", ""),
        ("layer_add_fill name=a ao=1 folder=base", "not_a_folder", ".folder", ""),
        ("layer_remove layer=bas", "unknown_layer", ".layer", "base"),
        ("layer_move layer=base index=1", "out_of_range", ".index", ""),
        ("channel_set layer=base channel=roughnes", "unknown_name", ".channel", "roughness"),
        ("channel_set layer=base channel=ao blend=normal_detail", "wrong_channel", ".blend", ""),
        ("mask_generator layer=base kind=edgewear", "unknown_name", ".kind", "edge_wear"),
        ("material_apply name=rusty_irn", "unknown_name", ".name", "rusty_iron"),
        ("bake", "no_uv", "", ""),
        ("uv_unwrap angle_limit=200", "uv_failed", "", ""),
    ] {
        let before = (doc.to_text(), doc.stack().clone());
        let e = doc.run(line).unwrap_err();
        let place = match place.strip_prefix('`') {
            Some(_) => place.to_string(),
            None => format!("{}{place}", line.split(' ').next().unwrap()),
        };
        assert_eq!((e.code, &e.location), (code, &place), "{line}: {e}");
        assert!(!e.message.is_empty() && !e.fix.is_empty(), "{line}");
        if !near.is_empty() {
            assert!(e.did_you_mean.iter().any(|n| n == near), "{line}: {:?}", e.did_you_mean);
        }
        assert_eq!((doc.to_text(), doc.stack().clone()), before, "{line}");
    }
    let e = doc.run_text("# a note\n\nmask_invert layer=base\nmask_invert layer=x").unwrap_err();
    assert!(e.location.starts_with("step 2"), "{}", e.location);
    // A smart mask with nothing baked is refused, not silently empty.
    doc.run("mask_generator layer=base kind=dirt").unwrap();
    assert_eq!(doc.textures(8).unwrap_err().code, "no_bake");
}

#[test]
fn every_listed_command_can_be_run() {
    let mut doc = TextureDoc::from_text(cube(), TEXT).unwrap();
    doc.run_text(
        "uv_pack resolution=64 padding=3\nbake resolution=32\nmask_invert layer=snow\n\
         mask_clear layer=snow\nlayer_remove layer=snow",
    )
    .unwrap();
    let text = doc.to_text();
    for c in bhippi_texture::command::COMMANDS {
        let run = text.lines().any(|l| l.split(' ').next() == Some(c.name));
        assert!(run, "{} is not tried", c.name);
    }
}
