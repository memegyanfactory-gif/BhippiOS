//! G3.12 texture export presets (acceptance C16): the documented files,
//! channel packing and bit depths, read back with our own readers, and a
//! glTF file using them that our glTF reader opens with its picture.

mod common;

use std::path::PathBuf;

use bhippi_formats::picture::{Picture, Pixels, Selection};
use bhippi_texture::export::{ExportError, maps};
use bhippi_texture::{Channel, ExportPreset, FileKind, TextureSet, export, export_as};

/// A folder of this test's own, removed at the end.
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("bhippi-texture-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Dir(d)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A material whose channels all differ, with an even gradient.
fn material() -> TextureSet {
    let mut set = TextureSet::new(16);
    for (i, c) in Channel::ALL.into_iter().enumerate() {
        for y in 0..16 {
            for x in 0..16 {
                let base = x as f32 / 20.0 + y as f32 / 100.0 + 0.03 * i as f32;
                let v = [0, 1, 2].map(|k| (base + 0.02 * k as f32).min(1.0));
                set.get_mut(c).set(x, y, &v);
            }
        }
    }
    set
}

/// What a file holds.
#[derive(Clone, Copy, PartialEq)]
enum Holds {
    /// Base colour, with opacity in alpha.
    ColourAlpha,
    Colour,
    Glow,
    /// OpenGL normal (green up), DirectX normal (green down).
    Normal,
    NormalDx,
    /// R occlusion, G roughness, B metallic.
    Orm,
    /// R metallic, A smoothness.
    MetalSmooth,
    Height,
    Occlusion,
}
use Holds::*;

/// A file's name, contents and bit depth.
type File = (&'static str, Holds, u8);

/// The documented table.
const TABLE: [(ExportPreset, &[File]); 5] = [
    (
        ExportPreset::Bhippi,
        &[
            ("crate_base_color", ColourAlpha, 8),
            ("crate_normal", Normal, 16),
            ("crate_orm", Orm, 8),
            ("crate_height", Height, 16),
            ("crate_emissive", Glow, 8),
        ],
    ),
    (
        ExportPreset::Unreal,
        &[("T_crate_BC", Colour, 8), ("T_crate_N", NormalDx, 8), ("T_crate_ORM", Orm, 8)],
    ),
    (
        ExportPreset::Unity,
        &[
            ("crate_BaseMap", ColourAlpha, 8),
            ("crate_Normal", Normal, 8),
            ("crate_MetallicSmoothness", MetalSmooth, 8),
            ("crate_Occlusion", Occlusion, 8),
            ("crate_Height", Height, 16),
        ],
    ),
    (
        ExportPreset::Godot,
        &[
            ("crate_albedo", ColourAlpha, 8),
            ("crate_normal", Normal, 8),
            ("crate_orm", Orm, 8),
            ("crate_emission", Glow, 8),
            ("crate_height", Height, 16),
        ],
    ),
    (
        ExportPreset::Gltf,
        &[
            ("crate_baseColor", ColourAlpha, 8),
            ("crate_metallicRoughness", Orm, 8),
            ("crate_normal", Normal, 8),
            ("crate_emissive", Glow, 8),
        ],
    ),
];

#[test]
fn every_preset_writes_the_documented_files_and_bit_depths() {
    let dir = Dir::new("files");
    for (preset, files) in TABLE {
        let sub = dir.0.join(preset.name());
        let written = export(&material(), preset, &sub, "crate").unwrap();
        assert_eq!(std::fs::read_dir(&sub).unwrap().count(), files.len());
        for (path, (name, holds, bits)) in written.iter().zip(files) {
            assert_eq!(path.file_name().unwrap().to_str().unwrap(), format!("{name}.png"));
            let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
            let reader = png::Decoder::new(file).read_info().unwrap();
            let info = reader.info();
            let depth = if *bits == 16 { png::BitDepth::Sixteen } else { png::BitDepth::Eight };
            let colour = match holds {
                Height | Occlusion => png::ColorType::Grayscale,
                ColourAlpha | MetalSmooth => png::ColorType::Rgba,
                _ => png::ColorType::Rgb,
            };
            assert_eq!(
                (info.width, info.bit_depth, info.color_type),
                (16, depth, colour),
                "{name}"
            );
        }
    }
}

/// What a file should hold at (x, y), from the documented packing.
fn want(set: &TextureSet, holds: Holds, x: u32, y: u32) -> [f32; 4] {
    let g = |c: Channel, i: usize| set.get(c).get(x, y)[i];
    let rgb = |c: Channel, a: f32| [g(c, 0), g(c, 1), g(c, 2), a];
    let grey = |c: Channel| [g(c, 0), g(c, 0), g(c, 0), 1.0];
    match holds {
        ColourAlpha => rgb(Channel::BaseColor, g(Channel::Opacity, 0)),
        Colour => rgb(Channel::BaseColor, 1.0),
        Glow => rgb(Channel::Emissive, 1.0),
        Normal => rgb(Channel::Normal, 1.0),
        NormalDx => {
            [g(Channel::Normal, 0), 1.0 - g(Channel::Normal, 1), g(Channel::Normal, 2), 1.0]
        }
        Orm => [g(Channel::Ao, 0), g(Channel::Roughness, 0), g(Channel::Metallic, 0), 1.0],
        MetalSmooth => [g(Channel::Metallic, 0), 0.0, 0.0, 1.0 - g(Channel::Roughness, 0)],
        Height => grey(Channel::Height),
        Occlusion => grey(Channel::Ao),
    }
}

fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

#[test]
fn every_preset_in_every_format_reads_back_with_the_documented_packing() {
    let dir = Dir::new("formats");
    let set = material();
    let mut read = 0;
    for (preset, files) in TABLE {
        for kind in FileKind::ALL {
            let sub = dir.0.join(format!("{}-{}", preset.name(), kind.extension()));
            let written = export_as(&set, preset, kind, &sub, "crate").unwrap();
            for (path, (_, holds, bits)) in written.iter().zip(files) {
                let path_text = path.display();
                // People hand these on: no maker's name in them.
                let bytes = std::fs::read(path).unwrap();
                let named = bytes.windows(6).any(|w| w.eq_ignore_ascii_case(b"bhippi"));
                assert!(!named, "{path_text} has a name in it");
                let picture =
                    Picture::open(path).unwrap_or_else(|e| panic!("{path_text}: {}", e.message()));
                let got = picture.decode(Selection::default(), 4096).unwrap();
                assert_eq!((got.width, got.height), (16, 16));
                let step = match got.pixels {
                    Pixels::RgbaF32(_) => 0.0,
                    Pixels::Rgba16(_) => 1.0 / 65535.0,
                    Pixels::Rgba8(_) => 1.0 / 255.0,
                };
                assert_eq!(step == 0.0, kind == FileKind::Exr, "{path_text}");
                // 16 bits stay 16 bits, except in TGA, which has none.
                if *bits == 16 && matches!(kind, FileKind::Png | FileKind::Ktx2) {
                    assert!(step < 1e-4, "{path_text} lost its 16 bits");
                }
                for (x, y) in (0..256).map(|i| (i % 16, i / 16)) {
                    let mut w = want(&set, *holds, x, y);
                    if step == 0.0 && matches!(holds, ColourAlpha | Colour | Glow) {
                        w = [linear(w[0]), linear(w[1]), linear(w[2]), w[3]];
                    }
                    let g = got.texel(x, y);
                    // One-channel files: the first component is the value.
                    let n = if matches!(holds, Height | Occlusion) { 1 } else { 4 };
                    for k in 0..n {
                        assert!(
                            (g[k] - w[k]).abs() <= step * 0.51 + 1e-5,
                            "{path_text} at {x},{y}: {g:?}, {w:?}"
                        );
                    }
                }
                read += 1;
            }
        }
    }
    assert_eq!(read, 22 * 4);
}

#[test]
fn ktx2_files_carry_every_mip_level() {
    let dir = Dir::new("mips");
    let mut set = TextureSet::new(16);
    for (x, y) in (0..256).map(|i| (i % 16, i / 16)) {
        // Black and white squares of one texel: every mip is their mean.
        let v = ((x + y) % 2) as f32;
        set.get_mut(Channel::BaseColor).set(x, y, &[v, v, v]);
        set.get_mut(Channel::Roughness).set(x, y, &[v]);
    }
    let files = export_as(&set, ExportPreset::Gltf, FileKind::Ktx2, &dir.0, "m").unwrap();
    let mip = |i: usize, mip: u32| {
        let p = Picture::open(&files[i]).unwrap();
        assert_eq!(p.info().mips, 5);
        p.decode(Selection { mip, ..Default::default() }, 64).unwrap()
    };
    assert_eq!(mip(0, 4).width, 1);
    // Colour is averaged as light: half the light shows as 0.735, not 0.5.
    assert!((mip(0, 2).texel(1, 1)[0] - 0.7354).abs() < 0.004);
    assert!((mip(1, 2).texel(1, 1)[1] - 0.5).abs() < 0.004);
}

#[test]
fn a_gltf_file_with_the_exported_maps_opens_in_our_reader() {
    let dir = Dir::new("gltf");
    let mesh = common::cube();
    let map = bhippi_texture::unwrap(&mesh, &Default::default()).unwrap();
    let set = material();
    export(&set, ExportPreset::Gltf, &dir.0, "crate").unwrap();
    let (mut pos, mut uvs) = (Vec::new(), Vec::new());
    for t in map.triangles(&mesh) {
        pos.extend(t.pos.iter().flatten().flat_map(|v| v.to_le_bytes()));
        uvs.extend(t.uv.iter().flatten().flat_map(|v| v.to_le_bytes()));
    }
    let n = pos.len() / 12;
    let (p, u) = (pos.len(), uvs.len());
    std::fs::write(dir.0.join("crate.bin"), [pos, uvs].concat()).unwrap();
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
        "nodes":[{{"mesh":0}}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"TEXCOORD_0":1}},"material":0}}]}}],
        "buffers":[{{"uri":"crate.bin","byteLength":{}}}],
        "bufferViews":[{{"buffer":0,"byteLength":{p}}},
            {{"buffer":0,"byteOffset":{p},"byteLength":{u}}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":{n},"type":"VEC3",
                "min":[-0.5,-0.5,-0.5],"max":[0.5,0.5,0.5]}},
            {{"bufferView":1,"componentType":5126,"count":{n},"type":"VEC2"}}],
        "images":[{{"uri":"crate_baseColor.png"}},{{"uri":"crate_metallicRoughness.png"}},
            {{"uri":"crate_normal.png"}},{{"uri":"crate_emissive.png"}}],
        "textures":[{{"source":0}},{{"source":1}},{{"source":2}},{{"source":3}}],
        "materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}},
                "metallicRoughnessTexture":{{"index":1}}}},
            "occlusionTexture":{{"index":1}},"normalTexture":{{"index":2}},
            "emissiveTexture":{{"index":3}},"emissiveFactor":[1,1,1]}}]}}"#,
        p + u
    );
    let path = dir.0.join("crate.gltf");
    std::fs::write(&path, json).unwrap();
    let model = bhippi_formats::read(&path).unwrap();
    assert!(model.warnings.is_empty(), "{:?}", model.warnings);
    let slot = model.materials[0].base_color_texture.unwrap();
    let t = &model.textures[slot];
    assert_eq!((t.width, t.height), (16, 16));
    for (x, y) in (0..256u32).map(|i| (i % 16, i / 16)) {
        let w = want(&set, ColourAlpha, x, y);
        let i = ((y * 16 + x) * 4) as usize;
        for k in 0..4 {
            assert_eq!(t.rgba[i + k], (w[k] * 255.0).round() as u8);
        }
    }
}

#[test]
fn names_that_are_not_plain_are_refused() {
    let dir = Dir::new("names");
    for bad in ["", "../up", "a b", "a/b"] {
        let e = export(&material(), ExportPreset::Bhippi, &dir.0, bad).unwrap_err();
        assert!(matches!(e, ExportError::BadName(_)));
    }
    assert!(!dir.0.exists());
    assert_eq!(ExportPreset::ALL.map(|p| maps(p).len()), [5, 3, 5, 5, 4]);
}
