//! What flows along a graph's links: typed values (engine plan §10.1a).
//!
//! Small values (numbers, vectors, colours, text) can also be typed straight
//! into an unlinked input. Data values (geometry, points, textures,
//! materials) only come from other nodes.

use std::fmt;
use std::sync::Arc;

use serde_json::Value as Json;

/// The type of a socket. A link joins an output to an input of the same
/// type, or of a type it converts to (see [`SocketType::accepts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SocketType {
    Float,
    Int,
    Bool,
    Vec3,
    Color,
    Text,
    Geometry,
    Points,
    Texture,
    Material,
}

impl SocketType {
    pub const ALL: [SocketType; 10] = [
        Self::Float,
        Self::Int,
        Self::Bool,
        Self::Vec3,
        Self::Color,
        Self::Text,
        Self::Geometry,
        Self::Points,
        Self::Texture,
        Self::Material,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Float => "float",
            Self::Int => "int",
            Self::Bool => "bool",
            Self::Vec3 => "vec3",
            Self::Color => "color",
            Self::Text => "text",
            Self::Geometry => "geometry",
            Self::Points => "points",
            Self::Texture => "texture",
            Self::Material => "material",
        }
    }

    /// Whether an output of type `from` may feed an input of this type.
    /// Allowed conversions: int → float, float → colour (grey),
    /// float or colour → texture (a flat texture).
    pub fn accepts(self, from: SocketType) -> bool {
        use SocketType::*;
        self == from
            || matches!(
                (from, self),
                (Int, Float) | (Float, Color) | (Float, Texture) | (Color, Texture)
            )
    }

    /// Whether a value of this type can be typed into an unlinked input.
    /// A texture input takes a typed number or colour (a flat texture).
    pub fn is_param(self) -> bool {
        !matches!(self, Self::Geometry | Self::Points | Self::Material)
    }
}

impl fmt::Display for SocketType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A value on a socket.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Float(f32),
    Int(i64),
    Bool(bool),
    Vec3([f32; 3]),
    Color([f32; 4]),
    Text(String),
    Geometry(Arc<Geometry>),
    Points(Arc<Points>),
    Texture(Arc<Texture>),
    Material(Arc<Material>),
    /// An unlinked data input with nothing typed in.
    None,
}

impl Value {
    pub fn socket_type(&self) -> Option<SocketType> {
        Some(match self {
            Self::Float(_) => SocketType::Float,
            Self::Int(_) => SocketType::Int,
            Self::Bool(_) => SocketType::Bool,
            Self::Vec3(_) => SocketType::Vec3,
            Self::Color(_) => SocketType::Color,
            Self::Text(_) => SocketType::Text,
            Self::Geometry(_) => SocketType::Geometry,
            Self::Points(_) => SocketType::Points,
            Self::Texture(_) => SocketType::Texture,
            Self::Material(_) => SocketType::Material,
            Self::None => return None,
        })
    }

    /// This value made into `to` (the conversions of [`SocketType::accepts`]).
    pub fn convert(self, to: SocketType) -> Value {
        match (self, to) {
            (Value::Int(i), SocketType::Float) => Value::Float(i as f32),
            (Value::Float(f), SocketType::Color) => Value::Color([f, f, f, 1.0]),
            (Value::Float(f), SocketType::Texture) => {
                Value::Texture(Arc::new(Texture::flat([f, f, f, 1.0])))
            }
            (Value::Color(c), SocketType::Texture) => Value::Texture(Arc::new(Texture::flat(c))),
            (v, _) => v,
        }
    }

    /// A typed-in value read from JSON for an input of type `ty`.
    pub fn from_json(ty: SocketType, json: &Json) -> Result<Value, String> {
        fn num(j: &Json) -> Option<f32> {
            j.as_f64().map(|f| f as f32)
        }
        fn arr<const N: usize>(j: &Json) -> Option<[f32; N]> {
            let a = j.as_array()?;
            if a.len() != N {
                return None;
            }
            let mut out = [0.0; N];
            for (o, v) in out.iter_mut().zip(a) {
                *o = num(v)?;
            }
            Some(out)
        }
        let got = match ty {
            SocketType::Float => num(json).map(Value::Float),
            SocketType::Int => json
                .as_i64()
                .or_else(|| json.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))
                .map(Value::Int),
            SocketType::Bool => json.as_bool().map(Value::Bool),
            SocketType::Vec3 => arr::<3>(json).map(Value::Vec3),
            SocketType::Color => arr::<4>(json)
                .or_else(|| arr::<3>(json).map(|[r, g, b]| [r, g, b, 1.0]))
                .map(Value::Color),
            SocketType::Text => json.as_str().map(|s| Value::Text(s.to_string())),
            SocketType::Texture => num(json).map(Value::Float).or_else(|| {
                arr::<4>(json)
                    .or_else(|| arr::<3>(json).map(|[r, g, b]| [r, g, b, 1.0]))
                    .map(Value::Color)
            }),
            _ => None,
        };
        got.ok_or_else(|| {
            let want = match ty {
                SocketType::Float => "a number",
                SocketType::Int => "a whole number",
                SocketType::Bool => "true or false",
                SocketType::Vec3 => "three numbers, like [0, 1, 0]",
                SocketType::Color => "a colour, like [0.5, 0.4, 0.3, 1]",
                SocketType::Text => "text in quotes",
                SocketType::Texture => "a number or a colour (or a link)",
                _ => "a link from another node (it cannot be typed in)",
            };
            format!("expected {want}, got {json}")
        })
    }

    /// The JSON form of a typed-in value (the inverse of [`Value::from_json`]).
    pub fn to_json(&self) -> Json {
        match self {
            Value::Float(f) => short(*f),
            Value::Int(i) => Json::from(*i),
            Value::Bool(b) => Json::from(*b),
            Value::Vec3(v) => v.iter().copied().map(short).collect(),
            Value::Color(v) => v.iter().copied().map(short).collect(),
            Value::Text(s) => Json::from(s.clone()),
            _ => Json::Null,
        }
    }
}

/// A float as the shortest decimal that reads back as the same `f32`
/// (0.2, not 0.20000000298).
fn short(f: f32) -> Json {
    f.to_string().parse::<f64>().map_or(Json::Null, Json::from)
}

// ----- data -----

/// A polygon mesh as plain lists: points, faces (point indices, counter-
/// clockwise from outside) and a UV per point. [`Geometry::to_mesh`] turns
/// it into a checked half-edge mesh of `bhippi-geom`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Geometry {
    pub points: Vec<[f32; 3]>,
    pub faces: Vec<Vec<u32>>,
    pub uvs: Vec<[f32; 2]>,
}

impl Geometry {
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// The kernel mesh of this geometry (refused if it is not manifold).
    pub fn to_mesh(&self) -> Result<bhippi_geom::Mesh, bhippi_geom::KernelError> {
        bhippi_geom::Mesh::build(&self.points, &self.faces)
    }

    /// Appends `other` (its point indices shifted).
    pub fn append(&mut self, other: &Geometry) {
        let base = self.points.len() as u32;
        self.points.extend_from_slice(&other.points);
        self.uvs.extend_from_slice(&other.uvs);
        self.faces.extend(other.faces.iter().map(|f| f.iter().map(|i| i + base).collect()));
    }

    /// Lowest and highest corner of the bounding box.
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &self.points {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if self.points.is_empty() { ([0.0; 3], [0.0; 3]) } else { (lo, hi) }
    }

    /// The normal of a face (Newell's method, unit length; zero if degenerate).
    pub fn face_normal(&self, face: &[u32]) -> [f32; 3] {
        let mut n = [0.0f32; 3];
        for (i, &a) in face.iter().enumerate() {
            let p = self.points[a as usize];
            let q = self.points[face[(i + 1) % face.len()] as usize];
            n[0] += (p[1] - q[1]) * (p[2] + q[2]);
            n[1] += (p[2] - q[2]) * (p[0] + q[0]);
            n[2] += (p[0] - q[0]) * (p[1] + q[1]);
        }
        normalize(n)
    }

    /// One normal per point: the area-weighted mean of its faces' normals.
    pub fn point_normals(&self) -> Vec<[f32; 3]> {
        let mut out = vec![[0.0f32; 3]; self.points.len()];
        for f in &self.faces {
            let mut n = [0.0f32; 3];
            for (i, &a) in f.iter().enumerate() {
                let p = self.points[a as usize];
                let q = self.points[f[(i + 1) % f.len()] as usize];
                n[0] += (p[1] - q[1]) * (p[2] + q[2]);
                n[1] += (p[2] - q[2]) * (p[0] + q[0]);
                n[2] += (p[0] - q[0]) * (p[1] + q[1]);
            }
            for &a in f {
                for k in 0..3 {
                    out[a as usize][k] += n[k];
                }
            }
        }
        out.into_iter().map(normalize).collect()
    }

    /// The exact bytes of this geometry (for determinism checks and hashes).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend((self.points.len() as u32).to_le_bytes());
        for p in &self.points {
            for v in p {
                b.extend(v.to_le_bytes());
            }
        }
        for uv in &self.uvs {
            for v in uv {
                b.extend(v.to_le_bytes());
            }
        }
        b.extend((self.faces.len() as u32).to_le_bytes());
        for f in &self.faces {
            b.extend((f.len() as u32).to_le_bytes());
            for i in f {
                b.extend(i.to_le_bytes());
            }
        }
        b
    }
}

/// One scattered point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// Uniform scale an instance placed here gets.
    pub scale: f32,
    /// Turn about the normal, in radians.
    pub rotation: f32,
    /// A stable number for per-point variation.
    pub id: u32,
}

/// Points for instancing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Points {
    pub points: Vec<Point>,
}

impl Points {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();
        for p in &self.points {
            for v in p.position.iter().chain(&p.normal).chain([&p.scale, &p.rotation]) {
                b.extend(v.to_le_bytes());
            }
            b.extend(p.id.to_le_bytes());
        }
        b
    }
}

/// A texture: a grid of RGBA values (linear, 0–1 for colours; any range for
/// heights). Sampled with wrap-around and bilinear filtering.
#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[f32; 4]>,
}

impl Texture {
    /// One pixel of one colour.
    pub fn flat(c: [f32; 4]) -> Self {
        Self { width: 1, height: 1, pixels: vec![c] }
    }

    /// A texture from a function of (u, v) in 0–1, sampled at pixel centres.
    pub fn from_fn(width: u32, height: u32, f: impl Fn(f32, f32) -> [f32; 4]) -> Self {
        let mut pixels = Vec::with_capacity((width * height) as usize);
        for y in 0..height {
            for x in 0..width {
                let u = (x as f32 + 0.5) / width as f32;
                let v = (y as f32 + 0.5) / height as f32;
                pixels.push(f(u, v));
            }
        }
        Self { width, height, pixels }
    }

    /// Bilinear sample at (u, v), wrapping around.
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        if self.pixels.len() == 1 {
            return self.pixels[0];
        }
        let (w, h) = (self.width as i64, self.height as i64);
        let x = u * self.width as f32 - 0.5;
        let y = v * self.height as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |xi: i64, yi: i64| {
            let xi = xi.rem_euclid(w);
            let yi = yi.rem_euclid(h);
            self.pixels[(yi * w + xi) as usize]
        };
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
        let mut out = [0.0; 4];
        for k in 0..4 {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bot = c[k] + (d[k] - c[k]) * fx;
            out[k] = top + (bot - top) * fy;
        }
        out
    }

    /// The first channel at (u, v): the grey value or height.
    pub fn value(&self, u: f32, v: f32) -> f32 {
        self.sample(u, v)[0]
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(self.width.to_le_bytes());
        b.extend(self.height.to_le_bytes());
        for p in &self.pixels {
            for v in p {
                b.extend(v.to_le_bytes());
            }
        }
        b
    }
}

/// A PBR material: each channel a texture (engine plan N2's output).
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub base_color: Arc<Texture>,
    pub roughness: Arc<Texture>,
    pub metallic: Arc<Texture>,
    /// Height, used by height blending and normal-from-height.
    pub height: Arc<Texture>,
    /// Tangent-space normal (RGB in 0–1); flat when not given.
    pub normal: Arc<Texture>,
}

/// The channels of a [`Material`], by name.
pub const CHANNELS: [&str; 5] = ["base_color", "roughness", "metallic", "height", "normal"];

impl Material {
    pub fn channel(&self, name: &str) -> Option<&Arc<Texture>> {
        Some(match name {
            "base_color" => &self.base_color,
            "roughness" => &self.roughness,
            "metallic" => &self.metallic,
            "height" => &self.height,
            "normal" => &self.normal,
            _ => return None,
        })
    }

    pub fn channel_mut(&mut self, name: &str) -> Option<&mut Arc<Texture>> {
        Some(match name {
            "base_color" => &mut self.base_color,
            "roughness" => &mut self.roughness,
            "metallic" => &mut self.metallic,
            "height" => &mut self.height,
            "normal" => &mut self.normal,
            _ => return None,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        CHANNELS
            .iter()
            .flat_map(|c| self.channel(c).map(|t| t.to_bytes()).unwrap_or_default())
            .collect()
    }
}

pub(crate) fn normalize(n: [f32; 3]) -> [f32; 3] {
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if l > 1e-12 { [n[0] / l, n[1] / l, n[2] / l] } else { [0.0; 3] }
}

/// FNV-1a, 64 bit: the hash used for cache keys and determinism checks.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}
