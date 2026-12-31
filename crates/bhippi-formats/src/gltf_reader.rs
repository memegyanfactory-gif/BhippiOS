//! glTF 2.0, our own reader (`.gltf` with its buffers and images, and
//! binary `.glb`): meshes (triangles, strips and fans), materials
//! (metallic-roughness, the specular-glossiness fallback, texture
//! transforms), textures (PNG, JPEG, WebP), skins and animations. Every node
//! of the scene is a bone (parents first), so skinned meshes follow their
//! joints and other meshes follow their node when an animation moves it.
//!
//! It reads what it can show and passes over what it cannot (lights,
//! cameras, morph targets, animation pointers, extra material layers, GPU
//! texture formats) instead of refusing the file.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde_json::Value;

use crate::ReadError;
use crate::lamps::{Lamp, LampFunction, LampLight, LampShape, LampSide};
use crate::meshopt::{self, Filter, Mode};
use crate::model::{
    self, Bone, Clip, FLAKE_SIZE, Like, Material, Mesh, Model, Morph, MorphChannel, MorphShape,
    Skin, Surface, TextureSource, Track, WeightTrack,
};
use crate::motion::{Aim, Belt, Follow, Move, MoveKind, Viewpoint};
use crate::pose;

mod palette;

use palette::Palette;

type M4 = [[f32; 4]; 4];

const GLB_MAGIC: &[u8; 4] = b"glTF";
const CHUNK_JSON: u32 = 0x4E4F_534A;
const CHUNK_BIN: u32 = 0x004E_4942;

/// The parsed document with its buffers.
struct Doc {
    json: Value,
    buffers: Vec<Vec<u8>>,
    dir: std::path::PathBuf,
    warnings: Vec<String>,
}

fn err(msg: impl Into<String>) -> ReadError {
    ReadError(format!("Not a valid glTF file: {}", msg.into()))
}

fn arr<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn uint(v: &Value, key: &str) -> Option<usize> {
    v.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok())
}

fn num(v: &Value, key: &str, default: f32) -> f32 {
    v.get(key).and_then(Value::as_f64).map_or(default, |x| x as f32)
}

fn floats<const N: usize>(v: &Value, key: &str, default: [f32; N]) -> [f32; N] {
    match v.get(key).and_then(Value::as_array) {
        Some(a) if a.len() >= N => {
            let mut out = default;
            for (o, x) in out.iter_mut().zip(a) {
                *o = x.as_f64().map_or(*o, |x| x as f32);
            }
            out
        }
        _ => default,
    }
}

/// A list of numbers; none when it is something else or too short.
fn numbers<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let list = v.as_array().filter(|a| a.len() >= N)?;
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(list) {
        *o = x.as_f64()? as f32;
    }
    Some(out)
}

fn index_list(v: &Value, key: &str) -> Vec<usize> {
    arr(v, key).iter().filter_map(|x| x.as_u64().and_then(|n| usize::try_from(n).ok())).collect()
}

/// `%20` and friends in a relative URI.
fn percent_decode(s: &str) -> String {
    String::from_utf8_lossy(&percent_bytes(s)).into_owned()
}

/// The bytes of percent-encoded data, which need not be text.
fn percent_bytes(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Some(b) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// A buffer or image URI: embedded base64 data, or a file beside the glTF.
fn load_uri(uri: &str, dir: &Path) -> Result<Vec<u8>, String> {
    use base64::Engine as _;
    if let Some(rest) = uri.strip_prefix("data:") {
        let (meta, data) = rest.split_once(',').ok_or("a data URI without data")?;
        if meta.ends_with(";base64") {
            return base64::engine::general_purpose::STANDARD
                .decode(data.trim())
                .map_err(|e| format!("bad base64 data: {e}"));
        }
        return Ok(percent_bytes(data));
    }
    let path = dir.join(percent_decode(uri));
    std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
}

impl Doc {
    fn open(path: &Path) -> Result<Self, ReadError> {
        let bytes = std::fs::read(path).map_err(|e| err(e.to_string()))?;
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let (json_bytes, bin) =
            if bytes.starts_with(GLB_MAGIC) { glb_chunks(&bytes)? } else { (bytes, None) };
        let json: Value = serde_json::from_slice(&json_bytes).map_err(|e| err(e.to_string()))?;
        if !json.is_object() {
            return Err(err("the JSON is not an object"));
        }
        let mut warnings = Vec::new();
        let mut buffers = Vec::new();
        let mut bin = bin;
        for (i, b) in arr(&json, "buffers").iter().enumerate() {
            let data = match b.get("uri").and_then(Value::as_str) {
                Some(uri) => load_uri(uri, &dir).unwrap_or_else(|e| {
                    warnings.push(format!("buffer {i} could not be read: {e}"));
                    Vec::new()
                }),
                // The GLB's own binary chunk (the buffer without a URI).
                None => bin.take().unwrap_or_default(),
            };
            buffers.push(data);
        }
        let mut doc = Self { json, buffers, dir, warnings };
        doc.unpack();
        Ok(doc)
    }

    /// Unpacks the buffer views that were made small for the web, each into a
    /// buffer of its own.
    fn unpack(&mut self) {
        let views = self.json.get_mut("bufferViews").map(Value::take).unwrap_or_default();
        let mut views = views.as_array().cloned().unwrap_or_default();
        // A few bytes can be packed that would fill the memory many times.
        let mut left = 2usize << 30;
        for (i, view) in views.iter_mut().enumerate() {
            let Some(how) = view["extensions"].get("EXT_meshopt_compression") else { continue };
            let [count, stride] = ["count", "byteStride"].map(|k| uint(how, k).unwrap_or(0));
            let Some(less) = left.checked_sub(count.saturating_mul(stride)) else {
                self.warnings.push(format!("buffer view {i} is too large and is left out"));
                continue;
            };
            left = less;
            let one = || {
                let (from, long) = (uint(how, "byteOffset").unwrap_or(0), uint(how, "byteLength")?);
                let packed = self.buffers.get(uint(how, "buffer")?)?;
                let packed = packed.get(from..from.checked_add(long)?)?;
                let mode = match how.get("mode")?.as_str()? {
                    "ATTRIBUTES" => Mode::Attributes,
                    "TRIANGLES" => Mode::Triangles,
                    "INDICES" => Mode::Indices,
                    _ => return None,
                };
                let filter = match how.get("filter").and_then(Value::as_str).unwrap_or("NONE") {
                    "NONE" => Filter::None,
                    "OCTAHEDRAL" => Filter::Octahedral,
                    "QUATERNION" => Filter::Quaternion,
                    "EXPONENTIAL" => Filter::Exponential,
                    _ => return None,
                };
                let size = (uint(how, "count")?, uint(how, "byteStride")?);
                Some(meshopt::unpack(packed, size, mode, filter))
            };
            match one().unwrap_or(Err("a packing nobody knows".into())) {
                Ok(bytes) => {
                    view["buffer"] = self.buffers.len().into();
                    view["byteOffset"] = 0.into();
                    view["byteLength"] = bytes.len().into();
                    self.buffers.push(bytes);
                }
                Err(e) => self.warnings.push(format!("buffer view {i} could not be read: {e}")),
            }
        }
        self.json["bufferViews"] = views.into();
    }

    /// The bytes of a buffer view, and its stride.
    fn view(&self, index: usize) -> Option<(&[u8], Option<usize>)> {
        let v = arr(&self.json, "bufferViews").get(index)?;
        let buffer = self.buffers.get(uint(v, "buffer")?)?;
        let offset = uint(v, "byteOffset").unwrap_or(0);
        let length = uint(v, "byteLength")?;
        let end = offset.checked_add(length)?;
        Some((buffer.get(offset..end)?, uint(v, "byteStride")))
    }

    /// An accessor's elements as floats (`N` components each), normalised
    /// integers scaled to 0..1 or -1..1, sparse values applied.
    fn read<const N: usize>(&self, index: usize) -> Option<Vec<[f32; N]>> {
        let a = arr(&self.json, "accessors").get(index)?;
        let count = uint(a, "count")?;
        let comps = match a.get("type").and_then(Value::as_str)? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" | "MAT2" => 4,
            "MAT3" => 9,
            "MAT4" => 16,
            _ => return None,
        };
        if comps != N || count > 1 << 28 {
            return None;
        }
        let ctype = uint(a, "componentType")?;
        let size = component_size(ctype)?;
        let normalized = a.get("normalized").and_then(Value::as_bool).unwrap_or(false);
        let mut out = vec![[0.0f32; N]; count];
        if let Some(view) = uint(a, "bufferView") {
            let (bytes, stride) = self.view(view)?;
            let offset = uint(a, "byteOffset").unwrap_or(0);
            let elem = size * N;
            let stride = stride.filter(|&s| s >= elem).unwrap_or(elem);
            for (i, o) in out.iter_mut().enumerate() {
                let base = offset + i * stride;
                for (c, slot) in o.iter_mut().enumerate() {
                    let at = base + c * size;
                    *slot = component(bytes.get(at..at + size)?, ctype, normalized)?;
                }
            }
        }
        if let Some(sparse) = a.get("sparse") {
            let n = uint(sparse, "count")?;
            let idx = sparse.get("indices")?;
            let val = sparse.get("values")?;
            let (ib, _) = self.view(uint(idx, "bufferView")?)?;
            let ioff = uint(idx, "byteOffset").unwrap_or(0);
            let ityp = uint(idx, "componentType")?;
            let isize = component_size(ityp)?;
            let (vb, _) = self.view(uint(val, "bufferView")?)?;
            let voff = uint(val, "byteOffset").unwrap_or(0);
            for k in 0..n {
                let at = ioff + k * isize;
                let target = component(ib.get(at..at + isize)?, ityp, false)? as usize;
                let Some(o) = out.get_mut(target) else { continue };
                for (c, slot) in o.iter_mut().enumerate() {
                    let at = voff + (k * N + c) * size;
                    *slot = component(vb.get(at..at + size)?, ctype, normalized)?;
                }
            }
        }
        Some(out)
    }

    /// An index accessor as integers (read directly: large indices do not
    /// fit a float exactly).
    fn read_indices(&self, index: usize) -> Option<Vec<u32>> {
        let a = arr(&self.json, "accessors").get(index)?;
        let ctype = uint(a, "componentType")?;
        if !matches!(ctype, 5121 | 5123 | 5125) {
            return None;
        }
        let count = uint(a, "count")?;
        if count > 1 << 28 {
            return None;
        }
        let (bytes, stride) = self.view(uint(a, "bufferView")?)?;
        let size = component_size(ctype)?;
        let stride = stride.filter(|&s| s >= size).unwrap_or(size);
        let offset = uint(a, "byteOffset").unwrap_or(0);
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let at = offset + i * stride;
            let b = bytes.get(at..at + size)?;
            out.push(match ctype {
                5121 => u32::from(b[0]),
                5123 => u32::from(u16::from_le_bytes([b[0], b[1]])),
                _ => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            });
        }
        Some(out)
    }

    /// Image bytes: a URI or a buffer view.
    fn image_bytes(&self, index: usize) -> Result<Vec<u8>, String> {
        let img = arr(&self.json, "images").get(index).ok_or("no such image")?;
        if let Some(uri) = img.get("uri").and_then(Value::as_str) {
            return load_uri(uri, &self.dir);
        }
        let view = uint(img, "bufferView").ok_or("an image without data")?;
        self.view(view).map(|(b, _)| b.to_vec()).ok_or_else(|| "a broken image view".into())
    }
}

fn glb_chunks(bytes: &[u8]) -> Result<(Vec<u8>, Option<Vec<u8>>), ReadError> {
    let u32_at = |at: usize| -> Option<u32> {
        bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let version = u32_at(4).ok_or_else(|| err("a truncated GLB header"))?;
    if version != 2 {
        return Err(err(format!("GLB version {version} (only 2 is glTF 2.0)")));
    }
    let total = (u32_at(8).unwrap_or(0) as usize).min(bytes.len());
    let mut at = 12;
    let (mut json, mut bin) = (None, None);
    while at + 8 <= total {
        let len = u32_at(at).unwrap_or(0) as usize;
        let kind = u32_at(at + 4).unwrap_or(0);
        let end = (at + 8).saturating_add(len).min(total);
        let data = bytes.get(at + 8..end).unwrap_or(&[]);
        match kind {
            CHUNK_JSON if json.is_none() => json = Some(data.to_vec()),
            CHUNK_BIN if bin.is_none() => bin = Some(data.to_vec()),
            _ => {}
        }
        at = at + 8 + len.div_ceil(4) * 4;
    }
    Ok((json.ok_or_else(|| err("a GLB without its JSON chunk"))?, bin))
}

fn component_size(ctype: usize) -> Option<usize> {
    match ctype {
        5120 | 5121 => Some(1),
        5122 | 5123 => Some(2),
        5125 | 5126 => Some(4),
        _ => None,
    }
}

fn component(b: &[u8], ctype: usize, normalized: bool) -> Option<f32> {
    Some(match ctype {
        5120 => {
            let v = f32::from(b[0] as i8);
            if normalized { (v / 127.0).max(-1.0) } else { v }
        }
        5121 => {
            let v = f32::from(b[0]);
            if normalized { v / 255.0 } else { v }
        }
        5122 => {
            let v = f32::from(i16::from_le_bytes([b[0], b[1]]));
            if normalized { (v / 32767.0).max(-1.0) } else { v }
        }
        5123 => {
            let v = f32::from(u16::from_le_bytes([b[0], b[1]]));
            if normalized { v / 65535.0 } else { v }
        }
        5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
        5126 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        _ => return None,
    })
}

fn node_local(n: &Value) -> M4 {
    if let Some(m) = n.get("matrix").and_then(Value::as_array).filter(|m| m.len() == 16) {
        let mut out = model::IDENTITY;
        for (i, v) in m.iter().enumerate() {
            out[i / 4][i % 4] = v.as_f64().unwrap_or(0.0) as f32;
        }
        return out;
    }
    pose::trs(
        floats(n, "translation", [0.0; 3]),
        floats(n, "rotation", [0.0, 0.0, 0.0, 1.0]),
        floats(n, "scale", [1.0; 3]),
    )
}

/// KHR_texture_transform: offset, rotation (radians) and scale of UVs.
#[derive(Clone, Copy, PartialEq)]
struct UvTransform {
    offset: [f32; 2],
    rotation: f32,
    scale: [f32; 2],
}

impl UvTransform {
    fn apply(&self, uv: [f32; 2]) -> [f32; 2] {
        let (s, c) = self.rotation.sin_cos();
        let (x, y) = (uv[0] * self.scale[0], uv[1] * self.scale[1]);
        [c * x + s * y + self.offset[0], -s * x + c * y + self.offset[1]]
    }

    /// How often it lays the picture down, when that is all it does.
    fn only_scales(&self) -> Option<f32> {
        let [u, v] = self.scale;
        (self.offset == [0.0; 2] && self.rotation == 0.0 && u == v && u > 0.0).then_some(u)
    }
}

/// The base colour of a material and where its texture comes from.
struct ColorSource {
    factor: [f32; 4],
    texture: Option<usize>,
    tex_coord: usize,
    transform: Option<UvTransform>,
}

/// A set of UVs, and what moves them.
type Set = (usize, Option<UvTransform>);

/// Which of a mesh's UVs the maps of a material lie by, and how they are
/// moved: those of its sky light, its stain and the live wear, and where it
/// is `tiled` those of its tiles.
#[derive(Clone, Copy, Default)]
struct Ways {
    first: Set,
    tiles: Option<Set>,
}

fn color_source(factor: [f32; 4], info: Option<&Value>) -> ColorSource {
    let Some(info) = info else {
        return ColorSource { factor, texture: None, tex_coord: 0, transform: None };
    };
    let mut tex_coord = uint(info, "texCoord").unwrap_or(0);
    let transform = info.get("extensions").and_then(|e| e.get("KHR_texture_transform")).map(|t| {
        if let Some(tc) = uint(t, "texCoord") {
            tex_coord = tc;
        }
        UvTransform {
            offset: floats(t, "offset", [0.0, 0.0]),
            rotation: num(t, "rotation", 0.0),
            scale: floats(t, "scale", [1.0, 1.0]),
        }
    });
    ColorSource { factor, texture: uint(info, "index"), tex_coord, transform }
}

fn material_color(m: &Value) -> ColorSource {
    if let Some(pbr) = m.get("pbrMetallicRoughness") {
        return color_source(floats(pbr, "baseColorFactor", [1.0; 4]), pbr.get("baseColorTexture"));
    }
    // The older specular-glossiness model: its diffuse is the colour.
    if let Some(sg) = m.get("extensions").and_then(|e| e.get("KHR_materials_pbrSpecularGlossiness"))
    {
        return color_source(floats(sg, "diffuseFactor", [1.0; 4]), sg.get("diffuseTexture"));
    }
    color_source([1.0; 4], None)
}

/// How much light goes through a material, and its index of refraction. The
/// extension's transmission map is not read.
fn glass(m: &Value) -> (f32, f32) {
    let part = |name: &str| m.get("extensions").and_then(|e| e.get(name));
    let through = part("KHR_materials_transmission")
        .map_or(0.0, |t| num(t, "transmissionFactor", 0.0).clamp(0.0, 1.0));
    let ior = part("KHR_materials_ior").map_or(1.5, |i| num(i, "ior", 1.5).clamp(1.0, 3.0));
    (through, ior)
}

/// How far each colour of light bleeds through a material.
fn strands(m: &Value) -> f32 {
    let own = &m["extensions"]["KHR_materials_anisotropy"];
    let number = |k: &str| own[k].as_f64().unwrap_or(0.0) as f32;
    // Only what runs along V; along U it is not drawn.
    let along = number("anisotropyRotation").sin().abs();
    if along > 0.7 { (number("anisotropyStrength") * along).clamp(0.0, 1.0) } else { 0.0 }
}

/// The lacquer over a material: how much, and how rough.
fn clear_coat(m: &Value) -> (f32, f32) {
    let name = "KHR_materials_clearcoat";
    m.get("extensions").and_then(|e| e.get(name)).map_or((0.0, 0.0), |c| {
        (
            num(c, "clearcoatFactor", 0.0).clamp(0.0, 1.0),
            num(c, "clearcoatRoughnessFactor", 0.0).clamp(0.0, 1.0),
        )
    })
}

/// How bright it glows: over 1 with the extension for lamps.
fn glow_strength(m: &Value) -> f32 {
    let name = "KHR_materials_emissive_strength";
    m.get("extensions")
        .and_then(|e| e.get(name))
        .map_or(1.0, |g| num(g, "emissiveStrength", 1.0).max(0.0))
}

fn soft(m: &Value) -> [f32; 3] {
    // A leaf says itself what comes through it.
    if let Some(through) = numbers(&dynamic(m)["plant"]["through"]) {
        return through.map(|v| v.clamp(0.0, 1.0));
    }
    let name = "KHR_materials_diffuse_transmission";
    m.get("extensions").and_then(|e| e.get(name)).map_or([0.0; 3], |d| {
        let much = num(d, "diffuseTransmissionFactor", 0.0);
        floats(d, "diffuseTransmissionColorFactor", [1.0; 3]).map(|c| (c * much).clamp(0.0, 1.0))
    })
}

/// What a lamp can do; functions of another day are passed over.
fn lamp(of: &Value) -> Option<Lamp> {
    let side = of["side"].as_str().and_then(LampSide::named).unwrap_or_default();
    let has = LampFunction::ALL.into_iter().filter(|f| of.get(f.name()).is_some());
    let all = has.fold(Lamp::new(side), |l, f| l.with(f, floats(of, f.name(), [0.0; 3])));
    (!all.is_empty()).then_some(all)
}

/// What a file says about lamps, moving parts, wear: under `dynamic`, in
/// older files under the maker's name.
fn dynamic(of: &Value) -> &Value {
    let all = &of["extras"];
    if all["dynamic"].is_object() { &all["dynamic"] } else { &all["bhippi"] }
}

/// Where light leaves the lamps of a node that stands at `world`.
fn lights(node: &Value, bone: usize, world: &M4) -> Vec<LampLight> {
    let read = |l: &Value| {
        let points: Vec<[f32; 3]> = arr(l, "p")
            .iter()
            .filter_map(numbers)
            .map(|p| model::transform_point(world, p))
            .collect();
        let origin = model::transform_point(world, [0.0; 3]);
        let ahead = model::transform_point(world, floats(l, "dir", [0.0, 0.0, 1.0]));
        let dir: [f32; 3] = std::array::from_fn(|k| ahead[k] - origin[k]);
        let long = dir.iter().map(|v| v * v).sum::<f32>().sqrt();
        (!points.is_empty() && long > 1e-6).then_some(LampLight {
            shape: LampShape::named(l["kind"].as_str()?)?,
            function: LampFunction::named(l["group"].as_str()?)?,
            points,
            radius: num(l, "r", 0.0).max(0.0),
            dir: dir.map(|v| v / long),
            node: Some(bone),
        })
    };
    arr(dynamic(node), "lights").iter().filter_map(read).collect()
}

/// How a node moves by itself. The file has the axis in the parent's ways.
fn movement(node: &Value, bone: usize, local: &M4) -> Option<Move> {
    let own = &dynamic(node)["move"];
    let kind = MoveKind::named(own["kind"].as_str()?)?;
    let way: [f32; 3] = floats(own, "axis", [0.0; 3]);
    let axis = [0, 1, 2].map(|k| (0..3).map(|i| local[k][i] * way[i]).sum::<f32>());
    let long = axis.iter().map(|v| v * v).sum::<f32>().sqrt();
    let name = own["name"].as_str().filter(|n| !n.is_empty()).or_else(|| node["name"].as_str());
    (long > 1e-6).then(|| Move {
        node: bone,
        kind,
        axis: axis.map(|v| v / long),
        range: floats(own, "range", [0.0; 2]),
        name: name.unwrap_or_default().to_string(),
        belt: None,
    })
}

/// The links of a node that says it is a belt: its children that are joints,
/// in their order, and the way they go.
fn belt(
    node: &Value,
    bone: usize,
    joints: &HashSet<usize>,
    bone_of: &HashMap<usize, usize>,
) -> Option<Belt> {
    let own = &dynamic(node)["move"];
    if own["kind"].as_str() != Some(MoveKind::Run.name()) {
        return None;
    }
    let path: Vec<[f32; 3]> = arr(own, "path").iter().map(numbers).collect::<Option<_>>()?;
    let links: Vec<usize> = (index_list(node, "children").iter())
        .filter(|c| joints.contains(c))
        .filter_map(|c| bone_of.get(c).copied())
        .collect();
    let length = num(own, "length", 0.0);
    let whole = links.len() > 1 && path.len() >= links.len() && length > 0.0;
    whole.then_some(Belt { node: bone, links, length, path })
}

/// What it points at, what it goes by, and the belt it is in.
type Tied = (Option<Aim>, Option<Follow>, Option<(usize, f32)>);

/// What a node points at, and what it goes by: other nodes, by their names.
fn tied(node: &Value, bone: usize, bones: &[Bone]) -> Tied {
    let other = |of: &Value| {
        let name = of["node"].as_str()?;
        bones.iter().position(|b| b.name == name).filter(|b| *b != bone)
    };
    let own = dynamic(node);
    let (aim, follow) = (&own["aim"], &own["move"]["follow"]);
    let aim = other(aim).zip(numbers(&aim["at"])).map(|(to, at)| Aim { node: bone, to, at });
    let table: Vec<[f32; 2]> = arr(follow, "table").iter().filter_map(numbers).collect();
    let rises = !table.is_empty() && table.windows(2).all(|p| p[0][0] < p[1][0]);
    let follow = other(follow).filter(|_| rises).map(|lead| Follow { node: bone, lead, table });
    let belt = &own["move"]["belt"];
    let around = Some(num(belt, "around", 0.0)).filter(|m| *m > 0.0);
    (aim, follow, other(belt).zip(around))
}

/// The places to look from of a node that stands at `world`.
fn views(node: &Value, bone: usize, world: &M4) -> Vec<Viewpoint> {
    let read = |v: &Value| {
        let place = |key: &str| Some(model::transform_point(world, numbers(v.get(key)?)?));
        let (at, to) = (place("at")?, place("to")?);
        let name = v["n"].as_str().unwrap_or_default().to_string();
        (at != to).then_some(Viewpoint { name, at, to, node: bone })
    };
    arr(dynamic(node), "views").iter().filter_map(read).collect()
}

/// The image a texture shows: its own source, else one from an image
/// extension we can decode (WebP); GPU formats (Basis, DDS) are skipped.
fn texture_image(doc: &Doc, texture: usize) -> Option<usize> {
    let t = arr(&doc.json, "textures").get(texture)?;
    t.get("extensions")
        .and_then(|e| e.get("EXT_texture_webp"))
        .and_then(|w| uint(w, "source"))
        .or_else(|| uint(t, "source"))
}

/// The picture of a material's stain. Programs that make a file smaller for
/// the web give its pictures new numbers and leave `extras` as they are, or
/// throw it out, as nothing but `extras` names it. In a file of our makers it
/// goes by its name therefore.
fn stain_image(doc: &Doc, texture: usize) -> Option<usize> {
    let called = |name: &str| arr(&doc.json, "images").iter().position(|i| i["name"] == name);
    match called("color") {
        None if called("sky_edge_mud").is_none() => texture_image(doc, texture),
        found => found,
    }
}

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let doc = Doc::open(path)?;
    let mut out = Model::default();
    out.warnings.extend(doc.warnings.iter().cloned());

    // Materials, and the images their base colours use (each decoded once).
    let mut image_slot: HashMap<usize, Option<usize>> = HashMap::new();
    let mut ways = Vec::new();
    let mut palettes = Vec::new();
    for m in arr(&doc.json, "materials") {
        let joined = Palette::of(&doc, m);
        let m = joined.as_ref().map_or(m, |(_, rest)| rest);
        let mut color = material_color(m);
        let mut load = |out: &mut Model, img: usize| {
            // Decoded later (`Model::decode_textures`), several at a time.
            *image_slot.entry(img).or_insert_with(|| match doc.image_bytes(img) {
                Ok(bytes) => {
                    Some(out.pending_texture(TextureSource::Bytes(bytes), format!("image {img}")))
                }
                Err(e) => {
                    out.warnings.push(format!("image {img} could not be shown: {e}"));
                    None
                }
            })
        };
        let slot =
            color.texture.and_then(|t| texture_image(&doc, t)).and_then(|img| load(&mut out, img));
        // What docs/vehicles/CONTRACT.md adds.
        let own = dynamic(m);
        let pbr = m.get("pbrMetallicRoughness");
        let rough = pbr.and_then(|p| p.get("metallicRoughnessTexture"));
        let [sky, relief, shine] =
            ["occlusionTexture", "normalTexture", "emissiveTexture"].map(|name| m.get(name));
        let stain = own.get("stain");
        // Which UVs each lies by. A mesh here has two sets: tiles may lie by
        // others than what is there once only.
        let set = |info: Option<&Value>| {
            let source = color_source([1.0; 4], info);
            texture_image(&doc, source.texture?)?;
            Some(source.tex_coord)
        };
        let coloured = color.texture.map(|_| color.tex_coord);
        let others = || set(rough).or_else(|| set(relief)).or_else(|| set(shine));
        let tiles = coloured.or_else(others);
        let live = own.is_object().then_some(0);
        let first = set(sky).or_else(|| set(stain)).or(live).or(tiles).unwrap_or(0);
        let tiles = tiles.unwrap_or(first);
        let tiled = tiles != first;
        let mut map = |info: Option<&Value>, what: &str, sets: &[usize]| {
            let source = color_source([1.0; 4], info);
            let of = if what == "stain" { stain_image } else { texture_image };
            let img = of(&doc, source.texture?)?;
            if !sets.contains(&source.tex_coord) {
                out.warnings.push(format!("the {what} map uses other UVs and is not shown"));
                return None;
            }
            load(&mut out, img)
        };
        let metal_rough = map(rough, "roughness", &[tiles]);
        let occlusion = map(sky, "occlusion", &[first]);
        let normal = map(relief, "normal", &[tiles]);
        let glow = map(shine, "emissive", &[first, tiles]);
        let stained = map(stain.filter(|_| tiled), "stain", &[first]);
        let (transmission, ior) = glass(m);
        let (clearcoat, clearcoat_roughness) = clear_coat(m);
        let strength = glow_strength(m);
        let wear_uv = num(own, "wear_uv", 1.0);
        // What else lies on this surface keeps its place when only the
        // colour is laid down more often; otherwise all go along.
        let others = [rough, sky.filter(|_| !tiled), relief, shine.filter(|_| !tiled)];
        let moved = |t: &Value| t["extensions"].get("KHR_texture_transform").is_some();
        let plain = own.is_object() || others.into_iter().flatten().any(|t| !moved(t));
        let alone = color.transform.and_then(|t| t.only_scales()).filter(|_| plain);
        if alone.is_some() {
            color.transform = None;
        }
        // How often one is laid down on the UVs as they come out of here.
        let once = |t: Option<UvTransform>| t.map_or(Some(1.0), |t| t.only_scales());
        let often = |info| once(color_source([1.0; 4], info).transform);
        let coat = m["extensions"]["KHR_materials_clearcoat"].get("clearcoatTexture");
        let shows = |info: Option<&Value>| texture_image(&doc, uint(info?, "index")?);
        out.materials.push(Material {
            name: m.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            base_color: color.factor,
            base_color_texture: slot,
            base_color_uv: alone.unwrap_or(1.0),
            metallic: pbr.map_or(0.0, |p| num(p, "metallicFactor", 1.0)),
            roughness: pbr.map_or(0.6, |p| num(p, "roughnessFactor", 1.0)),
            emissive: floats(m, "emissiveFactor", [0.0; 3]).map(|v| v * strength),
            metal_rough_texture: metal_rough,
            metal_rough_uv: often(rough).zip(once(color.transform)).map_or(1.0, |(r, c)| r / c),
            coat_in_red: metal_rough.is_some()
                && shows(coat).is_some()
                && (shows(coat), often(coat)) == (shows(rough), often(rough)),
            occlusion_texture: occlusion,
            normal_texture: normal,
            normal_scale: m.get("normalTexture").map_or(1.0, |n| num(n, "scale", 1.0)),
            emissive_texture: glow,
            transmission,
            ior,
            soft: soft(m),
            strands: strands(m),
            cutoff: match m.get("alphaMode").and_then(Value::as_str) {
                Some("MASK") => num(m, "alphaCutoff", 0.5).clamp(0.0, 1.0),
                _ => 0.0,
            },
            clearcoat,
            clearcoat_roughness,
            flakes: num(own, "flakes", 0.0).clamp(0.0, 1.0),
            flake_size: num(own, "flake_size_mm", FLAKE_SIZE * 1000.0).clamp(0.05, 5.0) / 1000.0,
            surface: Surface::named(own["surface"].as_str().unwrap_or("")),
            wear_uv: if wear_uv > 0.0 { wear_uv } else { 1.0 },
            paint: numbers(&own["paint"]),
            lamp: lamp(&own["lamp"]),
            tiled,
            glow_tiled: tiled && set(shine) == Some(tiles),
            stain_texture: stained,
        });
        let by_tiles = (tiles, color.transform);
        ways.push(if tiled {
            let moved = sky.filter(|_| !own.is_object());
            let first = (first, color_source([1.0; 4], moved).transform);
            Ways { first, tiles: Some(by_tiles) }
        } else {
            Ways { first: by_tiles, tiles: None }
        });
        palettes.push(joined.map(|(palette, _)| palette).zip(out.materials.last().cloned()));
    }

    // Bones: every node of the scene, parents first.
    let nodes = arr(&doc.json, "nodes");
    let joints: HashSet<usize> =
        arr(&doc.json, "skins").iter().flat_map(|s| index_list(s, "joints")).collect();
    out.joint_count = joints.len();
    let roots: Vec<usize> = {
        let scenes = arr(&doc.json, "scenes");
        let scene = uint(&doc.json, "scene").and_then(|s| scenes.get(s)).or(scenes.first());
        match scene {
            Some(s) => index_list(s, "nodes"),
            None => {
                // No scene: every node that is nobody's child.
                let children: HashSet<usize> =
                    nodes.iter().flat_map(|n| index_list(n, "children")).collect();
                (0..nodes.len()).filter(|i| !children.contains(i)).collect()
            }
        }
    };
    let mut bone_of: HashMap<usize, usize> = HashMap::new();
    let mut placed: Vec<(usize, usize, M4)> = Vec::new();
    let mut stack: Vec<(usize, Option<usize>, M4)> =
        roots.iter().rev().map(|&r| (r, None, model::IDENTITY)).collect();
    while let Some((ni, parent, parent_world)) = stack.pop() {
        let Some(n) = nodes.get(ni) else { continue };
        if bone_of.contains_key(&ni) {
            continue; // reached twice (a cycle or a shared child)
        }
        let local = node_local(n);
        let world = model::mul(&parent_world, &local);
        let bone = out.bones.len();
        out.bones.push(Bone {
            name: n
                .get("name")
                .and_then(Value::as_str)
                .map_or_else(|| format!("Node {ni}"), str::to_string),
            parent,
            rest: local,
            inherit: true,
            joint: joints.contains(&ni),
        });
        bone_of.insert(ni, bone);
        placed.push((ni, bone, world));
        out.lights.extend(lights(n, bone, &world));
        out.moves.extend(movement(n, bone, &local));
        out.views.extend(views(n, bone, &world));
        for c in index_list(n, "children").into_iter().rev() {
            stack.push((c, Some(bone), world));
        }
    }
    // What points at other parts or goes by them, once all have their bones.
    for &(ni, bone, _) in &placed {
        let (aim, follow, on) = tied(&nodes[ni], bone, &out.bones);
        out.aims.extend(aim);
        out.follows.extend(follow);
        out.belts.extend(belt(&nodes[ni], bone, &joints, &bone_of));
        out.moves.iter_mut().filter(|m| m.node == bone).for_each(|m| m.belt = on);
    }
    // Without links or a way there is nothing that runs.
    let belts = &out.belts;
    let runs = |bone: usize| belts.iter().any(|b| b.node == bone);
    out.moves.retain(|m| m.kind != MoveKind::Run || runs(m.node));
    for m in &mut out.moves {
        m.belt = m.belt.filter(|(bone, _)| runs(*bone));
    }
    // A belt's own animation is for programs that know no belts.
    let animations: Vec<(usize, &Value)> = (arr(&doc.json, "animations").iter().enumerate())
        .filter(|(_, a)| {
            let name = a.get("name").and_then(Value::as_str);
            !out.belts.iter().any(|b| name == Some(out.bones[b.node].name.as_str()))
        })
        .collect();
    // Blend-shape channels: one per morph target of each node's mesh (its
    // weights are the node's, else the mesh's).
    let mut morph_base: HashMap<usize, (usize, usize)> = HashMap::new();
    for &(ni, _, _) in &placed {
        let Some(mesh) = uint(&nodes[ni], "mesh").and_then(|m| arr(&doc.json, "meshes").get(m))
        else {
            continue;
        };
        let count = arr(mesh, "primitives").first().map_or(0, |p| arr(p, "targets").len());
        if count == 0 {
            continue;
        }
        morph_base.insert(ni, (out.morph_channels.len(), count));
        add_channels(&mut out, &nodes[ni], mesh, count);
    }
    let ctx = Ctx {
        doc: &doc,
        bone_of: &bone_of,
        animated: !animations.is_empty(),
        ways: &ways,
        palettes: &palettes,
        plain: RefCell::default(),
        first: RefCell::default(),
    };

    // Meshes, once every bone exists (a skin's joints may sit anywhere).
    if placed.is_empty() {
        for (mi, mesh) in arr(&doc.json, "meshes").iter().enumerate() {
            let count = arr(mesh, "primitives").first().map_or(0, |p| arr(p, "targets").len());
            let base = (count > 0).then_some(out.morph_channels.len());
            if count > 0 {
                add_channels(&mut out, &Value::Null, mesh, count);
            }
            add_mesh(&ctx, mi, None, model::IDENTITY, None, base, &mut out);
        }
    }
    for &(ni, bone, world) in &placed {
        if let Some(mi) = uint(&nodes[ni], "mesh") {
            let base = morph_base.get(&ni).map(|b| b.0);
            add_mesh(&ctx, mi, Some(bone), world, uint(&nodes[ni], "skin"), base, &mut out);
        }
    }

    for (i, anim) in animations {
        let name = anim
            .get("name")
            .and_then(Value::as_str)
            .map_or_else(|| format!("Animation {}", i + 1), str::to_string);
        let c = clip(&doc, anim, name, &bone_of, &out.bones, &morph_base);
        out.clips.push(c);
    }
    // Meshes with a real skin are shown at their rest pose (glTF ignores the
    // node transform of a skinned mesh).
    let rest = pose::bone_worlds(&out, None, 0.0);
    for mesh in &mut out.meshes {
        let real_skin = mesh.skin.as_ref().is_some_and(|s| s.skinned);
        if real_skin && let Some((positions, normals)) = pose::skin_mesh(mesh, &rest) {
            mesh.positions = positions;
            mesh.normals = normals;
        }
    }
    Ok(out)
}

/// Adds `count` blend-shape channels for a node's mesh: names from the
/// mesh's `extras.targetNames`, rest weights from the node, else the mesh.
fn add_channels(out: &mut Model, node: &Value, mesh: &Value, count: usize) {
    let names = mesh.get("extras").map(|e| arr(e, "targetNames")).unwrap_or(&[]);
    let weights = |v: &Value| -> Vec<f32> {
        arr(v, "weights").iter().map(|w| w.as_f64().unwrap_or(0.0) as f32).collect()
    };
    let rest = Some(weights(node)).filter(|w| w.len() == count).unwrap_or_else(|| weights(mesh));
    let mesh_name = mesh.get("name").and_then(Value::as_str).unwrap_or("Mesh");
    for k in 0..count {
        out.morph_channels.push(MorphChannel {
            name: names
                .get(k)
                .and_then(Value::as_str)
                .map_or_else(|| format!("{mesh_name} target {k}"), str::to_string),
            weight: rest.get(k).copied().unwrap_or(0.0),
        });
    }
}

/// What every mesh of the file needs to know.
struct Ctx<'a> {
    doc: &'a Doc,
    bone_of: &'a HashMap<usize, usize>,
    animated: bool,
    ways: &'a [Ways],
    /// The materials that were joined, as they are without their squares.
    palettes: &'a [Option<(Palette, Material)>],
    /// The model's material for each square (the file's material, the square,
    /// and 1 for the lamps on the right or behind).
    plain: RefCell<HashMap<(usize, usize, usize), usize>>,
    /// The first mesh of the model made of each of the file's, and where it
    /// stands.
    first: RefCell<HashMap<Shape, (usize, M4)>>,
}

impl Ctx<'_> {
    /// The faces of a primitive by their materials: one part, unless its
    /// material was joined out of several.
    fn parts(
        &self,
        material: Option<usize>,
        by: impl Fn(Set) -> Vec<[f32; 2]>,
        places: &[[f32; 3]],
        faces: Vec<u32>,
        out: &mut Model,
    ) -> Vec<(Option<usize>, Vec<u32>)> {
        let joined = material.and_then(|m| Some((m, self.palettes.get(m)?.as_ref()?)));
        let Some((m, (palette, joined))) = joined else { return vec![(material, faces)] };
        let mut plain = self.plain.borrow_mut();
        let mut place = |square: usize, end: usize, lamp: Option<crate::Lamp>| {
            if let Some(known) = plain.get(&(m, square, end)) {
                return *known;
            }
            let one = Material { lamp, ..palette.plain(joined, square) };
            // The first one takes the place of the joined material.
            let at = if plain.keys().any(|(of, ..)| *of == m) {
                out.materials.push(one);
                out.materials.len() - 1
            } else {
                out.materials[m] = one;
                m
            };
            plain.insert((m, square, end), at);
            at
        };
        let mut parts = Vec::new();
        for (square, faces) in palette.parts(&by(palette.by), &faces) {
            let (along, lamps) = palette.lamps(joined, square);
            let ahead = |face: &[u32; 3]| {
                let at = |c: &u32| places.get(*c as usize).map_or(0.0, |p| p[along.unwrap_or(0)]);
                along.is_none() || face.iter().map(at).sum::<f32>() >= 0.0
            };
            let mut ends = [const { Vec::new() }; 2];
            for face in faces.as_chunks::<3>().0 {
                ends[usize::from(!ahead(face))].extend(face);
            }
            for (end, faces) in ends.into_iter().enumerate() {
                if !faces.is_empty() {
                    parts.push((Some(place(square, end, lamps[end])), faces));
                }
            }
        }
        parts
    }
}

/// A mesh of the file, one of its primitives, a part of that, and whether it
/// is mirrored.
type Shape = (usize, usize, usize, bool);

/// The corners that a part of a mesh needs, numbered anew in its faces.
fn needed(faces: &mut [u32], corners: usize) -> Vec<u32> {
    let mut number = vec![u32::MAX; corners];
    let mut needed = Vec::new();
    for corner in faces {
        let Some(new) = number.get_mut(*corner as usize) else { continue };
        if *new == u32::MAX {
            *new = needed.len() as u32;
            needed.push(*corner);
        }
        *corner = *new;
    }
    needed
}

fn add_mesh(
    ctx: &Ctx,
    mesh_index: usize,
    bone: Option<usize>,
    world: M4,
    skin: Option<usize>,
    morph_base: Option<usize>,
    out: &mut Model,
) {
    let doc = ctx.doc;
    let Some(mesh) = arr(&doc.json, "meshes").get(mesh_index) else { return };
    let mesh_name = mesh.get("name").and_then(Value::as_str);
    // The skin's joints as model bones, and their inverse bind matrices.
    let skin_parts = skin.and_then(|s| arr(&doc.json, "skins").get(s)).and_then(|s| {
        let bones: Option<Vec<usize>> =
            index_list(s, "joints").into_iter().map(|j| ctx.bone_of.get(&j).copied()).collect();
        let bones = bones?;
        let inverse: Vec<M4> = match uint(s, "inverseBindMatrices") {
            Some(a) => doc
                .read::<16>(a)?
                .into_iter()
                .map(|m| {
                    let mut out = [[0.0; 4]; 4];
                    for (i, v) in m.iter().enumerate() {
                        out[i / 4][i % 4] = *v;
                    }
                    out
                })
                .collect(),
            None => vec![model::IDENTITY; bones.len()],
        };
        (inverse.len() == bones.len()).then_some((bones, inverse))
    });
    for (pi, prim) in arr(mesh, "primitives").iter().enumerate() {
        let mode = uint(prim, "mode").unwrap_or(4);
        if !(4..=6).contains(&mode) {
            out.warnings.push(format!(
                "{}: a primitive of points or lines was skipped (only surfaces are shown)",
                mesh_name.unwrap_or("mesh")
            ));
            continue;
        }
        let empty = Value::Null;
        let attrs = prim.get("attributes").unwrap_or(&empty);
        let attr = |name: &str| uint(attrs, name);
        let Some(local_positions) = attr("POSITION").and_then(|a| doc.read::<3>(a)) else {
            continue;
        };
        let n = local_positions.len();
        let local_normals: Vec<[f32; 3]> = attr("NORMAL")
            .and_then(|a| doc.read::<3>(a))
            .filter(|v| v.len() == n)
            .unwrap_or_default();
        let material = uint(prim, "material").filter(|&m| m < ctx.ways.len());
        let ways = material.and_then(|m| ctx.ways.get(m)).copied().unwrap_or_default();
        let by = |(set, moved): Set| {
            let mut uvs: Vec<[f32; 2]> = attr(&format!("TEXCOORD_{set}"))
                .and_then(|a| doc.read::<2>(a))
                .filter(|v| v.len() == n)
                .unwrap_or_default();
            if let Some(t) = moved {
                for uv in &mut uvs {
                    *uv = t.apply(*uv);
                }
            }
            uvs
        };
        let uvs = by(ways.first);
        let uvs2 = ways.tiles.map_or_else(Vec::new, by);
        let raw: Vec<u32> = match uint(prim, "indices") {
            Some(a) => match doc.read_indices(a) {
                Some(ix) => ix,
                None => continue,
            },
            None => (0..n as u32).collect(),
        };
        let mut indices = match mode {
            5 => strip_to_triangles(&raw),
            6 => fan_to_triangles(&raw),
            _ => raw,
        };
        let positions: Vec<[f32; 3]> =
            local_positions.iter().map(|&p| model::transform_point(&world, p)).collect();
        let normals: Vec<[f32; 3]> =
            local_normals.iter().map(|&v| model::transform_dir(&world, v)).collect();
        // A mirrored transform flips the winding.
        let mirrored = determinant(&world) < 0.0;
        if mirrored {
            for t in indices.as_chunks_mut::<3>().0.iter_mut() {
                t.swap(1, 2);
            }
        }
        let skin = skin_parts.as_ref().and_then(|(bones, inverse)| {
            influences(doc, attrs, n).map(|(joints, weights)| Skin {
                bones: bones.clone(),
                inverse_bind: inverse.clone(),
                joints,
                weights,
                bind_positions: local_positions.clone(),
                bind_normals: local_normals.clone(),
                dual_quaternion: Vec::new(),
                skinned: true,
            })
        });
        let node = bone.filter(|_| skin.is_none());
        // Otherwise a mesh that animation may move with its node.
        let skin = skin.or_else(|| {
            bone.filter(|_| ctx.animated).map(|b| Skin {
                bones: vec![b],
                inverse_bind: vec![model::IDENTITY],
                joints: vec![[0; 4]; n],
                weights: vec![[1.0, 0.0, 0.0, 0.0]; n],
                bind_positions: local_positions.clone(),
                bind_normals: local_normals.clone(),
                dual_quaternion: Vec::new(),
                skinned: false,
            })
        });
        // Morph targets: offsets in the space posing starts from (bind
        // space with a skin, else the placed positions).
        let mut morphs = Vec::new();
        if let Some(base) = morph_base {
            for (k, target) in arr(prim, "targets").iter().enumerate() {
                let read = |name: &str| {
                    uint(target, name).and_then(|a| doc.read::<3>(a)).filter(|v| v.len() == n)
                };
                let Some(offsets) = read("POSITION") else { continue };
                let normal_offsets = read("NORMAL").unwrap_or_default();
                let local = skin.is_some();
                let place =
                    |d: [f32; 3]| if local { d } else { model::transform_vector(&world, d) };
                let mut shape = MorphShape { at: 1.0, ..MorphShape::default() };
                for (v, d) in offsets.iter().enumerate() {
                    let dn = normal_offsets.get(v).copied().unwrap_or([0.0; 3]);
                    if *d == [0.0; 3] && dn == [0.0; 3] {
                        continue;
                    }
                    shape.indices.push(v as u32);
                    shape.positions.push(place(*d));
                    if !normal_offsets.is_empty() {
                        shape.normals.push(place(dn));
                    }
                }
                morphs.push(Morph { channel: base + k, shapes: vec![shape] });
            }
        }
        // A node that shares its mesh with an earlier one looks like that.
        let alone = bone.is_none() || skin.is_some() || !morphs.is_empty();
        let parts = ctx.parts(material, by, &positions, indices, out);
        // What moves by its corners keeps them all, whichever part it is.
        let several = parts.len() > 1;
        let whole = !several || skin.is_some() || !morphs.is_empty();
        let mut rest = Mesh { positions, normals, uvs, uvs2, morphs, skin, ..Mesh::default() };
        let last = parts.len().max(1) - 1;
        for (part, (material, mut indices)) in parts.into_iter().enumerate() {
            let like = if alone {
                None
            } else {
                let mut first = ctx.first.borrow_mut();
                let shape = (mesh_index, pi, part, mirrored);
                match first.get(&shape) {
                    Some((mesh, at)) => model::inverse(at)
                        .map(|back| Like { mesh: *mesh, place: model::mul(&world, &back) }),
                    None => {
                        first.insert(shape, (out.meshes.len(), world));
                        None
                    }
                }
            };
            let name = match mesh_name {
                Some(name) if pi == 0 => name.to_string(),
                Some(name) => format!("{name}.{pi}"),
                None => format!("Mesh {}", out.meshes.len() + 1),
            };
            let of = if !whole {
                let needed = needed(&mut indices, n);
                Mesh {
                    positions: some(&rest.positions, &needed),
                    normals: some(&rest.normals, &needed),
                    uvs: some(&rest.uvs, &needed),
                    uvs2: some(&rest.uvs2, &needed),
                    ..Mesh::default()
                }
            } else if part == last {
                std::mem::take(&mut rest)
            } else {
                rest.clone()
            };
            let name = if part == 0 { name } else { format!("{name}.{part}") };
            out.meshes.push(Mesh { like, name, indices, material, node, ..of });
        }
    }
}

/// These of all.
fn some<T: Copy>(all: &[T], which: &[u32]) -> Vec<T> {
    which.iter().filter_map(|i| all.get(*i as usize).copied()).collect()
}

/// One JOINTS_n / WEIGHTS_n pair as read.
type RawInfluences = (Vec<[f32; 4]>, Vec<[f32; 4]>);

/// Per vertex: up to four joints and their weights (summing to 1).
type Influences = (Vec<[u16; 4]>, Vec<[f32; 4]>);

/// JOINTS_0/1 and WEIGHTS_0/1: the four strongest influences per vertex.
fn influences(doc: &Doc, attrs: &Value, n: usize) -> Option<Influences> {
    let set = |k: usize| -> Option<RawInfluences> {
        let j = doc.read::<4>(uint(attrs, &format!("JOINTS_{k}"))?)?;
        let w = doc.read::<4>(uint(attrs, &format!("WEIGHTS_{k}"))?)?;
        (j.len() == n && w.len() == n).then_some((j, w))
    };
    let first = set(0)?;
    let second = set(1);
    let mut joints = Vec::with_capacity(n);
    let mut weights = Vec::with_capacity(n);
    for v in 0..n {
        let mut list: Vec<(u16, f32)> =
            (0..4).map(|c| (first.0[v][c] as u16, first.1[v][c])).collect();
        if let Some((j, w)) = &second {
            list.extend((0..4).map(|c| (j[v][c] as u16, w[v][c])));
        }
        list.retain(|x| x.1 > 0.0 && x.1.is_finite());
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
        list.truncate(4);
        let total: f32 = list.iter().map(|x| x.1).sum();
        let mut jo = [0u16; 4];
        let mut we = [0.0f32; 4];
        for (k, (j, w)) in list.into_iter().enumerate() {
            jo[k] = j;
            we[k] = if total > 0.0 { w / total } else { 0.0 };
        }
        joints.push(jo);
        weights.push(we);
    }
    Some((joints, weights))
}

fn strip_to_triangles(ix: &[u32]) -> Vec<u32> {
    let mut out = Vec::new();
    for i in 2..ix.len() {
        if i % 2 == 0 {
            out.extend_from_slice(&[ix[i - 2], ix[i - 1], ix[i]]);
        } else {
            out.extend_from_slice(&[ix[i - 1], ix[i - 2], ix[i]]);
        }
    }
    out
}

fn fan_to_triangles(ix: &[u32]) -> Vec<u32> {
    let mut out = Vec::new();
    for i in 2..ix.len() {
        out.extend_from_slice(&[ix[0], ix[i - 1], ix[i]]);
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Interp {
    Linear,
    Step,
    Cubic,
}

/// One channel's key times, values and interpolation.
struct Keys<T> {
    times: Vec<f32>,
    values: Vec<T>,
    interp: Interp,
}

/// One animation: per animated node, its translation, rotation and scale
/// resampled onto the union of their key times (plus a sample just before
/// each step, so steps stay sharp).
fn clip(
    doc: &Doc,
    anim: &Value,
    name: String,
    bone_of: &HashMap<usize, usize>,
    bones: &[Bone],
    morph_base: &HashMap<usize, (usize, usize)>,
) -> Clip {
    #[derive(Default)]
    struct Channels {
        t: Option<Keys<[f32; 3]>>,
        r: Option<Keys<[f32; 4]>>,
        s: Option<Keys<[f32; 3]>>,
    }
    let samplers = arr(anim, "samplers");
    let mut by_bone: HashMap<usize, Channels> = HashMap::new();
    let mut duration = 0.0f32;
    let mut weights = Vec::new();
    for channel in arr(anim, "channels") {
        let Some(target) = channel.get("target") else { continue };
        // Animation pointers (no node) are not played.
        let Some(node) = uint(target, "node") else { continue };
        if target.get("path").and_then(Value::as_str) == Some("weights") {
            if let (Some(&(base, count)), Some(sampler)) =
                (morph_base.get(&node), uint(channel, "sampler").and_then(|s| samplers.get(s)))
            {
                let tracks = weight_tracks(doc, sampler, base, count);
                for t in &tracks {
                    duration = duration.max(t.times.last().copied().unwrap_or(0.0));
                }
                weights.extend(tracks);
            }
            continue;
        }
        let Some(&bone) = bone_of.get(&node) else { continue };
        let Some(sampler) = uint(channel, "sampler").and_then(|s| samplers.get(s)) else {
            continue;
        };
        let Some(times) = uint(sampler, "input").and_then(|a| doc.read::<1>(a)) else { continue };
        let times: Vec<f32> = times.into_iter().map(|t| t[0]).collect();
        if times.is_empty() {
            continue;
        }
        duration =
            duration.max(times.iter().copied().filter(|t| t.is_finite()).fold(0.0, f32::max));
        let interp = match sampler.get("interpolation").and_then(Value::as_str) {
            Some("STEP") => Interp::Step,
            Some("CUBICSPLINE") => Interp::Cubic,
            _ => Interp::Linear,
        };
        let Some(output) = uint(sampler, "output") else { continue };
        let entry = by_bone.entry(bone).or_default();
        match target.get("path").and_then(Value::as_str) {
            Some("translation") => {
                entry.t = doc.read::<3>(output).map(|values| Keys { times, values, interp });
            }
            Some("rotation") => {
                entry.r = doc.read::<4>(output).map(|values| Keys { times, values, interp });
            }
            Some("scale") => {
                entry.s = doc.read::<3>(output).map(|values| Keys { times, values, interp });
            }
            _ => {}
        }
    }
    let mut tracks: Vec<Track> = by_bone
        .into_iter()
        .map(|(bone, ch)| {
            let (rest_t, rest_r, rest_s) = pose::decompose(&bones[bone].rest);
            let keyed: Vec<(Interp, &Vec<f32>)> = [
                ch.t.as_ref().map(|c| (c.interp, &c.times)),
                ch.r.as_ref().map(|c| (c.interp, &c.times)),
                ch.s.as_ref().map(|c| (c.interp, &c.times)),
            ]
            .into_iter()
            .flatten()
            .collect();
            let mut times: Vec<f32> = keyed
                .iter()
                .flat_map(|(_, t)| t.iter().copied())
                .filter(|t| t.is_finite())
                .collect();
            for (interp, t) in &keyed {
                if *interp == Interp::Step {
                    for w in t.windows(2) {
                        times.push(w[1] - (w[1] - w[0]).min(1.0 / 30.0) * 1e-3);
                    }
                }
            }
            times.sort_by(f32::total_cmp);
            times.dedup();
            let translation =
                times.iter().map(|&t| sample3(ch.t.as_ref(), t).unwrap_or(rest_t)).collect();
            let rotation =
                times.iter().map(|&t| sample_rot(ch.r.as_ref(), t).unwrap_or(rest_r)).collect();
            let scale =
                times.iter().map(|&t| sample3(ch.s.as_ref(), t).unwrap_or(rest_s)).collect();
            Track { bone, times, translation, rotation, scale, matrices: Vec::new() }
        })
        .collect();
    tracks.sort_by_key(|t| t.bone);
    Clip { name, duration, tracks, weights }
}

/// A `weights` sampler as one track per morph target: its keys (plus a
/// sample just before each step, and 30 a second along cubic curves).
fn weight_tracks(doc: &Doc, sampler: &Value, base: usize, count: usize) -> Vec<WeightTrack> {
    let Some(times) = uint(sampler, "input").and_then(|a| doc.read::<1>(a)) else {
        return Vec::new();
    };
    let times: Vec<f32> = times.into_iter().map(|t| t[0]).collect();
    let Some(values) = uint(sampler, "output").and_then(|a| doc.read::<1>(a)) else {
        return Vec::new();
    };
    let interp = match sampler.get("interpolation").and_then(Value::as_str) {
        Some("STEP") => Interp::Step,
        Some("CUBICSPLINE") => Interp::Cubic,
        _ => Interp::Linear,
    };
    let per_key = if interp == Interp::Cubic { 3 } else { 1 };
    if times.is_empty()
        || times.iter().any(|t| !t.is_finite())
        || values.len() < times.len() * per_key * count
    {
        return Vec::new();
    }
    let mut sample_times = times.clone();
    for w in times.windows(2) {
        match interp {
            Interp::Step => sample_times.push(w[1] - (w[1] - w[0]).min(1.0 / 30.0) * 1e-3),
            Interp::Cubic => {
                let steps = ((w[1] - w[0]) * 30.0).ceil().clamp(1.0, 1000.0) as usize;
                sample_times
                    .extend((1..steps).map(|i| w[0] + (w[1] - w[0]) * i as f32 / steps as f32));
            }
            Interp::Linear => {}
        }
    }
    sample_times.sort_by(f32::total_cmp);
    sample_times.dedup();
    (0..count)
        .map(|k| {
            // This target's values, as [in, value, out] per key when cubic.
            let keys = Keys {
                times: times.clone(),
                values: (0..times.len() * per_key).map(|i| [values[i * count + k][0]]).collect(),
                interp,
            };
            let weights = sample_times
                .iter()
                .map(|&t| {
                    let (a, b, f) = segment(&keys.times, t);
                    match interp {
                        Interp::Cubic if a != b => hermite(&keys, a, b, f).map_or(0.0, |v| v[0]),
                        Interp::Cubic => keys.values[a * 3 + 1][0],
                        Interp::Step => keys.values[a][0],
                        Interp::Linear => {
                            keys.values[a][0] + (keys.values[b][0] - keys.values[a][0]) * f
                        }
                    }
                })
                .collect();
            WeightTrack { channel: base + k, times: sample_times.clone(), weights }
        })
        .collect()
}

/// Where `time` falls between keys: (index before, index after, fraction).
fn segment(times: &[f32], time: f32) -> (usize, usize, f32) {
    let last = times.len() - 1;
    if time <= times[0] {
        return (0, 0, 0.0);
    }
    if time >= times[last] {
        return (last, last, 0.0);
    }
    let b = times.partition_point(|&t| t <= time).min(last);
    let a = b - 1;
    let span = times[b] - times[a];
    (a, b, if span > 0.0 { (time - times[a]) / span } else { 0.0 })
}

/// Cubic Hermite (glTF CUBICSPLINE): each key stores in-tangent, value and
/// out-tangent.
fn hermite<const N: usize>(k: &Keys<[f32; N]>, a: usize, b: usize, f: f32) -> Option<[f32; N]> {
    let dt = k.times[b] - k.times[a];
    let p0 = *k.values.get(a * 3 + 1)?;
    let m0 = *k.values.get(a * 3 + 2)?;
    let p1 = *k.values.get(b * 3 + 1)?;
    let m1 = *k.values.get(b * 3)?;
    let (t2, t3) = (f * f, f * f * f);
    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + f;
    let h01 = -2.0 * t3 + 3.0 * t2;
    let h11 = t3 - t2;
    let mut out = [0.0; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = h00 * p0[i] + h10 * dt * m0[i] + h01 * p1[i] + h11 * dt * m1[i];
    }
    Some(out)
}

fn sample3(ch: Option<&Keys<[f32; 3]>>, time: f32) -> Option<[f32; 3]> {
    let k = ch?;
    let (a, b, f) = segment(&k.times, time);
    match k.interp {
        Interp::Cubic if a != b => hermite(k, a, b, f),
        Interp::Cubic => k.values.get(a * 3 + 1).copied(),
        Interp::Step => k.values.get(a).copied(),
        Interp::Linear => {
            let (x, y) = (*k.values.get(a)?, *k.values.get(b)?);
            Some([x[0] + (y[0] - x[0]) * f, x[1] + (y[1] - x[1]) * f, x[2] + (y[2] - x[2]) * f])
        }
    }
}

fn sample_rot(ch: Option<&Keys<[f32; 4]>>, time: f32) -> Option<[f32; 4]> {
    let k = ch?;
    let (a, b, f) = segment(&k.times, time);
    // `pose::trs` normalises the quaternion.
    match k.interp {
        Interp::Cubic if a != b => hermite(k, a, b, f),
        Interp::Cubic => k.values.get(a * 3 + 1).copied(),
        Interp::Step => k.values.get(a).copied(),
        Interp::Linear => Some(pose::slerp(*k.values.get(a)?, *k.values.get(b)?, f)),
    }
}

fn determinant(m: &M4) -> f32 {
    m[0][0] * (m[1][1] * m[2][2] - m[2][1] * m[1][2])
        - m[1][0] * (m[0][1] * m[2][2] - m[2][1] * m[0][2])
        + m[2][0] * (m[0][1] * m[1][2] - m[1][1] * m[0][2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_is_read_from_its_extensions() {
        let m = serde_json::json!({ "extensions": {
            "KHR_materials_transmission": { "transmissionFactor": 0.9 },
            "KHR_materials_ior": { "ior": 1.33 }
        }});
        assert_eq!(glass(&m), (0.9, 1.33));
        assert_eq!(glass(&serde_json::json!({})), (0.0, 1.5));
        // Named but empty: the extensions' own defaults.
        let bare = serde_json::json!({ "extensions": {
            "KHR_materials_transmission": {}, "KHR_materials_ior": {}
        }});
        assert_eq!(glass(&bare), (0.0, 1.5));
    }

    /// A wall of bricks and two windows that are one: tiles by the second
    /// UVs, sky light and stain by the first, and the second window as the
    /// first one once more.
    #[test]
    fn tiles_stain_and_shared_meshes_come_back() {
        use crate::glb_scene::*;
        let picture = |v: u8| {
            let mut bytes = std::io::Cursor::new(Vec::new());
            let one = image::RgbImage::from_pixel(1, 1, image::Rgb([v; 3]));
            one.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            SceneTexture { name: format!("p{v}"), bytes: bytes.into_inner(), mime: "image/png" }
        };
        let quad = |material: usize| SceneMesh {
            positions: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uvs: vec![[0.0, 1.0], [0.5, 1.0], [0.5, 0.5], [0.0, 0.5]],
            indices: vec![0, 1, 2, 0, 2, 3],
            material,
            ..SceneMesh::default()
        };
        let tiles = vec![[0.0, 0.0], [4.0, 0.0], [4.0, -2.0], [0.0, -2.0]];
        let wall = SceneMaterial {
            tiled: true,
            base_color_texture: Some(0),
            metal_rough_texture: Some(1),
            normal_texture: Some(1),
            occlusion_texture: Some(2),
            stain_texture: Some(3),
            surface: "rubber",
            ..SceneMaterial::default()
        };
        let node = |name: &str, x: f32, meshes, like| SceneNode {
            name: name.into(),
            translation: [x, 0.0, 0.0],
            meshes,
            like,
            ..SceneNode::default()
        };
        let mut scene = Scene {
            textures: [10, 20, 30, CLEAN].map(picture).to_vec(),
            materials: vec![wall, SceneMaterial::default()],
            nodes: vec![
                node("body", 0.0, vec![SceneMesh { uvs2: tiles.clone(), ..quad(0) }], None),
                node("window", 3.0, vec![quad(1)], None),
                node("window 2", 7.0, Vec::new(), Some(1)),
            ],
            ..Scene::default()
        };
        let path = std::env::temp_dir().join(format!("tiles-{}.glb", std::process::id()));
        std::fs::write(&path, write_scene(&scene).unwrap()).unwrap();
        let model = read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(model.warnings, Vec::<String>::new());
        let (wall, plain) = (&model.materials[0], &model.materials[1]);
        assert!(wall.tiled && !wall.glow_tiled && !plain.tiled);
        let shows = [
            wall.base_color_texture,
            wall.metal_rough_texture,
            wall.normal_texture,
            wall.occlusion_texture,
            wall.stain_texture,
        ];
        assert!(shows.iter().all(Option::is_some), "{shows:?}");
        assert_eq!(plain.stain_texture, None);
        let [body, window, again] = &model.meshes[..] else { panic!("{}", model.meshes.len()) };
        assert_eq!((&body.uvs, &body.uvs2), (&quad(0).uvs, &tiles));
        assert!(window.uvs2.is_empty() && window.like.is_none() && body.like.is_none());
        let like = again.like.expect("the second window is the first once more");
        assert_eq!(like.mesh, 1);
        let moved: Vec<_> =
            window.positions.iter().map(|p| model::transform_point(&like.place, *p)).collect();
        assert_eq!((moved, again.positions[0]), (again.positions.clone(), [7.0, 0.0, 0.0]));

        // Made smaller for the web: `extras` say a number that is by now the
        // one of its relief.
        scene.textures[3].name = "color".into();
        let mut bytes = write_scene(&scene).unwrap();
        let said = b"\"stain\":{\"index\":";
        let at = bytes.windows(said.len()).position(|w| w == said).unwrap() + said.len();
        assert_eq!(bytes[at], b'3');
        bytes[at] = b'1';
        std::fs::write(&path, bytes).unwrap();
        let small = read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(small.materials[0].stain_texture, wall.stain_texture);
        assert_ne!(wall.stain_texture, wall.normal_texture);
        // Or it was thrown out: better none than another one.
        scene.textures[2].name = "sky_edge_mud".into();
        scene.textures[3].name = "relief".into();
        std::fs::write(&path, write_scene(&scene).unwrap()).unwrap();
        let without = read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(without.materials[0].stain_texture, None);
    }

    /// A lamp of another program: its glow lies by the first UVs, its sky
    /// light by the second ones, and it has no other picture.
    #[test]
    fn a_glow_shows_by_uvs_of_its_own() {
        use base64::Engine as _;
        use serde_json::json;
        let coded = |mime: &str, bytes: &[u8]| {
            let text = base64::engine::general_purpose::STANDARD.encode(bytes);
            format!("data:{mime};base64,{text}")
        };
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(1, 1).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let points = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let uvs = [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 3.0, 0.0, 0.0, 3.0];
        let bin: Vec<u8> = points.iter().chain(&uvs).flat_map(|f| f.to_le_bytes()).collect();
        let view =
            |at: usize, long: usize| json!({ "buffer": 0, "byteOffset": at, "byteLength": long });
        let of = |view: usize, kind: &str| json!({ "bufferView": view, "componentType": 5126, "count": 3, "type": kind });
        let file = json!({
            "asset": { "version": "2.0" }, "nodes": [{ "mesh": 0 }],
            "meshes": [{ "primitives": [{ "material": 0,
                "attributes": { "POSITION": 0, "TEXCOORD_0": 1, "TEXCOORD_1": 2 } }] }],
            "materials": [{ "emissiveFactor": [1, 1, 1], "emissiveTexture": { "index": 0 },
                "occlusionTexture": { "index": 0, "texCoord": 1 } }],
            "textures": [{ "source": 0 }],
            "images": [{ "uri": coded("image/png", png.get_ref()) }],
            "buffers": [{ "byteLength": bin.len(), "uri": coded("application/octet-stream", &bin) }],
            "bufferViews": [view(0, 36), view(36, 24), view(60, 24)],
            "accessors": [of(0, "VEC3"), of(1, "VEC2"), of(2, "VEC2")],
        });
        let path = std::env::temp_dir().join(format!("glow-{}.gltf", std::process::id()));
        std::fs::write(&path, file.to_string()).unwrap();
        let model = read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(model.warnings, Vec::<String>::new());
        let (lamp, mesh) = (&model.materials[0], &model.meshes[0]);
        assert!(lamp.emissive_texture.is_some() && lamp.occlusion_texture.is_some());
        assert!(lamp.tiled && lamp.glow_tiled);
        assert_eq!((mesh.uvs[1], mesh.uvs2[1]), ([3.0, 0.0], [1.0, 0.0]));
    }

    #[test]
    fn older_files_keep_their_lamps_and_moving_parts() {
        let new = serde_json::json!({ "extras": { "dynamic": { "wear_uv": 1.0 } } });
        let old = serde_json::json!({ "extras": { "bhippi": { "wear_uv": 1.0 } } });
        assert_eq!(dynamic(&new)["wear_uv"], 1.0);
        assert_eq!(dynamic(&old)["wear_uv"], 1.0);
        assert!(dynamic(&serde_json::json!({})).is_null());
    }

    /// The axis of a part is given in its parent's ways and kept in its own.
    #[test]
    fn a_turned_part_moves_about_its_own_axis() {
        let node = |of: Value| serde_json::json!({ "name": "door", "extras": { "dynamic": { "move": of } } });
        // A quarter turn about Y: its own X runs back along the parent's Z.
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let local = pose::trs([1.0, 2.0, 3.0], [0.0, half, 0.0, half], [2.0; 3]);
        let of = serde_json::json!({ "kind": "turn", "axis": [0, 0, -1], "range": [0, 70] });
        let m = movement(&node(of), 4, &local).unwrap();
        assert_eq!((m.node, m.kind, m.name.as_str()), (4, MoveKind::Turn, "door"));
        assert_eq!(m.range, [0.0, 70.0]);
        assert!((m.axis[0] - 1.0).abs() < 1e-6 && m.axis[1].abs() + m.axis[2].abs() < 1e-6);
        for odd in [r#"{ "kind": "jump", "axis": [0, 1, 0] }"#, r#"{ "kind": "turn" }"#, "null"] {
            assert_eq!(movement(&node(serde_json::from_str(odd).unwrap()), 0, &local), None);
        }
    }

    #[test]
    fn strips_and_fans_become_triangles() {
        assert_eq!(strip_to_triangles(&[0, 1, 2, 3]), vec![0, 1, 2, 2, 1, 3]);
        assert_eq!(fan_to_triangles(&[0, 1, 2, 3]), vec![0, 1, 2, 0, 2, 3]);
    }

    #[test]
    fn components_normalise() {
        assert_eq!(component(&[255], 5121, true), Some(1.0));
        assert_eq!(component(&[0x80], 5120, true), Some(-1.0));
        assert_eq!(component(&[0, 0, 0x80, 0x3f], 5126, false), Some(1.0));
    }

    #[test]
    fn percent_signs_decode() {
        assert_eq!(percent_decode("my%20file.bin"), "my file.bin");
    }

    /// A triangle on a node scaled 2×, one morph target lifting vertex 2 by
    /// 1 in y, its weight animated 0 → 1 over a second. Halfway the vertex
    /// is lifted by 0.5 · 1 · 2 = 1; at rest (no clip) by the mesh's weight 0.25.
    #[test]
    fn morph_targets_follow_their_animated_weight() {
        use base64::Engine as _;
        let mut bin = Vec::new();
        let floats = [
            0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, // positions
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, // target offsets
            0.0, 1.0, // times
            0.0, 1.0, // weights
        ];
        for f in floats {
            bin.extend_from_slice(&f.to_le_bytes());
        }
        let data = base64::engine::general_purpose::STANDARD.encode(&bin);
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
            "nodes":[{{"mesh":0,"scale":[2,2,2]}}],
            "meshes":[{{"name":"tri","weights":[0.25],"extras":{{"targetNames":["lift"]}},
              "primitives":[{{"attributes":{{"POSITION":0}},"targets":[{{"POSITION":1}}]}}]}}],
            "buffers":[{{"byteLength":{len},"uri":"data:application/octet-stream;base64,{data}"}}],
            "bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},
              {{"buffer":0,"byteOffset":36,"byteLength":36}},
              {{"buffer":0,"byteOffset":72,"byteLength":8}},
              {{"buffer":0,"byteOffset":80,"byteLength":8}}],
            "accessors":[
              {{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}},
              {{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"}},
              {{"bufferView":2,"componentType":5126,"count":2,"type":"SCALAR","min":[0],"max":[1]}},
              {{"bufferView":3,"componentType":5126,"count":2,"type":"SCALAR"}}],
            "animations":[{{"name":"lift","samplers":[{{"input":2,"output":3}}],
              "channels":[{{"sampler":0,"target":{{"node":0,"path":"weights"}}}}]}}]}}"#,
            len = bin.len()
        );
        let dir = std::env::temp_dir().join(format!("bhippi-morph-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tri.gltf");
        std::fs::write(&path, json).unwrap();
        let model = crate::read(&path).expect("read");
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(model.morph_channels.len(), 1);
        assert_eq!(model.morph_channels[0].name, "lift");
        assert_eq!(model.stats.blend_shapes, 1);
        let clip = &model.clips[0];
        assert_eq!(clip.weights.len(), 1);
        let mesh = &model.meshes[0];
        let lift = |clip: Option<&Clip>, t: f32| {
            let worlds = pose::bone_worlds(&model, clip, t);
            let w = pose::channel_weights(&model, clip, t);
            let (p, _) = pose::pose_mesh(mesh, &worlds, &w).expect("posed");
            p[2][1] - 2.0
        };
        assert!((lift(Some(clip), 0.5) - 1.0).abs() < 1e-5, "{}", lift(Some(clip), 0.5));
        assert!((lift(Some(clip), 1.0) - 2.0).abs() < 1e-5);
        assert!(lift(Some(clip), 0.0).abs() < 1e-5);
        assert!((lift(None, 0.0) - 0.5).abs() < 1e-5, "{}", lift(None, 0.0));
    }
}
