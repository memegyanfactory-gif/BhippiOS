//! Rest skeleton and sparse vertex influences in modelling coordinates.
use crate::{Mesh, VertexId};
type Point = [f32; 3];
pub type Weights = Vec<(usize, f32)>;
pub(crate) enum Stroke {
    Paint(usize, f32),
    Smooth,
    Mirror,
}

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
    /// Pose, IK chains, constraints and shape keys (G5.2).
    pub(crate) setup: crate::rig_pose::Setup,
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
    /// Pose, IK chains, constraints and shape keys.
    pub fn setup(&self) -> &crate::rig_pose::Setup {
        &self.setup
    }
    /// Bones and shape keys name vertices, so the faces stay as they are.
    pub fn locks_geometry(&self) -> bool {
        !self.bones.is_empty() || !self.setup.shapes.is_empty()
    }
    /// The solved pose of every bone.
    pub fn posed(&self) -> crate::rig_pose::Posed {
        self.setup.solve(&self.bones)
    }
    /// Where a vertex is drawn: shape keys mixed in, then bent by its
    /// bones (linear blend). Unbound vertices only take the shape keys.
    pub fn deform(&self, posed: &crate::rig_pose::Posed, v: VertexId, p: Point) -> Point {
        let p = self.setup.shaped(v.0, p);
        match self.weights(v).filter(|r| !r.is_empty()) {
            Some(row) => row.iter().fold([0.; 3], |s, &(i, w)| {
                let q = posed.place(&self.bones, i, p);
                std::array::from_fn(|k| s[k] + q[k] * w)
            }),
            None => p,
        }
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
    /// A copy whose pose, chains, constraints and shape keys are `setup`
    /// (the editor's preview while a bone is dragged).
    pub fn with_setup(&self, setup: crate::rig_pose::Setup) -> Rig {
        Rig { bones: self.bones.clone(), weights: self.weights.clone(), setup }
    }
    /// Takes bone `i` out. Its children hang from its parent; its weights
    /// go to its parent (or to the others on the vertex); chains through it
    /// and constraints on or reading it go too; later bones move down one.
    pub fn remove_bone(&mut self, i: usize) -> Result<(), &'static str> {
        if i >= self.bones.len() {
            return Err("There is no such bone");
        }
        let up = self.bones[i].parent;
        let shift = |j: usize| if j > i { j - 1 } else { j };
        // Chains running through the bone go, judged on the old numbers.
        let through: Vec<bool> = self
            .setup
            .chains
            .iter()
            .map(|c| {
                crate::rig_pose::chain_bones(&self.bones, c.tip, c.length)
                    .map_or(true, |list| list.contains(&i))
            })
            .collect();
        self.bones.remove(i);
        for b in &mut self.bones {
            b.parent = match b.parent {
                Some(p) if p == i => up.map(shift),
                Some(p) => Some(shift(p)),
                None => None,
            };
        }
        for row in &mut self.weights {
            if row.is_empty() {
                continue;
            }
            let mut next: Weights = Vec::new();
            for &(b, w) in row.iter() {
                match (b == i, up) {
                    (true, Some(p)) => add(&mut next, shift(p), w),
                    (true, None) => {}
                    (false, _) => add(&mut next, shift(b), w),
                }
            }
            *row = normalize(next);
        }
        let s = &mut self.setup;
        if i < s.local.len() {
            s.local.remove(i);
        }
        let mut k = 0;
        s.chains.retain_mut(|c| {
            let keep = !through[k];
            k += 1;
            c.tip = shift(c.tip);
            keep
        });
        s.constraints.retain_mut(|c| {
            if c.bone == i || c.source() == Some(i) {
                return false;
            }
            c.bone = shift(c.bone);
            use crate::rig_pose::Rule;
            match &mut c.rule {
                Rule::CopyRotation(x) | Rule::CopyLocation(x) | Rule::LookAt(x) => *x = shift(*x),
                Rule::LimitRotation { .. } => {}
            }
            true
        });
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
        self.balance_symmetric_mesh(m, &mut rows);
        self.weights = rows;
        Ok(())
    }

    // Ties in the nearest source and four-weight cutoff favour lower bone IDs.
    // Correct that bias only if reflection preserves the entire rig and mesh.
    fn balance_symmetric_mesh(&self, m: &Mesh, rows: &mut [Weights]) {
        let mut partners = Vec::new();
        for b in &self.bones {
            let mut matches = self
                .bones
                .iter()
                .enumerate()
                .filter(|(_, x)| x.head == mirror(b.head) && x.tail == mirror(b.tail));
            let Some((id, _)) = matches.next() else { return };
            if matches.next().is_some() {
                return;
            }
            partners.push(id);
        }
        if self
            .bones
            .iter()
            .enumerate()
            .any(|(i, b)| b.parent.map(|p| partners[p]) != self.bones[partners[i]].parent)
        {
            return;
        }
        let key = |p: Point| p.map(|x| if x == 0. { 0 } else { x.to_bits() });
        let vertices: std::collections::HashMap<_, _> =
            m.vertices().map(|v| (key(m.position(v).unwrap()), v)).collect();
        if vertices.len() != m.vertex_count() {
            return;
        }
        let reflected = |v| vertices.get(&key(mirror(m.position(v).unwrap()))).copied();
        let mut pairs = Vec::new();
        for v in m.vertices() {
            let Some(u) = reflected(v) else { return };
            for h in m.outgoing(v) {
                let Some(w) = reflected(m.to(h)) else { return };
                if !m.outgoing(u).any(|e| m.to(e) == w) {
                    return;
                }
            }
            if v.index() <= u.index() {
                pairs.push((v.index(), u.index()));
            }
        }
        for (a, b) in pairs {
            let mut row = rows[a].clone();
            for &(i, w) in &rows[b] {
                add(&mut row, partners[i], w);
            }
            if a == b {
                // Keep bilateral influences together on the centre line.
                row.sort_by(|a, b| b.1.total_cmp(&a.1));
                let mut kept = Vec::new();
                for (i, w) in row {
                    let j = partners[i];
                    if i > j || kept.len() + 1 + usize::from(i != j) > 4 {
                        continue;
                    }
                    kept.push((i, w));
                    if i != j {
                        kept.push((j, w));
                    }
                }
                rows[a] = normalize(kept);
            } else {
                rows[a] = normalize(row);
                rows[b] = rows[a].iter().map(|&(i, w)| (partners[i], w)).collect();
            }
        }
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
        self.weights[v.index()] = self.smoothed(m, v)?;
        Ok(())
    }
    fn smoothed(&self, m: &Mesh, v: VertexId) -> Result<Weights, &'static str> {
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
        Ok(if row.is_empty() { self.bound(v)?.to_vec() } else { normalize(row) })
    }
    pub fn mirror_weights(&mut self, m: &Mesh, v: VertexId) -> Result<(), &'static str> {
        let p = mirror(m.position(v).ok_or("Missing vertex")?);
        let target = Self::near(m, p)?;
        let row = self.mirrored(v)?;
        self.bound(target)?;
        self.weights[target.index()] = row;
        Ok(())
    }
    fn near(m: &Mesh, p: Point) -> Result<VertexId, &'static str> {
        // Trigonometric primitives accumulate a few ulps around each ring.
        let tolerance = 8. * f32::EPSILON * p.into_iter().map(f32::abs).fold(0., f32::max);
        let (target, _) = m
            .vertices()
            .map(|u| {
                let d = sub(m.position(u).unwrap(), p);
                (u, dot(d, d))
            })
            .filter(|&(_, d)| d <= tolerance * tolerance)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or("Missing mirrored vertex")?;
        Ok(target)
    }
    fn mirrored(&self, v: VertexId) -> Result<Weights, &'static str> {
        let mut row = self.bound(v)?.to_vec();
        for (id, _) in &mut row {
            let b = &self.bones[*id];
            *id = self
                .bones
                .iter()
                .position(|x| x.head == mirror(b.head) && x.tail == mirror(b.tail))
                .ok_or("Missing mirrored bone")?;
        }
        Ok(row)
    }
    /// Read from one snapshot so smoothing and bilateral strokes do not depend on selection order.
    pub(crate) fn stroke(
        &mut self,
        m: &Mesh,
        vertices: &[VertexId],
        kind: Stroke,
    ) -> Result<(), &'static str> {
        let key = |p: Point| p.map(|x| if x == 0. { 0 } else { x.to_bits() });
        let mut lookup = std::collections::HashMap::new();
        if matches!(kind, Stroke::Mirror) {
            for v in m.vertices() {
                lookup.entry(key(m.position(v).unwrap())).or_insert(v);
            }
        }
        let mut next = self.clone();
        for &v in vertices {
            let p = m.position(v).ok_or("Missing vertex")?;
            match kind {
                Stroke::Paint(i, d) => next.paint(v, i, d)?,
                Stroke::Smooth => next.weights[v.index()] = self.smoothed(m, v)?,
                Stroke::Mirror => {
                    let q = mirror(p);
                    let target = match lookup.get(&key(q)) {
                        Some(&u) => u,
                        None => Self::near(m, q)?,
                    };
                    self.bound(target)?;
                    next.weights[target.index()] = self.mirrored(v)?;
                }
            }
        }
        *self = next;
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
            "weight_paint vertices=[0,3] index=1 delta=0.25",
            "weight_smooth vertices=[0,3]",
            "weight_mirror vertices=[0,3]",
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

    const N: u32 = 16;
    fn cylinder() -> (Mesh, Rig, Vec<Point>) {
        let mut points = Vec::new();
        let mut faces = Vec::new();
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
        let mesh = Mesh::build(&points, &faces).unwrap();
        let mut rig = Rig::default();
        rig.set(0, Bone { name: "upper".into(), parent: None, head: [0., 0., -1.], tail: [0.; 3] })
            .unwrap();
        rig.set(
            1,
            Bone { name: "lower".into(), parent: Some(0), head: [0.; 3], tail: [0., 0., 1.] },
        )
        .unwrap();
        rig.bind(&mesh).unwrap();
        (mesh, rig, points)
    }

    #[test]
    fn cylinder_mirrors_painted_weights_across_every_ring() {
        let (mesh, rig, _) = cylinder();
        let mut painted = rig.clone();
        for v in mesh.vertices() {
            let i = v.index() as u32;
            let opposite = VertexId(i / N * N + (N + N / 2 - i % N) % N);
            let row = rig.weights(v).unwrap();
            assert!((1..=4).contains(&row.len()));
            assert!((row.iter().map(|p| p.1).sum::<f32>() - 1.).abs() < 1e-6);
            for &(id, w) in row {
                let other = rig.weights(opposite).unwrap().iter().find(|p| p.0 == id).unwrap();
                assert!((other.1 - w).abs() < 1e-5);
            }
            if i < opposite.index() as u32 {
                painted.paint(v, 1 - row[0].0, 0.5).unwrap();
                assert_ne!(painted.weights(v), painted.weights(opposite));
                painted.mirror_weights(&mesh, v).unwrap();
                assert_eq!(painted.weights(v), painted.weights(opposite));
            }
        }
    }

    #[test]
    fn elbow_quarter_turn_preserves_cylinder_volume() {
        let (mut mesh, rig, points) = cylinder();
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
    fn stroke_is_atomic_and_one_history_step() {
        let base = Mesh::build(
            &[[-1., 0., 0.], [1., 0., 0.], [1., 1., 0.], [-1., 1., 0.]],
            &[vec![0, 1, 2, 3]],
        )
        .unwrap();
        let mut h = History::new(base.clone());
        for line in [
            "bone index=0 label=L parent=0 head=[-1,0,0] tail=[-1,1,0]",
            "mirror_bone index=0 label=R parent=0",
            "bind_weights",
        ] {
            h.run(Command::parse(line).unwrap()).unwrap();
        }
        let rest = h.mesh().clone();
        assert!(
            h.run(Command::parse("weight_paint vertices=[0,99] index=1 delta=0.25").unwrap())
                .is_err()
        );
        assert_eq!(h.mesh(), &rest);
        h.run(Command::parse("weight_paint vertices=[0,3] index=1 delta=0.25").unwrap()).unwrap();
        for v in [VertexId(0), VertexId(3)] {
            assert_ne!(h.mesh().rig.weights(v), rest.rig.weights(v));
        }
        assert_eq!(History::from_text(base, &h.to_text()).unwrap().mesh(), h.mesh());
        assert!(h.undo());
        assert_eq!(h.mesh(), &rest);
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
