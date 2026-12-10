//! 3MF (3D Manufacturing Format): a zip holding `3D/3dmodel.model` (and
//! possibly more model parts). Reads mesh objects, objects made of
//! components, the build items with their transforms, units, and base
//! material / colour group colours. Our own small XML scanner reads the
//! few elements 3MF needs.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::Path;

use crate::ReadError;
use crate::model::{self, Material, Mesh, Model};

type M4 = [[f32; 4]; 4];

/// One XML element: its name and attributes (no text content is needed).
#[derive(Debug)]
struct Tag {
    name: String,
    attrs: HashMap<String, String>,
    /// `<name>` (open), `</name>` (close) or `<name/>` (both).
    open: bool,
    close: bool,
}

/// The elements of an XML document, in order. Comments, declarations and
/// text are skipped; namespace prefixes are dropped from names.
fn tags(xml: &str) -> Vec<Tag> {
    let mut out = Vec::new();
    let b = xml.as_bytes();
    let mut i = 0;
    while let Some(start) = xml[i..].find('<').map(|p| p + i) {
        let rest = &xml[start..];
        if rest.starts_with("<!--") {
            i = rest.find("-->").map_or(xml.len(), |e| start + e + 3);
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            i = rest.find('>').map_or(xml.len(), |e| start + e + 1);
            continue;
        }
        // Find the end of the tag, respecting quotes.
        let mut j = start + 1;
        let mut quote: Option<u8> = None;
        while j < b.len() {
            match (quote, b[j]) {
                (Some(q), c) if c == q => quote = None,
                (None, b'"' | b'\'') => quote = Some(b[j]),
                (None, b'>') => break,
                _ => {}
            }
            j += 1;
        }
        let inner = &xml[start + 1..j.min(xml.len())];
        i = (j + 1).min(xml.len());
        let close = inner.starts_with('/');
        let self_close = inner.ends_with('/');
        let body = inner.trim_start_matches('/').trim_end_matches('/');
        let mut parts = body.splitn(2, |c: char| c.is_whitespace());
        let raw_name = parts.next().unwrap_or("");
        let name = raw_name.rsplit(':').next().unwrap_or(raw_name).to_string();
        let mut attrs = HashMap::new();
        if let Some(a) = parts.next() {
            let mut s = a;
            while let Some(eq) = s.find('=') {
                let key = s[..eq].trim();
                let key = key.rsplit(':').next().unwrap_or(key).to_string();
                let after = s[eq + 1..].trim_start();
                let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else {
                    break;
                };
                let Some(end) = after[1..].find(q) else { break };
                attrs.insert(key, unescape(&after[1..1 + end]));
                s = &after[end + 2..];
            }
        }
        out.push(Tag { name, attrs, open: !close, close: close || self_close });
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn num(t: &Tag, key: &str) -> f32 {
    t.attrs.get(key).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0)
}

fn int(t: &Tag, key: &str) -> Option<usize> {
    t.attrs.get(key).and_then(|v| v.trim().parse::<usize>().ok())
}

/// A 3MF transform: 12 numbers, a 3×4 matrix written row by row of a
/// row-vector convention (m00 m01 m02 m10 … m32).
fn transform(t: &Tag) -> M4 {
    let Some(v) = t.attrs.get("transform") else { return model::IDENTITY };
    let n: Vec<f32> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if n.len() != 12 {
        return model::IDENTITY;
    }
    // Point' = point · M; as column vectors the columns are the rows here.
    [
        [n[0], n[1], n[2], 0.0],
        [n[3], n[4], n[5], 0.0],
        [n[6], n[7], n[8], 0.0],
        [n[9], n[10], n[11], 1.0],
    ]
}

/// "#RRGGBB" or "#RRGGBBAA" to linear RGBA.
fn colour(s: &str) -> Option<[f32; 4]> {
    let h = s.trim().strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    let a = if h.len() >= 8 { byte(6)? } else { 255 };
    let lin = |b: u8| model::srgb_to_linear(f32::from(b) / 255.0);
    Some([lin(byte(0)?), lin(byte(2)?), lin(byte(4)?), f32::from(a) / 255.0])
}

/// Three vertex numbers and the colour key (property group, index).
type Triangle = (u32, u32, u32, Option<(usize, usize)>);

struct Object {
    name: String,
    positions: Vec<[f32; 3]>,
    /// (v1, v2, v3, colour key).
    triangles: Vec<Triangle>,
    /// The object's default colour key (pid, pindex).
    default: Option<(usize, usize)>,
    components: Vec<(usize, M4)>,
}

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let file = std::fs::File::open(path).map_err(|e| ReadError(e.to_string()))?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| ReadError(format!("Not a 3MF package: {e}")))?;
    // The model parts: 3D/3dmodel.model first, then any other .model part.
    let mut names: Vec<String> = zip
        .file_names()
        .filter(|n| n.to_ascii_lowercase().ends_with(".model"))
        .map(str::to_string)
        .collect();
    names.sort_by_key(|n| (!n.eq_ignore_ascii_case("3D/3dmodel.model"), n.clone()));
    if names.is_empty() {
        return Err(ReadError("Not a 3MF package: it has no 3D model part".into()));
    }
    let mut objects: HashMap<(String, usize), Object> = HashMap::new();
    let mut colours: HashMap<usize, Vec<[f32; 4]>> = HashMap::new();
    let mut build: Vec<(String, usize, M4)> = Vec::new();
    let mut unit = 0.001f32;
    for (part_index, name) in names.iter().enumerate() {
        let mut xml = String::new();
        zip.by_name(name)
            .map_err(|e| ReadError(e.to_string()))?
            .read_to_string(&mut xml)
            .map_err(|e| ReadError(format!("{name}: {e}")))?;
        let part = format!("/{name}");
        let mut current: Option<(usize, Object)> = None;
        let mut group: Option<usize> = None;
        for t in tags(&xml) {
            match (t.name.as_str(), t.open) {
                ("model", true) if part_index == 0 => {
                    unit = match t.attrs.get("unit").map(String::as_str) {
                        Some("micron") => 1e-6,
                        Some("centimeter") => 0.01,
                        Some("inch") => 0.0254,
                        Some("foot") => 0.3048,
                        Some("meter") => 1.0,
                        _ => 0.001,
                    };
                }
                ("basematerials" | "colorgroup", true) => {
                    group = int(&t, "id");
                    if let Some(g) = group {
                        colours.entry(g).or_default();
                    }
                }
                ("base" | "color", true) => {
                    let c = t
                        .attrs
                        .get("displaycolor")
                        .or_else(|| t.attrs.get("color"))
                        .and_then(|c| colour(c));
                    if let Some(g) = group {
                        colours.entry(g).or_default().push(c.unwrap_or([0.8, 0.8, 0.8, 1.0]));
                    }
                }
                ("object", true) => {
                    let default = int(&t, "pid").map(|p| (p, int(&t, "pindex").unwrap_or(0)));
                    current = int(&t, "id").map(|id| {
                        (
                            id,
                            Object {
                                name: t
                                    .attrs
                                    .get("name")
                                    .cloned()
                                    .unwrap_or_else(|| format!("Object {id}")),
                                positions: Vec::new(),
                                triangles: Vec::new(),
                                default,
                                components: Vec::new(),
                            },
                        )
                    });
                }
                ("vertex", true) => {
                    if let Some((_, o)) = current.as_mut() {
                        o.positions.push([num(&t, "x"), num(&t, "y"), num(&t, "z")]);
                    }
                }
                ("triangle", true) => {
                    if let Some((_, o)) = current.as_mut()
                        && let (Some(a), Some(b), Some(c)) =
                            (int(&t, "v1"), int(&t, "v2"), int(&t, "v3"))
                    {
                        let key = int(&t, "pid")
                            .or(o.default.map(|d| d.0))
                            .map(|p| (p, int(&t, "p1").or(o.default.map(|d| d.1)).unwrap_or(0)));
                        o.triangles.push((a as u32, b as u32, c as u32, key));
                    }
                }
                ("component", true) => {
                    if let Some((_, o)) = current.as_mut()
                        && let Some(id) = int(&t, "objectid")
                    {
                        o.components.push((id, transform(&t)));
                    }
                }
                ("item", true) => {
                    if let Some(id) = int(&t, "objectid") {
                        let p = t.attrs.get("path").cloned().unwrap_or_else(|| part.clone());
                        build.push((p, id, transform(&t)));
                    }
                }
                _ => {}
            }
            if t.close
                && t.name == "object"
                && let Some((id, o)) = current.take()
            {
                objects.insert((part.clone(), id), o);
            }
            if t.close && matches!(t.name.as_str(), "basematerials" | "colorgroup") {
                group = None;
            }
        }
    }
    let mut out = Model::default();
    let mut material_of: HashMap<(usize, usize), usize> = HashMap::new();
    let scale = model::mul(
        // 3MF is Z-up; the viewer is Y-up: (x, y, z) → (x, z, −y), and the unit.
        &[
            [unit, 0.0, 0.0, 0.0],
            [0.0, 0.0, -unit, 0.0],
            [0.0, unit, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
        &model::IDENTITY,
    );
    let main_part = format!("/{}", names[0]);
    for (p, id, m) in &build {
        let world = model::mul(&scale, m);
        place(
            &objects,
            &colours,
            (p.clone(), *id),
            world,
            &main_part,
            0,
            &mut material_of,
            &mut out,
        );
    }
    if build.is_empty() {
        // No build: every mesh object as it is.
        let keys: Vec<(String, usize)> = objects.keys().cloned().collect();
        for k in keys {
            place(&objects, &colours, k, scale, &main_part, 0, &mut material_of, &mut out);
        }
    }
    out.source_faces = out.meshes.iter().map(|m| m.indices.len() / 3).sum();
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn place(
    objects: &HashMap<(String, usize), Object>,
    colours: &HashMap<usize, Vec<[f32; 4]>>,
    key: (String, usize),
    world: M4,
    main_part: &str,
    depth: usize,
    material_of: &mut HashMap<(usize, usize), usize>,
    out: &mut Model,
) {
    if depth > 32 {
        return;
    }
    let Some(o) = objects.get(&key).or_else(|| objects.get(&(main_part.to_string(), key.1))) else {
        return;
    };
    for (child, m) in &o.components {
        place(
            objects,
            colours,
            (key.0.clone(), *child),
            model::mul(&world, m),
            main_part,
            depth + 1,
            material_of,
            out,
        );
    }
    if o.triangles.is_empty() {
        return;
    }
    // One mesh per colour.
    let mut by_colour: HashMap<Option<usize>, Mesh> = HashMap::new();
    let flip = determinant(&world) < 0.0;
    for &(a, b, c, k) in &o.triangles {
        let material = k.and_then(|k| {
            let c = colours.get(&k.0)?.get(k.1).copied()?;
            Some(*material_of.entry(k).or_insert_with(|| {
                out.materials.push(Material {
                    name: format!("Colour {}", k.1),
                    base_color: c,
                    ..Default::default()
                });
                out.materials.len() - 1
            }))
        });
        let mesh = by_colour.entry(material).or_insert_with(|| Mesh {
            name: o.name.clone(),
            material,
            ..Default::default()
        });
        let n = o.positions.len() as u32;
        if a >= n || b >= n || c >= n {
            continue;
        }
        // Flat facets, as 3MF printers see them.
        let base = mesh.positions.len() as u32;
        for v in [a, b, c] {
            mesh.positions.push(model::transform_point(&world, o.positions[v as usize]));
        }
        if flip {
            mesh.indices.extend_from_slice(&[base, base + 2, base + 1]);
        } else {
            mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
    }
    let mut meshes: Vec<Mesh> = by_colour.into_values().collect();
    meshes.sort_by_key(|m| m.material);
    out.meshes.extend(meshes);
}

fn determinant(m: &M4) -> f32 {
    m[0][0] * (m[1][1] * m[2][2] - m[2][1] * m[1][2])
        - m[1][0] * (m[0][1] * m[2][2] - m[2][1] * m[0][2])
        + m[2][0] * (m[0][1] * m[1][2] - m[1][1] * m[0][2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    /// A 3MF with a coloured cube placed twice by components and build items.
    pub(crate) fn sample(path: &Path) {
        let mut verts = String::new();
        for i in 0..8 {
            let (x, y, z) = (i & 1, (i >> 1) & 1, (i >> 2) & 1);
            verts.push_str(&format!(
                "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>",
                x * 10,
                y * 10,
                z * 10
            ));
        }
        let faces = [
            [0, 2, 1],
            [1, 2, 3],
            [4, 5, 6],
            [5, 7, 6],
            [0, 1, 4],
            [1, 5, 4],
            [2, 6, 3],
            [3, 6, 7],
            [0, 4, 2],
            [2, 4, 6],
            [1, 3, 5],
            [3, 7, 5],
        ];
        let tris: String = faces
            .iter()
            .enumerate()
            .map(|(i, f)| {
                format!(
                    "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" pid=\"1\" p1=\"{}\"/>",
                    f[0],
                    f[1],
                    f[2],
                    i % 2
                )
            })
            .collect();
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <model unit=\"millimeter\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\
             <!-- a test cube -->\
             <resources><basematerials id=\"1\"><base name=\"red\" displaycolor=\"#FF0000\"/>\
             <base name=\"white\" displaycolor=\"#FFFFFFFF\"/></basematerials>\
             <object id=\"2\" type=\"model\"><mesh><vertices>{verts}</vertices><triangles>{tris}</triangles></mesh></object>\
             <object id=\"3\" type=\"model\"><components><component objectid=\"2\"/>\
             <component objectid=\"2\" transform=\"1 0 0 0 1 0 0 0 1 20 0 0\"/></components></object>\
             </resources><build><item objectid=\"3\"/></build></model>"
        );
        let f = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(f);
        zip.start_file("3D/3dmodel.model", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn a_two_cube_build_reads_with_colours_and_placement() {
        let path = std::env::temp_dir().join(format!("bhippi-3mf-{}.3mf", std::process::id()));
        sample(&path);
        let m = crate::read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(m.stats.triangles, 24);
        assert_eq!(m.materials.len(), 2);
        let (lo, hi) = m.bounds().unwrap();
        // 30 mm wide in x, 10 mm tall (3MF z becomes y), in metres.
        assert!((hi[0] - lo[0] - 0.03).abs() < 1e-6, "{lo:?} {hi:?}");
        assert!((hi[1] - lo[1] - 0.01).abs() < 1e-6, "{lo:?} {hi:?}");
    }

    #[test]
    fn the_xml_scanner_handles_quotes_comments_and_prefixes() {
        let t = tags("<?xml?><!-- <x/> --><p:a k='1 &amp; 2' q=\"a>b\"/><b></b>");
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].name, "a");
        assert_eq!(t[0].attrs["k"], "1 & 2");
        assert_eq!(t[0].attrs["q"], "a>b");
        assert!(t[0].open && t[0].close);
    }
}
