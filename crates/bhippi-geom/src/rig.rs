//! Rest skeleton and sparse vertex influences in modelling coordinates.
use crate::{Mesh, VertexId};
type Point = [f32; 3];
pub type Weights = Vec<(usize, f32)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub head: Point,
    pub tail: Point,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rig {
    bones: Vec<Bone>,
    weights: Vec<Weights>,
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Point, b: Point) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn mirror([x, y, z]: Point) -> Point {
    [-x, y, z]
}
fn distance(p: Point, b: &Bone) -> f32 {
    let v = sub(b.tail, b.head);
    let u = sub(p, b.head);
    let t = (dot(u, v) / dot(v, v)).clamp(0., 1.);
    let d = sub(u, v.map(|x| x * t));
    dot(d, d)
}
fn normalize(mut row: Weights) -> Weights {
    row.retain(|(_, w)| *w > 0.);
    row.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    row.truncate(4);
    let sum: f32 = row.iter().map(|x| x.1).sum();
    for x in &mut row {
        x.1 /= sum;
    }
    row
}
fn add(row: &mut Weights, i: usize, w: f32) {
    if let Some(x) = row.iter_mut().find(|x| x.0 == i) {
        x.1 += w;
    } else {
        row.push((i, w));
    }
}
impl Rig {
    pub fn bones(&self) -> &[Bone] {
        &self.bones
    }
    pub fn weights(&self, v: VertexId) -> Option<&[(usize, f32)]> {
        self.weights.get(v.index()).map(Vec::as_slice)
    }
    /// Index equal to length appends. Parent-before-child order prevents cycles.
    pub fn set(&mut self, i: usize, b: Bone) -> Result<(), &'static str> {
        if i > self.bones.len() || i >= 1024 || b.parent.is_some_and(|p| p >= i) {
            return Err("Invalid bone or parent index");
        }
        if b.name.trim().is_empty()
            || self.bones.iter().enumerate().any(|(j, x)| j != i && x.name == b.name)
        {
            return Err("Choose a unique bone name");
        }
        let d = sub(b.tail, b.head);
        if !b.head.iter().chain(&b.tail).all(|x| x.is_finite() && x.abs() < 1e12)
            || dot(d, d) < 1e-16
        {
            return Err("Choose two distinct finite endpoints");
        }
        if i == self.bones.len() {
            self.bones.push(b);
            self.weights.clear();
        } else {
            let old = &self.bones[i];
            if old.head != b.head || old.tail != b.tail || old.parent != b.parent {
                self.weights.clear();
            }
            self.bones[i] = b;
        }
        Ok(())
    }
    pub fn mirror_bone(
        &mut self,
        i: usize,
        name: String,
        parent: Option<usize>,
    ) -> Result<(), &'static str> {
        let b = self.bones.get(i).ok_or("Missing source bone")?;
        self.set(
            self.bones.len(),
            Bone { name, parent, head: mirror(b.head), tail: mirror(b.tail) },
        )
    }
    /// Discrete heat diffusion. Pin the nearest segment as a heat source,
    /// weakening it by squared distance relative to the local edge length.
    pub fn bind(&mut self, m: &Mesh) -> Result<(), &'static str> {
        if self.bones.is_empty() || m.vertex_count() == 0 {
            return Err("Need bones and a mesh");
        }
        let mut rows = vec![vec![]; m.vertex_slots()];
        let mut sources = vec![(0, 0.); m.vertex_slots()];
        for v in m.vertices() {
            let p = m.position(v).unwrap();
            let (id, d) = self
                .bones
                .iter()
                .enumerate()
                .map(|(i, b)| (i, distance(p, b)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            if !d.is_finite() {
                return Err("Invalid mesh coordinates");
            }
            let scale: f32 = m
                .outgoing(v)
                .map(|h| {
                    let e = sub(p, m.position(m.to(h)).unwrap());
                    dot(e, e)
                })
                .sum();
            sources[v.index()] = (id, (scale / d.max(1e-16)).clamp(0.001, 1e6));
            rows[v.index()].push((id, 1.));
        }
        let mut next = rows.clone();
        for _ in 0..32 {
            for v in m.vertices() {
                let (id, power) = sources[v.index()];
                let mut row = vec![(id, power)];
                for h in m.outgoing(v) {
                    for &(i, w) in &rows[m.to(h).index()] {
                        add(&mut row, i, w);
                    }
                }
                next[v.index()] = normalize(row);
            }
            std::mem::swap(&mut next, &mut rows);
        }
        self.weights = rows;
        Ok(())
    }
    pub fn paint(&mut self, v: VertexId, bone: usize, delta: f32) -> Result<(), &'static str> {
        if bone >= self.bones.len() || !(-1.0..=1.0).contains(&delta) {
            return Err("Invalid influence");
        }
        let mut row = self.bound(v)?.to_vec();
        add(&mut row, bone, delta);
        let row = normalize(row);
        if row.is_empty() {
            return Err("Cannot remove last influence");
        }
        self.weights[v.index()] = row;
        Ok(())
    }
    fn bound(&self, v: VertexId) -> Result<&[(usize, f32)], &'static str> {
        self.weights(v).filter(|r| !r.is_empty()).ok_or("Bind this mesh first")
    }
    pub fn smooth(&mut self, m: &Mesh, v: VertexId) -> Result<(), &'static str> {
        self.bound(v)?;
        if !m.has_vertex(v) {
            return Err("Missing vertex");
        }
        let mut row = vec![];
        for h in m.outgoing(v) {
            for &(i, w) in self.bound(m.to(h))? {
                add(&mut row, i, w);
            }
        }
        if !row.is_empty() {
            self.weights[v.index()] = normalize(row);
        }
        Ok(())
    }
    pub fn mirror_weights(&mut self, m: &Mesh, v: VertexId) -> Result<(), &'static str> {
        let p = mirror(m.position(v).ok_or("Missing vertex")?);
        let target =
            m.vertices().find(|&u| m.position(u) == Some(p)).ok_or("Missing mirrored vertex")?;
        self.bound(target)?;
        let mut row = self.bound(v)?.to_vec();
        for (id, _) in &mut row {
            let b = &self.bones[*id];
            *id = self
                .bones
                .iter()
                .position(|x| x.head == mirror(b.head) && x.tail == mirror(b.tail))
                .ok_or("Missing mirrored bone")?;
        }
        self.weights[target.index()] = row;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, History};
    #[test]
    fn each_rig_command_previews_exactly_and_reports_bad_arguments() {
        use crate::{Call, Value, command::RIG_COMMANDS};
        let mut mesh = Mesh::build(
            &[[-1., 0., 0.], [1., 0., 0.], [1., 1., 0.], [-1., 1., 0.]],
            &[vec![0, 1, 2, 3]],
        )
        .unwrap();
        let lines = [
            "bone index=0 label=left parent=0 head=[-1,0,0] tail=[-1,1,0]",
            "mirror_bone index=0 label=right parent=0",
            "bind_weights",
            "paint_weight index=1 vertex=0 delta=0.5",
            "smooth_weights vertex=0",
            "mirror_weights vertex=0",
        ];
        assert_eq!(lines.len(), RIG_COMMANDS.len());
        for (spec, line) in RIG_COMMANDS.iter().zip(lines) {
            let command = Command::parse(line).unwrap();
            assert_eq!(spec.name, command.name());
            let before = mesh.clone();
            let preview = command.dry_run(&mesh).unwrap();
            assert_eq!(mesh, before);
            assert_eq!(command.apply(&mut mesh).unwrap(), preview);
            assert_ne!(mesh, before);
            assert!(mesh.validate().is_empty());
            let wrong = line.replacen(spec.name, &format!("{}x", spec.name), 1);
            let error = Command::parse(&wrong).unwrap_err();
            assert_eq!(error.code, "unknown_command");
            assert!(error.did_you_mean.iter().any(|s| s == spec.name));
            for param in spec.params {
                let mut call = Call::parse(line).unwrap();
                let k = call.args.iter().position(|(name, _)| name == param.name).unwrap();
                call.args[k].1 = Value::Word("!".into());
                let error = Command::from_call(&call).unwrap_err();
                assert_eq!(error.code, "wrong_type");
                assert_eq!(error.location, format!("{}.{}", spec.name, param.name));
                assert!(!error.fix.is_empty() && !param.about.is_empty());
                call.args.remove(k);
                assert_eq!(Command::from_call(&call).unwrap_err().code, "missing_parameter");
                let bad =
                    line.replacen(&format!("{}=", param.name), &format!("{}x=", param.name), 1);
                assert_eq!(Command::parse(&bad).unwrap_err().code, "unknown_parameter");
            }
        }
    }

    #[test]
    fn elbow_quarter_turn_preserves_cylinder_volume() {
        let mut points = Vec::new();
        let mut faces = Vec::new();
        const N: u32 = 16;
        for ring in 0..=20 {
            for side in 0..N {
                let angle = std::f32::consts::TAU * side as f32 / N as f32;
                points.push([0.1 * angle.cos(), 0.1 * angle.sin(), ring as f32 * 0.1 - 1.]);
                if ring < 20 {
                    let a = ring * N + side;
                    let b = ring * N + (side + 1) % N;
                    faces.push(vec![a, b, b + N, a + N]);
                }
            }
        }
        faces.push((0..N).rev().collect());
        faces.push((20 * N..21 * N).collect());
        let mut mesh = Mesh::build(&points, &faces).unwrap();
        let mut rig = Rig::default();
        rig.set(0, Bone { name: "upper".into(), parent: None, head: [0., 0., -1.], tail: [0.; 3] })
            .unwrap();
        rig.set(
            1,
            Bone { name: "lower".into(), parent: Some(0), head: [0.; 3], tail: [0., 0., 1.] },
        )
        .unwrap();
        rig.bind(&mesh).unwrap();
        let rest = mesh.volume();
        assert!(rest > 0.);
        for (i, [x, y, z]) in points.into_iter().enumerate() {
            let v = VertexId(i as u32);
            let w = rig.weights(v).unwrap().iter().find(|x| x.0 == 1).map_or(0., |x| x.1);
            mesh.set_position(v, [x * (1. - w) + z * w, y, z * (1. - w) - x * w]).unwrap();
        }
        let ratio = mesh.volume() / rest;
        assert!((ratio - 1.).abs() <= 0.15, "volume ratio {ratio}");
    }

    #[test]
    fn rig_replays_and_paint_undo_is_exact() {
        let base = Mesh::build(
            &[[-1., 0., 0.], [1., 0., 0.], [1., 1., 0.], [-1., 1., 0.]],
            &[vec![0, 1, 2, 3]],
        )
        .unwrap();
        let mut h = History::new(base.clone());
        for line in [
            "bone index=0 label=left parent=0 head=[-1,0,0] tail=[-1,1,0]",
            "mirror_bone index=0 label=right parent=0",
            "bind_weights",
        ] {
            h.run(Command::parse(line).unwrap()).unwrap();
        }
        let original = h.mesh().rig.clone();
        let left = VertexId(0);
        let right = VertexId(1);
        assert_eq!(original.weights(left).unwrap()[0].0, 0);
        assert_eq!(original.weights(right).unwrap()[0].0, 1);
        h.run(Command::parse("paint_weight index=1 vertex=0 delta=0.5").unwrap()).unwrap();
        assert_ne!(h.mesh().rig, original);
        assert!(h.undo());
        assert_eq!(h.mesh().rig, original);
        assert!(h.redo());
        h.run(Command::parse("mirror_weights vertex=0").unwrap()).unwrap();
        let r = &h.mesh().rig;
        assert_eq!(r.weights(left).unwrap()[0].1, r.weights(right).unwrap()[0].1);
        h.run(Command::parse("smooth_weights vertex=0").unwrap()).unwrap();
        assert_eq!(History::from_text(base, &h.to_text()).unwrap().mesh(), h.mesh());
        for v in h.mesh().vertices() {
            let row = h.mesh().rig.weights(v).unwrap();
            assert!((1..=4).contains(&row.len()));
            assert!((row.iter().map(|x| x.1).sum::<f32>() - 1.).abs() < 1e-6);
        }
    }
    #[test]
    fn four_strongest_and_invalid_edits() {
        let row = normalize((1..=8).map(|i| (i, i as f32)).collect());
        assert_eq!(row.iter().map(|x| x.0).collect::<Vec<_>>(), [8, 7, 6, 5]);
        let mut rig = Rig::default();
        let b = Bone { name: "root".into(), parent: None, head: [0.; 3], tail: [1.; 3] };
        rig.set(0, b.clone()).unwrap();
        assert!(rig.set(1, b.clone()).is_err());
        assert!(rig.set(0, Bone { parent: Some(0), ..b }).is_err());
        assert_eq!(rig.bones.len(), 1);
    }
}
