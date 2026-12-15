//! Small `.blend` files built by hand, in the layouts of several versions.

use std::io::Write;
use std::path::Path;

use super::read_bytes;
use crate::{Model, ReadError};

enum Value<'v> {
    Int(i64),
    Floats(&'v [f32]),
    Text(&'v str),
    /// The address of another block.
    To(u64),
    /// A list whose first item is there.
    List(u64),
}
use Value::{Floats, Int, List, Text, To};

/// Type, name; `*` for pointers, `[n]` for arrays.
type Fields = &'static [(&'static str, &'static str)];

const COMMON: &[(&str, Fields)] = &[
    // Raw blocks name structure 0.
    ("Link", &[("Link", "*next"), ("Link", "*prev")]),
    ("ListBase", &[("void", "*first"), ("void", "*last")]),
    ("ID", &[("char", "name[66]"), ("char", "_pad[2]")]),
    (
        "Object",
        &[
            ("ID", "id"),
            ("short", "type"),
            ("short", "partype"),
            ("short", "rotmode"),
            ("short", "_pad"),
            ("Object", "*parent"),
            ("void", "*data"),
            ("float", "loc[3]"),
            ("float", "rot[3]"),
            ("float", "size[3]"),
        ],
    ),
    ("Scene", &[("ID", "id"), ("ListBase", "view_layers")]),
    ("ViewLayer", &[("ViewLayer", "*next"), ("ViewLayer", "*prev"), ("ListBase", "object_bases")]),
    (
        "Base",
        &[
            ("Base", "*next"),
            ("Base", "*prev"),
            ("Object", "*object"),
            ("int", "flag"),
            ("int", "_p"),
        ],
    ),
    (
        "Material",
        &[("ID", "id"), ("float", "r"), ("float", "g"), ("float", "b"), ("float", "metallic")],
    ),
];

const COUNTS: [(&str, &str); 4] =
    [("int", "totvert"), ("int", "totedge"), ("int", "totpoly"), ("int", "totloop")];

const OLD_MESH: &[(&str, Fields)] = &[
    (
        "Mesh",
        &[
            ("ID", "id"),
            COUNTS[0],
            COUNTS[1],
            COUNTS[2],
            COUNTS[3],
            ("Material", "**mat"),
            ("MVert", "*mvert"),
            ("MPoly", "*mpoly"),
            ("MLoop", "*mloop"),
            ("MLoopUV", "*mloopuv"),
        ],
    ),
    ("MVert", &[("float", "co[3]"), ("short", "no[3]"), ("char", "flag"), ("char", "bweight")]),
    ("MPoly", &[("int", "loopstart"), ("int", "totloop"), ("short", "mat_nr"), ("short", "flag")]),
    ("MLoop", &[("int", "v"), ("int", "e")]),
    ("MLoopUV", &[("float", "uv[2]"), ("int", "flag")]),
];

const NEW_MESH: &[(&str, Fields)] = &[
    (
        "Mesh",
        &[
            ("ID", "id"),
            COUNTS[0],
            COUNTS[1],
            COUNTS[2],
            COUNTS[3],
            ("Material", "**mat"),
            ("int", "*poly_offset_indices"),
            ("AttributeStorage", "attribute_storage"),
        ],
    ),
    (
        "AttributeStorage",
        &[("Attribute", "*dna_attributes"), ("int", "dna_attributes_num"), ("int", "_pad")],
    ),
    (
        "Attribute",
        &[
            ("char", "*name"),
            ("short", "data_type"),
            ("char", "domain"),
            ("char", "storage_type"),
            ("int", "_pad"),
            ("void", "*data"),
        ],
    ),
    ("AttributeArray", &[("void", "*data"), ("void", "*sharing_info"), ("int64_t", "size")]),
];

struct Builder {
    structs: Vec<(&'static str, Fields)>,
    pointer: usize,
    /// The header and block heads of Blender 5.
    large: bool,
    out: Vec<u8>,
}

impl Builder {
    fn new(version: u32, pointer: usize) -> Self {
        let large = version >= 500;
        let mesh = if large { NEW_MESH } else { OLD_MESH };
        let header = match (large, pointer) {
            (true, _) => format!("BLENDER17-01v{version:04}"),
            (_, 4) => format!("BLENDER_v{version}"),
            _ => format!("BLENDER-v{version}"),
        };
        let structs = COMMON.iter().chain(mesh).copied().collect();
        Self { structs, pointer, large, out: header.into_bytes() }
    }

    fn size(&self, ty: &str) -> usize {
        match ty {
            "char" => 1,
            "short" => 2,
            "int" | "float" => 4,
            "int64_t" => 8,
            "void" => 0,
            name => {
                let fields = self.structs.iter().find(|s| s.0 == name).unwrap().1;
                fields.iter().map(|(ty, name)| self.field(ty, name)).sum()
            }
        }
    }

    fn field(&self, ty: &str, name: &str) -> usize {
        let each = if name.starts_with('*') { self.pointer } else { self.size(ty) };
        let count = name.split_once('[').map_or(1, |(_, n)| n[..n.len() - 1].parse().unwrap());
        each * count
    }

    fn address(&self, to: u64) -> Vec<u8> {
        to.to_le_bytes()[..self.pointer].to_vec()
    }

    /// The bytes of one struct.
    fn make(&self, ty: &str, values: &[(&str, Value)]) -> Vec<u8> {
        let fields = self.structs.iter().find(|s| s.0 == ty).unwrap().1;
        let mut out = Vec::new();
        for (ty, name) in fields {
            let plain = name.trim_start_matches('*').split('[').next().unwrap();
            let size = self.field(ty, name);
            let mut bytes = match values.iter().find(|v| v.0 == plain).map(|v| &v.1) {
                None => Vec::new(),
                Some(Int(v)) => v.to_le_bytes().to_vec(),
                Some(Floats(v)) => v.iter().flat_map(|v| v.to_le_bytes()).collect(),
                Some(Text(t)) => t.as_bytes().to_vec(),
                Some(To(a) | List(a)) => self.address(*a),
            };
            bytes.resize(size, 0);
            out.extend(bytes);
        }
        for (name, _) in values {
            let known =
                |f: &&(&str, &str)| f.1.trim_start_matches('*').split('[').next() == Some(name);
            assert!(fields.iter().any(|f| known(&f)), "{ty} has no {name}");
        }
        out
    }

    fn block(&mut self, code: &str, address: u64, ty: &str, count: usize, data: &[u8]) {
        let sdna = self.structs.iter().position(|s| s.0 == ty).unwrap() as u32;
        let mut head = code.as_bytes().to_vec();
        head.resize(4, 0);
        if self.large {
            head.extend(sdna.to_le_bytes());
            head.extend(address.to_le_bytes());
            head.extend((data.len() as u64).to_le_bytes());
            head.extend((count as u64).to_le_bytes());
        } else {
            head.extend((data.len() as u32).to_le_bytes());
            head.extend(self.address(address));
            head.extend(sdna.to_le_bytes());
            head.extend((count as u32).to_le_bytes());
        }
        self.out.extend(head);
        self.out.extend(data);
    }

    fn one(&mut self, code: &str, address: u64, ty: &str, values: &[(&str, Value)]) {
        let data = self.make(ty, values);
        self.block(code, address, ty, 1, &data);
    }

    fn raw(&mut self, address: u64, data: &[u8]) {
        self.block("DATA", address, "Link", 1, data);
    }

    fn finish(mut self) -> Vec<u8> {
        let mut names: Vec<&str> = Vec::new();
        let mut types = vec!["char", "short", "int", "float", "int64_t", "void"];
        types.extend(self.structs.iter().map(|s| s.0));
        for (_, name) in self.structs.iter().flat_map(|s| s.1) {
            if !names.contains(name) {
                names.push(name);
            }
        }
        let mut dna = b"SDNA".to_vec();
        for (tag, list) in [(b"NAME", &names), (b"TYPE", &types)] {
            dna.extend(tag);
            dna.extend((list.len() as u32).to_le_bytes());
            list.iter().for_each(|n| dna.extend([n.as_bytes(), b"\0"].concat()));
            dna.resize(dna.len().next_multiple_of(4), 0);
        }
        dna.extend(b"TLEN");
        types.iter().for_each(|t| dna.extend((self.size(t) as u16).to_le_bytes()));
        dna.resize(dna.len().next_multiple_of(4), 0);
        dna.extend(b"STRC");
        dna.extend((self.structs.len() as u32).to_le_bytes());
        let place = |list: &[&str], x: &str| list.iter().position(|n| *n == x).unwrap() as u16;
        for (name, fields) in &self.structs {
            dna.extend(place(&types, name).to_le_bytes());
            dna.extend((fields.len() as u16).to_le_bytes());
            for (ty, name) in *fields {
                dna.extend(place(&types, ty).to_le_bytes());
                dna.extend(place(&names, name).to_le_bytes());
            }
        }
        self.block("DNA1", 9, "Link", 1, &dna);
        self.block("ENDB", 0, "Link", 0, &[]);
        self.out
    }
}

const POINTS: [[f32; 3]; 5] =
    [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0], [1.0, 0.5, 0.0]];
/// An arrowhead: a hollow quad, then a triangle.
const CORNERS: [i32; 7] = [0, 4, 1, 2, 0, 2, 3];
const UVS: [[f32; 2]; 7] =
    [[0.0, 0.0], [0.5, 0.25], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

/// A scene with a mesh turned a quarter about X on a parent, and a hidden one.
fn scene(version: u32, pointer: usize) -> Vec<u8> {
    let mut b = Builder::new(version, pointer);
    let quarter = std::f32::consts::FRAC_PI_2;
    b.one("SC", 100, "Scene", &[("id", Text("SCScene")), ("view_layers", List(101))]);
    b.one("DATA", 101, "ViewLayer", &[("object_bases", List(102))]);
    b.one("DATA", 102, "Base", &[("next", To(103)), ("object", To(200)), ("flag", Int(2))]);
    b.one("DATA", 103, "Base", &[("next", To(104)), ("object", To(201)), ("flag", Int(2))]);
    // Hidden with H.
    b.one("DATA", 104, "Base", &[("object", To(202)), ("flag", Int(2 | 32))]);
    let size = || ("size", Floats(&[1.0, 1.0, 1.0]));
    b.one(
        "OB",
        200,
        "Object",
        &[("id", Text("OBStand")), ("loc", Floats(&[10.0, 0.0, 0.0])), size()],
    );
    for (address, name) in [(201, "OBSign"), (202, "OBGhost")] {
        let turn = [quarter, 0.0, 0.0];
        b.one(
            "OB",
            address,
            "Object",
            &[
                ("id", Text(name)),
                ("type", Int(1)),
                ("rotmode", Int(1)),
                ("parent", To(200)),
                ("data", To(300)),
                ("rot", Floats(&turn)),
                size(),
            ],
        );
    }
    let colour = [("r", Floats(&[0.5])), ("g", Floats(&[0.25])), ("b", Floats(&[0.125]))];
    let [r, g, blue] = colour;
    b.one(
        "MA",
        400,
        "Material",
        &[("id", Text("MAPaint")), r, g, blue, ("metallic", Floats(&[1.0]))],
    );

    let i32s = |v: &[i32]| -> Vec<u8> { v.iter().flat_map(|v| v.to_le_bytes()).collect() };
    let f32s = |v: &[f32]| -> Vec<u8> { v.iter().flat_map(|v| v.to_le_bytes()).collect() };
    let mut mesh = vec![
        ("id", Text("MESign")),
        ("totvert", Int(5)),
        ("totpoly", Int(2)),
        ("totloop", Int(7)),
        ("mat", To(301)),
    ];
    let materials = b.address(400);
    if version >= 500 {
        let storage = b.make("AttributeStorage", &[("dna_attributes", To(310))]);
        mesh.push(("poly_offset_indices", To(302)));
        let mut bytes = b.make("Mesh", &mesh);
        let at = bytes.len() - storage.len();
        bytes[at..].copy_from_slice(&storage);
        b.block("ME", 300, "Mesh", 1, &bytes);
        b.raw(302, &i32s(&[0, 4, 7]));
        // Name, type, domain, values.
        let list = [
            ("position", 7, 0, f32s(POINTS.as_flattened())),
            (".corner_vert", 3, 3, i32s(&CORNERS)),
            ("UVMap", 6, 3, f32s(UVS.as_flattened())),
        ];
        let mut all = Vec::new();
        for (i, (_, ty, domain, _)) in list.iter().enumerate() {
            let at = 320 + 10 * i as u64;
            let (name, data) = (("name", To(at)), ("data", To(at + 1)));
            all.extend(b.make(
                "Attribute",
                &[name, ("data_type", Int(*ty)), ("domain", Int(*domain)), data],
            ));
        }
        b.block("DATA", 310, "Attribute", 3, &all);
        for (i, (name, _, _, values)) in list.iter().enumerate() {
            let at = 320 + 10 * i as u64;
            b.raw(at, format!("{name}\0").as_bytes());
            b.one("DATA", at + 1, "AttributeArray", &[("data", To(at + 2))]);
            b.raw(at + 2, values);
        }
    } else {
        let parts =
            [("mvert", To(303)), ("mpoly", To(304)), ("mloop", To(305)), ("mloopuv", To(306))];
        mesh.extend(parts);
        b.one("ME", 300, "Mesh", &mesh);
        let verts: Vec<u8> =
            POINTS.iter().flat_map(|p| b.make("MVert", &[("co", Floats(p))])).collect();
        b.block("DATA", 303, "MVert", 5, &verts);
        let polys: Vec<u8> = [(0, 4), (4, 3)]
            .iter()
            .flat_map(|(start, n)| {
                let smooth = ("flag", Int(1));
                b.make("MPoly", &[("loopstart", Int(*start)), ("totloop", Int(*n)), smooth])
            })
            .collect();
        b.block("DATA", 304, "MPoly", 2, &polys);
        let loops: Vec<u8> =
            CORNERS.iter().flat_map(|v| b.make("MLoop", &[("v", Int((*v).into()))])).collect();
        b.block("DATA", 305, "MLoop", 7, &loops);
        let uvs: Vec<u8> =
            UVS.iter().flat_map(|u| b.make("MLoopUV", &[("uv", Floats(u))])).collect();
        b.block("DATA", 306, "MLoopUV", 7, &uvs);
    }
    b.raw(301, &materials);
    b.finish()
}

fn open(bytes: &[u8]) -> Result<Model, ReadError> {
    let mut model = read_bytes(bytes.to_vec(), Path::new(""))?;
    model.finish(bytes.len() as u64);
    Ok(model)
}

#[test]
fn every_layout_gives_the_same_scene() {
    let old = open(&scene(279, 8)).unwrap();
    assert_eq!(old.warnings, Vec::<String>::new());
    let [mesh] = &old.meshes[..] else {
        panic!("{} meshes: the hidden one shows", old.meshes.len())
    };
    assert_eq!(mesh.name, "Sign");
    assert_eq!((old.source_faces, old.source_quads, mesh.indices.len()), (2, 1, 9));
    // Standing up in Blender, Z up; in the model Y is up.
    let (low, high) = old.bounds().unwrap();
    let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
    assert!(close(low, [10.0, 0.0, 0.0]) && close(high, [12.0, 2.0, 0.0]), "{low:?} {high:?}");
    // Both faces look along +Z in the model: the quad's front is turned over
    // by its hollow corner's order only if it were cut wrongly.
    for t in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        assert!(area > 0.0, "{a:?} {b:?} {c:?}");
    }
    assert!(mesh.normals.iter().all(|n| close(*n, [0.0, 0.0, 1.0])));
    for (p, uv) in mesh.positions.iter().zip(&mesh.uvs) {
        assert!(
            (uv[0] - (p[0] - 10.0) / 2.0).abs() < 1e-5 && (1.0 - uv[1] - p[1] / 2.0).abs() < 1e-5
        );
    }
    let paint = &old.materials[mesh.material.unwrap()];
    assert_eq!((paint.name.as_str(), paint.metallic), ("Paint", 1.0));
    assert_eq!(paint.base_color, [0.5, 0.25, 0.125, 1.0]);

    for other in [scene(279, 4), scene(503, 8)] {
        let other = open(&other).unwrap();
        assert_eq!((&other.meshes, &other.materials), (&old.meshes, &old.materials));
    }
}

#[test]
fn packed_files_open_like_plain_ones() {
    let plain = scene(503, 8);
    let want = open(&plain).unwrap().meshes;
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(&plain).unwrap();
    assert_eq!(open(&gzip.finish().unwrap()).unwrap().meshes, want);
    // Blender packs in pieces and puts a seek table behind them.
    let pack = |b: &[u8]| {
        ruzstd::encoding::compress_to_vec(b, ruzstd::encoding::CompressionLevel::Fastest)
    };
    let (a, b) = plain.split_at(plain.len() / 2);
    let table = [0x5E, 0x2A, 0x4D, 0x18, 4, 0, 0, 0, 1, 2, 3, 4];
    let zstd = [pack(a), pack(b), table.to_vec()].concat();
    assert_eq!(open(&zstd).unwrap().meshes, want);
}

#[test]
fn files_that_cannot_be_read_say_why() {
    let refused = |bytes: &[u8]| open(bytes).unwrap_err().to_string();
    assert!(refused(b"BLENDER-V279rest").contains("big-endian"));
    assert!(refused(b"BLENDER17-02v0600rest").contains("newer Blender"));
    assert!(refused(b"not a blend").contains("not a Blender file"));
    assert!(refused(b"BLENDER-v279").contains("damaged"));
    assert!(refused(&[0x28, 0xB5, 0x2F, 0xFD, 1, 2, 3, 4, 5]).contains("damaged"));
}

#[test]
fn damaged_files_never_panic() {
    for bytes in [scene(279, 4), scene(503, 8)] {
        for end in 0..bytes.len() {
            let _ = open(&bytes[..end]);
        }
        for at in 0..bytes.len() {
            for flip in [0x01, 0x80, 0xFF] {
                let mut copy = bytes.clone();
                copy[at] ^= flip;
                let _ = open(&copy);
            }
        }
    }
}
