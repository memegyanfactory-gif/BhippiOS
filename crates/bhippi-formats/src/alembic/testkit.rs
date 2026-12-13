//! Test only: writes tiny Ogawa archives byte by byte, so the reader's
//! tests do not depend on files from other programs. Not a real writer
//! (that is task G3.17): no sharing of equal blocks, digests are zero.

use super::ogawa::DATA_BIT;

/// The container: blocks appended to a buffer, addressed by offset.
pub(crate) struct Ogawa {
    pub buf: Vec<u8>,
}

impl Ogawa {
    pub fn new() -> Self {
        let mut buf = b"Ogawa".to_vec();
        buf.push(0xFF); // finished
        buf.extend_from_slice(&[0, 1]); // version
        buf.extend_from_slice(&[0; 8]); // root offset, set by `finish`
        Self { buf }
    }

    /// Appends a data block; gives the child offset that names it.
    pub fn data(&mut self, bytes: &[u8]) -> u64 {
        if bytes.is_empty() {
            return DATA_BIT;
        }
        let at = self.buf.len() as u64;
        self.buf.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        self.buf.extend_from_slice(bytes);
        at | DATA_BIT
    }

    /// Appends a group; gives the child offset that names it.
    pub fn group(&mut self, children: &[u64]) -> u64 {
        if children.is_empty() {
            return 0;
        }
        let at = self.buf.len() as u64;
        self.buf.extend_from_slice(&(children.len() as u64).to_le_bytes());
        for c in children {
            self.buf.extend_from_slice(&c.to_le_bytes());
        }
        at
    }

    /// Overwrites child `i` of the group at `group`.
    pub fn set_child(&mut self, group: u64, i: usize, child: u64) {
        let at = group as usize + 8 + i * 8;
        self.buf[at..at + 8].copy_from_slice(&child.to_le_bytes());
    }

    pub fn finish(mut self, root: u64) -> Vec<u8> {
        self.buf[8..16].copy_from_slice(&root.to_le_bytes());
        self.buf
    }
}

pub(crate) const U8: u8 = 1;
pub(crate) const I8: u8 = 2;
pub(crate) const U32: u8 = 5;
pub(crate) const I32: u8 = 6;
pub(crate) const F32: u8 = 10;
pub(crate) const F64: u8 = 11;

pub(crate) fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
pub(crate) fn f64s(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
pub(crate) fn i32s(v: &[i32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
pub(crate) fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[derive(Clone)]
pub(crate) enum Body {
    Compound(Vec<Prop>),
    /// One byte string per sample.
    Scalar(Vec<Vec<u8>>),
    Array(Vec<Vec<u8>>),
}

#[derive(Clone)]
pub(crate) struct Prop {
    pub name: String,
    pub pod: u8,
    pub extent: u8,
    pub metadata: String,
    pub time_sampling: u32,
    /// Every sample equals the first: only one is stored.
    pub constant: bool,
    pub body: Body,
}

impl Prop {
    fn new(name: &str, pod: u8, extent: u8, body: Body) -> Self {
        Self {
            name: name.into(),
            pod,
            extent,
            metadata: String::new(),
            time_sampling: 0,
            constant: false,
            body,
        }
    }
    pub fn compound(name: &str, props: Vec<Prop>) -> Self {
        Self::new(name, 0, 0, Body::Compound(props))
    }
    pub fn scalar(name: &str, pod: u8, extent: u8, sample: Vec<u8>) -> Self {
        Self::new(name, pod, extent, Body::Scalar(vec![sample]))
    }
    pub fn array(name: &str, pod: u8, extent: u8, sample: Vec<u8>) -> Self {
        Self::new(name, pod, extent, Body::Array(vec![sample]))
    }
    pub fn samples(mut self, more: Vec<Vec<u8>>, time_sampling: u32) -> Self {
        match &mut self.body {
            Body::Scalar(s) | Body::Array(s) => s.extend(more),
            Body::Compound(_) => {}
        }
        self.time_sampling = time_sampling;
        self
    }
    pub fn meta(mut self, metadata: &str) -> Self {
        self.metadata = metadata.into();
        self
    }
}

/// A number in the width the header's size hint names.
fn sized(out: &mut Vec<u8>, hint: u32, v: u32) {
    match hint {
        0 => out.push(v as u8),
        1 => out.extend_from_slice(&(v as u16).to_le_bytes()),
        _ => out.extend_from_slice(&v.to_le_bytes()),
    }
}

fn property_header(p: &Prop, claimed_samples: u32) -> Vec<u8> {
    let biggest =
        claimed_samples.max(p.name.len() as u32).max(p.metadata.len() as u32).max(p.time_sampling);
    let hint = match biggest {
        0..=0xFF => 0,
        0x100..=0xFFFF => 1,
        _ => 2,
    };
    let kind = match p.body {
        Body::Compound(_) => 0,
        Body::Scalar(_) => 1,
        Body::Array(_) => 2,
    };
    let mut info = kind | (hint << 2) | (u32::from(p.pod) << 4) | (u32::from(p.extent) << 12);
    if p.time_sampling != 0 {
        info |= 0x100;
    }
    if p.constant {
        info |= 0x800;
    }
    if !p.metadata.is_empty() {
        info |= 0xFF << 20;
    }
    let mut out = info.to_le_bytes().to_vec();
    if kind != 0 {
        sized(&mut out, hint, claimed_samples);
        if p.time_sampling != 0 {
            sized(&mut out, hint, p.time_sampling);
        }
    }
    sized(&mut out, hint, p.name.len() as u32);
    out.extend_from_slice(p.name.as_bytes());
    if !p.metadata.is_empty() {
        sized(&mut out, hint, p.metadata.len() as u32);
        out.extend_from_slice(p.metadata.as_bytes());
    }
    out
}

fn write_compound(o: &mut Ogawa, props: &[Prop]) -> u64 {
    let mut children = Vec::new();
    let mut headers = Vec::new();
    for p in props {
        let (child, samples) = match &p.body {
            Body::Compound(inner) => (write_compound(o, inner), 0),
            Body::Scalar(samples) | Body::Array(samples) => {
                let is_array = matches!(p.body, Body::Array(_));
                let size =
                    super::archive::pod_size(p.pod).unwrap_or(1) * usize::from(p.extent.max(1));
                let mut blocks = Vec::new();
                for s in samples.iter().take(if p.constant { 1 } else { usize::MAX }) {
                    let mut bytes = vec![0u8; 16]; // digest
                    bytes.extend_from_slice(s);
                    blocks.push(o.data(&bytes));
                    if is_array {
                        blocks.push(o.data(&((s.len() / size) as u64).to_le_bytes()));
                    }
                }
                (o.group(&blocks), samples.len() as u32)
            }
        };
        children.push(child);
        headers.extend(property_header(p, samples));
    }
    children.push(o.data(&headers));
    o.group(&children)
}

#[derive(Clone, Default)]
pub(crate) struct Obj {
    pub name: String,
    pub metadata: String,
    pub props: Vec<Prop>,
    pub children: Vec<Obj>,
}

impl Obj {
    pub fn new(name: &str, schema: &str, props: Vec<Prop>) -> Self {
        let metadata = if schema.is_empty() { String::new() } else { format!("schema={schema}") };
        Self { name: name.into(), metadata, props, children: Vec::new() }
    }
    pub fn with(mut self, children: Vec<Obj>) -> Self {
        self.children = children;
        self
    }
}

/// Writes an object's group (properties, children, headers); gives its offset.
pub(crate) fn write_object(o: &mut Ogawa, object: &Obj) -> u64 {
    let mut children = vec![write_compound(o, &object.props)];
    let mut headers = Vec::new();
    for c in &object.children {
        children.push(write_object(o, c));
        headers.extend_from_slice(&(c.name.len() as u32).to_le_bytes());
        headers.extend_from_slice(c.name.as_bytes());
        headers.push(0xFF);
        headers.extend_from_slice(&(c.metadata.len() as u32).to_le_bytes());
        headers.extend_from_slice(c.metadata.as_bytes());
    }
    headers.extend_from_slice(&[0; 32]); // hashes
    children.push(o.data(&headers));
    o.group(&children)
}

/// One time sampling's bytes: evenly spaced samples.
pub(crate) fn uniform_sampling(samples: u32, per_second: f64, start: f64) -> Vec<u8> {
    let mut out = samples.to_le_bytes().to_vec();
    out.extend_from_slice(&(1.0 / per_second).to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out
}

/// A whole archive: the root's six parts around the given top-level objects.
pub(crate) fn archive(objects: Vec<Obj>, extra_samplings: &[u8]) -> Vec<u8> {
    let mut o = Ogawa::new();
    let top =
        write_object(&mut o, &Obj { name: "ABC".into(), children: objects, ..Obj::default() });
    finish_archive(o, top, extra_samplings)
}

pub(crate) fn finish_archive(mut o: Ogawa, top: u64, extra_samplings: &[u8]) -> Vec<u8> {
    // Sampling 0 is always the static one.
    let mut samplings = uniform_sampling(1, 1.0, 0.0);
    samplings.extend_from_slice(extra_samplings);
    let root = [
        o.data(&1i32.to_le_bytes()),
        o.data(&10709i32.to_le_bytes()),
        top,
        o.data(b"_ai_Application=testkit"),
        o.data(&samplings),
        o.data(&[]),
    ];
    let root = o.group(&root);
    o.finish(root)
}

/// An Xform with one matrix operation.
pub(crate) fn xform(name: &str, matrix: [f64; 16], children: Vec<Obj>) -> Obj {
    let props = vec![Prop::compound(
        ".xform",
        vec![
            Prop::scalar(".inherits", 0, 1, vec![1]),
            Prop::scalar(".ops", U8, 1, vec![3 << 4]),
            Prop::scalar(".vals", F64, 16, f64s(&matrix)),
        ],
    )];
    Obj::new(name, "AbcGeom_Xform_v3", props).with(children)
}

pub(crate) fn translation(x: f64, y: f64, z: f64) -> [f64; 16] {
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, y, z, 1.0]
}

/// A PolyMesh (or, with another schema, a SubD) with extra `.geom` properties.
pub(crate) fn mesh(
    name: &str,
    schema: &str,
    positions: &[f32],
    counts: &[i32],
    indices: &[i32],
    extra: Vec<Prop>,
) -> Obj {
    let mut geom = vec![
        Prop::array("P", F32, 3, f32s(positions)),
        Prop::array(".faceIndices", I32, 1, i32s(indices)),
        Prop::array(".faceCounts", I32, 1, i32s(counts)),
    ];
    geom.extend(extra);
    Obj::new(name, schema, vec![Prop::compound(".geom", geom)])
}

/// A unit square in the XY plane, its corners listed clockwise seen from
/// +Z (so, as Alembic orders faces, it faces +Z).
pub(crate) const SQUARE: [f32; 12] = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0];
