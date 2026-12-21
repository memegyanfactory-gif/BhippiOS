//! The commands that pose a rig and drive it (engine plan G5.2): forward
//! rotations, IK chains with a pole and the IK/FK switch, copy, limit and
//! look-at constraints, shape keys and the humanoid rig. They live in the
//! same command list as every other edit, so they are saved in the
//! model's `.model.txt`, undone and replayed like it. Bones are named by
//! their zero-based index, as `bone` writes them.

use std::fmt;

use crate::command::{
    Args, Call, Change, CommandError, Kind, Param, Spec, write_groups, write_ids, write_point,
};
use crate::mesh::{Mesh, VertexId};
use crate::rig_pose::{self, Chain, Constraint, Rule, ShapeKey};

const fn p(name: &'static str, kind: Kind, about: &'static str) -> Param {
    Param { name, kind, about }
}

const NAME: Param = p("label", Kind::Label, "Its name: letters, digits, dash, dot or underscore");
const BONE: Param = p("bone", Kind::Count, "The bone it moves, by index from 0");

/// The pose commands, in the order the docs list them.
pub const POSE_COMMANDS: &[Spec] = &[
    Spec {
        name: "pose_bone",
        about: "Turns a bone against its parent (forward kinematics): degrees about X, then Y, then Z. [0,0,0] is rest.",
        params: &[
            p("index", Kind::Count, "The bone, by index from 0"),
            p("rotation", Kind::Point, "Degrees about X, Y and Z"),
        ],
    },
    Spec {
        name: "ik_chain",
        about: "Sets or appends (index = count) an IK chain: `length` bones ending at `tip` reach for `target`, bending towards `pole`. It starts in IK.",
        params: &[
            p("index", Kind::Count, "The chain's place, from 0"),
            NAME,
            p("tip", Kind::Count, "The last bone of the chain"),
            p("length", Kind::Count, "How many bones, 1 to 32 (2 for an arm or a leg)"),
            p("target", Kind::Point, "Where the tip's tail reaches"),
            p("pole", Kind::Point, "A point on the side the chain bends to"),
        ],
    },
    Spec {
        name: "ik_target",
        about: "Moves an IK chain's target.",
        params: &[p("index", Kind::Count, "The chain"), p("target", Kind::Point, "Its new place")],
    },
    Spec {
        name: "ik_switch",
        about: "Switches a chain to IK (ik=1) or FK (ik=0) without a jump: FK takes the solved rotations, IK takes the tip's place as its target.",
        params: &[p("index", Kind::Count, "The chain"), p("ik", Kind::Count, "1 for IK, 0 for FK")],
    },
    Spec {
        name: "copy_rotation",
        about: "Constraint: the bone turns as another bone does. Constraints run after IK in a fixed order; a loop is refused.",
        params: &[NAME, BONE, p("from", Kind::Count, "The bone it copies")],
    },
    Spec {
        name: "copy_location",
        about: "Constraint: the bone's head stands on another bone's head.",
        params: &[NAME, BONE, p("from", Kind::Count, "The bone it copies")],
    },
    Spec {
        name: "limit_rotation",
        about: "Constraint: keeps the bone's own rotation (degrees about X, Y, Z) between min and max.",
        params: &[
            NAME,
            BONE,
            p("min", Kind::Point, "Least degrees about X, Y and Z"),
            p("max", Kind::Point, "Most degrees about X, Y and Z"),
        ],
    },
    Spec {
        name: "look_at",
        about: "Constraint: the bone points at another bone's head.",
        params: &[NAME, BONE, p("to", Kind::Count, "The bone it looks at")],
    },
    Spec { name: "remove_constraint", about: "Takes a constraint out by name.", params: &[NAME] },
    Spec {
        name: "shape_key",
        about: "Adds a shape key, or sets its value (0 is the base shape, 1 the whole key).",
        params: &[NAME, p("value", Kind::Number, "How much of it, -10 to 10")],
    },
    Spec {
        name: "shape_key_move",
        about: "Moves vertices in a shape key (the base shape stays).",
        params: &[
            NAME,
            p("vertices", Kind::Vertices, "The vertices to move"),
            p("by", Kind::Point, "How far"),
        ],
    },
    Spec {
        name: "remove_bone",
        about: "Takes a bone out: its children hang from its parent, its weights go to its parent, chains through it and constraints on or reading it go too. Later bones move down one.",
        params: &[p("index", Kind::Count, "The bone, by index from 0")],
    },
    Spec {
        name: "remove_ik_chain",
        about: "Takes an IK chain out; its bones keep the pose they had (as FK).",
        params: &[p("index", Kind::Count, "The chain")],
    },
    Spec { name: "remove_shape_key", about: "Takes a shape key out by name.", params: &[NAME] },
    Spec {
        name: "humanoid",
        about: "Builds the humanoid rig (19 bones, IK for arms and legs) from 14 joints: hips, spine, chest, neck, head, head_end, then the left side (+X): shoulder, elbow, wrist, hand_end, hip, knee, ankle, toe. The right side is mirrored. Needs no bones yet.",
        params: &[p("joints", Kind::Points, "The 14 joints in that order")],
    },
];

#[derive(Debug, Clone, PartialEq)]
pub enum RigOp {
    PoseBone { index: u32, rotation: [f32; 3] },
    IkChain { index: u32, label: String, tip: u32, length: u32, target: [f32; 3], pole: [f32; 3] },
    IkTarget { index: u32, target: [f32; 3] },
    IkSwitch { index: u32, ik: u32 },
    CopyRotation { label: String, bone: u32, from: u32 },
    CopyLocation { label: String, bone: u32, from: u32 },
    LimitRotation { label: String, bone: u32, min: [f32; 3], max: [f32; 3] },
    LookAt { label: String, bone: u32, to: u32 },
    RemoveConstraint { label: String },
    ShapeKey { label: String, value: f32 },
    ShapeKeyMove { label: String, vertices: Vec<VertexId>, by: [f32; 3] },
    RemoveBone { index: u32 },
    RemoveIkChain { index: u32 },
    RemoveShapeKey { label: String },
    Humanoid { joints: Vec<[f32; 3]> },
}

/// Whether a command name is one of these.
pub fn owns(name: &str) -> bool {
    POSE_COMMANDS.iter().any(|s| s.name == name)
}

impl RigOp {
    pub fn name(&self) -> &'static str {
        match self {
            RigOp::PoseBone { .. } => "pose_bone",
            RigOp::IkChain { .. } => "ik_chain",
            RigOp::IkTarget { .. } => "ik_target",
            RigOp::IkSwitch { .. } => "ik_switch",
            RigOp::CopyRotation { .. } => "copy_rotation",
            RigOp::CopyLocation { .. } => "copy_location",
            RigOp::LimitRotation { .. } => "limit_rotation",
            RigOp::LookAt { .. } => "look_at",
            RigOp::RemoveConstraint { .. } => "remove_constraint",
            RigOp::ShapeKey { .. } => "shape_key",
            RigOp::ShapeKeyMove { .. } => "shape_key_move",
            RigOp::RemoveBone { .. } => "remove_bone",
            RigOp::RemoveIkChain { .. } => "remove_ik_chain",
            RigOp::RemoveShapeKey { .. } => "remove_shape_key",
            RigOp::Humanoid { .. } => "humanoid",
        }
    }

    pub(crate) fn read(spec: &'static Spec, call: &Call) -> Result<Self, CommandError> {
        let a = Args { spec, call };
        Ok(match spec.name {
            "pose_bone" => {
                RigOp::PoseBone { index: a.count("index")?, rotation: a.point("rotation")? }
            }
            "ik_chain" => RigOp::IkChain {
                index: a.count("index")?,
                label: a.label()?,
                tip: a.count("tip")?,
                length: a.count("length")?,
                target: a.point("target")?,
                pole: a.point("pole")?,
            },
            "ik_target" => RigOp::IkTarget { index: a.count("index")?, target: a.point("target")? },
            "ik_switch" => {
                let ik = a.count("ik")?;
                if ik > 1 {
                    return Err(a
                        .wrong_type("ik", Kind::Count, &ik.to_string())
                        .fix("Give 1 for IK or 0 for FK."));
                }
                RigOp::IkSwitch { index: a.count("index")?, ik }
            }
            "copy_rotation" => RigOp::CopyRotation {
                label: a.label()?,
                bone: a.count("bone")?,
                from: a.count("from")?,
            },
            "copy_location" => RigOp::CopyLocation {
                label: a.label()?,
                bone: a.count("bone")?,
                from: a.count("from")?,
            },
            "limit_rotation" => RigOp::LimitRotation {
                label: a.label()?,
                bone: a.count("bone")?,
                min: a.point("min")?,
                max: a.point("max")?,
            },
            "look_at" => {
                RigOp::LookAt { label: a.label()?, bone: a.count("bone")?, to: a.count("to")? }
            }
            "remove_constraint" => RigOp::RemoveConstraint { label: a.label()? },
            "shape_key" => RigOp::ShapeKey { label: a.label()?, value: a.number("value")? },
            "shape_key_move" => RigOp::ShapeKeyMove {
                label: a.label()?,
                vertices: a.vertices("vertices")?,
                by: a.point("by")?,
            },
            "remove_bone" => RigOp::RemoveBone { index: a.count("index")? },
            "remove_ik_chain" => RigOp::RemoveIkChain { index: a.count("index")? },
            "remove_shape_key" => RigOp::RemoveShapeKey { label: a.label()? },
            "humanoid" => RigOp::Humanoid { joints: a.groups::<3>("joints", Kind::Points)? },
            other => unreachable!("{other} is not a pose command"),
        })
    }

    pub(crate) fn write_args(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pt = |f: &mut fmt::Formatter<'_>, key: &str, v: &[f32; 3]| {
            write!(f, " {key}=")?;
            write_point(f, v)
        };
        match self {
            RigOp::PoseBone { index, rotation } => {
                write!(f, " index={index}")?;
                pt(f, "rotation", rotation)
            }
            RigOp::IkChain { index, label, tip, length, target, pole } => {
                write!(f, " index={index} label={label} tip={tip} length={length}")?;
                pt(f, "target", target)?;
                pt(f, "pole", pole)
            }
            RigOp::IkTarget { index, target } => {
                write!(f, " index={index}")?;
                pt(f, "target", target)
            }
            RigOp::IkSwitch { index, ik } => write!(f, " index={index} ik={ik}"),
            RigOp::CopyRotation { label, bone, from }
            | RigOp::CopyLocation { label, bone, from } => {
                write!(f, " label={label} bone={bone} from={from}")
            }
            RigOp::LimitRotation { label, bone, min, max } => {
                write!(f, " label={label} bone={bone}")?;
                pt(f, "min", min)?;
                pt(f, "max", max)
            }
            RigOp::LookAt { label, bone, to } => write!(f, " label={label} bone={bone} to={to}"),
            RigOp::RemoveConstraint { label } => write!(f, " label={label}"),
            RigOp::ShapeKey { label, value } => write!(f, " label={label} value={value}"),
            RigOp::ShapeKeyMove { label, vertices, by } => {
                write!(f, " label={label} vertices=")?;
                write_ids(f, vertices)?;
                pt(f, "by", by)
            }
            RigOp::RemoveBone { index } | RigOp::RemoveIkChain { index } => {
                write!(f, " index={index}")
            }
            RigOp::RemoveShapeKey { label } => write!(f, " label={label}"),
            RigOp::Humanoid { joints } => {
                f.write_str(" joints=")?;
                write_groups(f, joints)
            }
        }
    }

    fn refuse(&self, code: &'static str, message: impl Into<String>) -> CommandError {
        CommandError::new(code, self.name(), message.into())
    }

    /// Runs it. On an error the mesh is unchanged.
    pub(crate) fn apply(&self, mesh: &mut Mesh) -> Result<Change, CommandError> {
        let mut rig = mesh.rig.clone();
        let bones = rig.bones().to_vec();
        let n = bones.len();
        let bone = |i: u32, what: &str| -> Result<usize, CommandError> {
            if (i as usize) < n {
                Ok(i as usize)
            } else {
                Err(self
                    .refuse(
                        "missing_bone",
                        format!("There is no bone {i} ({what}); the rig has {n}."),
                    )
                    .fix("Add bones with `bone` first; bones count from 0."))
            }
        };
        let s = &mut rig.setup;
        let unique = |s: &rig_pose::Setup, name: &str| {
            if s.constraints.iter().any(|c| c.name == name) {
                Err(self
                    .refuse("duplicate_name", format!("A constraint is already called `{name}`."))
                    .fix("Choose another name, or remove_constraint first."))
            } else {
                Ok(())
            }
        };
        let constrain = |s: &mut rig_pose::Setup, label: &str, b: usize, rule: Rule| {
            unique(s, label)?;
            s.constraints.push(Constraint { name: label.into(), bone: b, rule });
            s.order(&bones).map(|_| ()).map_err(|e| {
                self.refuse("constraint_loop", format!("{e}."))
                    .fix("A constraint may not read a bone it moves, or a bone hanging below it.")
            })
        };
        match self {
            RigOp::PoseBone { index, rotation } => {
                let i = bone(*index, "index")?;
                s.local.resize(n, rig_pose::IDENTITY);
                s.local[i] = rig_pose::from_euler(*rotation);
            }
            RigOp::IkChain { index, label, tip, length, target, pole } => {
                let k = *index as usize;
                if k > s.chains.len() {
                    return Err(self
                        .refuse(
                            "missing_chain",
                            format!("There is no chain {k}; there are {}.", s.chains.len()),
                        )
                        .fix("Use the chain count to add one."));
                }
                bone(*tip, "tip")?;
                rig_pose::chain_bones(&bones, *tip as usize, *length as usize)
                    .map_err(|e| self.refuse("bad_chain", format!("{e}.")))?;
                if s.chains.iter().enumerate().any(|(j, c)| j != k && c.name == *label) {
                    return Err(self.refuse(
                        "duplicate_name",
                        format!("A chain is already called `{label}`."),
                    ));
                }
                let c = Chain {
                    name: label.clone(),
                    tip: *tip as usize,
                    length: *length as usize,
                    target: *target,
                    pole: *pole,
                    ik: true,
                };
                if k == s.chains.len() { s.chains.push(c) } else { s.chains[k] = c }
            }
            RigOp::IkTarget { index, target } => {
                let c = s.chains.get_mut(*index as usize).ok_or_else(|| {
                    self.refuse("missing_chain", format!("There is no chain {index}."))
                })?;
                c.target = *target;
            }
            RigOp::IkSwitch { index, ik } => {
                s.switch(&bones, *index as usize, *ik == 1)
                    .map_err(|e| self.refuse("missing_chain", format!("{e}.")))?;
            }
            RigOp::CopyRotation { label, bone: b, from } => {
                let (b, f) = (bone(*b, "bone")?, bone(*from, "from")?);
                constrain(s, label, b, Rule::CopyRotation(f))?;
            }
            RigOp::CopyLocation { label, bone: b, from } => {
                let (b, f) = (bone(*b, "bone")?, bone(*from, "from")?);
                constrain(s, label, b, Rule::CopyLocation(f))?;
            }
            RigOp::LimitRotation { label, bone: b, min, max } => {
                let b = bone(*b, "bone")?;
                if (0..3).any(|k| min[k] > max[k] || min[k] < -180. || max[k] > 180.) {
                    return Err(self
                        .refuse(
                            "bad_range",
                            "Each min must be at most its max, within -180 to 180.",
                        )
                        .fix("Give min and max in degrees, min first."));
                }
                constrain(s, label, b, Rule::LimitRotation { min: *min, max: *max })?;
            }
            RigOp::LookAt { label, bone: b, to } => {
                let (b, t) = (bone(*b, "bone")?, bone(*to, "to")?);
                if b == t {
                    return Err(self.refuse(
                        "constraint_loop",
                        format!("Constraint loop: {label} -> {label}."),
                    ));
                }
                constrain(s, label, b, Rule::LookAt(t))?;
            }
            RigOp::RemoveConstraint { label } => {
                let k = s.constraints.iter().position(|c| c.name == *label).ok_or_else(|| {
                    self.refuse("missing_constraint", format!("No constraint is called `{label}`."))
                })?;
                s.constraints.remove(k);
            }
            RigOp::ShapeKey { label, value } => {
                if !(-10.0..=10.0).contains(value) {
                    return Err(self.refuse("out_of_range", "A shape key's value is -10 to 10."));
                }
                match s.shapes.iter_mut().find(|k| k.name == *label) {
                    Some(k) => k.value = *value,
                    None => s.shapes.push(ShapeKey {
                        name: label.clone(),
                        value: *value,
                        deltas: Vec::new(),
                    }),
                }
            }
            RigOp::ShapeKeyMove { label, vertices, by } => {
                let k = s.shapes.iter_mut().find(|k| k.name == *label).ok_or_else(|| {
                    self.refuse("missing_shape_key", format!("No shape key is called `{label}`."))
                        .fix("Add it with `shape_key` first.")
                })?;
                if let Some(v) = vertices.iter().find(|v| !mesh.has_vertex(**v)) {
                    return Err(self.refuse("missing_vertex", format!("There is no vertex {v}.")));
                }
                for v in vertices {
                    match k.deltas.binary_search_by_key(&v.0, |d| d.0) {
                        Ok(at) => {
                            let d = &mut k.deltas[at].1;
                            *d = std::array::from_fn(|i| d[i] + by[i]);
                        }
                        Err(at) => k.deltas.insert(at, (v.0, *by)),
                    }
                }
                k.deltas.retain(|d| d.1 != [0.; 3]);
            }
            RigOp::RemoveBone { index } => {
                let i = bone(*index, "index")?;
                rig.remove_bone(i).map_err(|e| self.refuse("missing_bone", format!("{e}.")))?;
            }
            RigOp::RemoveIkChain { index } => {
                let k = *index as usize;
                if k >= s.chains.len() {
                    return Err(self.refuse("missing_chain", format!("There is no chain {k}.")));
                }
                // Its bones keep their pose: as FK first, then out.
                s.switch(&bones, k, false)
                    .map_err(|e| self.refuse("missing_chain", format!("{e}.")))?;
                s.chains.remove(k);
            }
            RigOp::RemoveShapeKey { label } => {
                let k = s.shapes.iter().position(|k| k.name == *label).ok_or_else(|| {
                    self.refuse("missing_shape_key", format!("No shape key is called `{label}`."))
                })?;
                s.shapes.remove(k);
            }
            RigOp::Humanoid { joints } => {
                if n > 0 {
                    return Err(self
                        .refuse("rig", "The humanoid rig needs a model without bones.")
                        .fix("Build it first, then add other bones."));
                }
                let (new, chains) = rig_pose::humanoid(joints)
                    .map_err(|e| self.refuse("bad_joints", format!("{e}.")))?;
                for (i, b) in new.into_iter().enumerate() {
                    rig.set(i, b).map_err(|e| self.refuse("bad_joints", format!("{e}.")))?;
                }
                rig.setup.chains.extend(chains);
            }
        }
        mesh.rig = rig;
        let c = (mesh.vertex_count(), mesh.edge_count(), mesh.face_count());
        Ok(Change {
            vertices: (c.0, c.0),
            edges: (c.1, c.1),
            faces: (c.2, c.2),
            ..Change::default()
        })
    }
}

/// A written example of each pose command, for the docs and the tests.
pub fn sample(name: &str) -> String {
    let rest = match name {
        "pose_bone" => "index=1 rotation=[0, 45, 0]",
        "ik_chain" => "index=0 label=arm tip=1 length=2 target=[0.4, 0, 0.3] pole=[0, 1, 0]",
        "ik_target" => "index=0 target=[0.3, 0.1, 0.2]",
        "ik_switch" => "index=0 ik=0",
        "copy_rotation" => "label=follow bone=1 from=0",
        "copy_location" => "label=stick bone=1 from=0",
        "limit_rotation" => "label=elbow bone=1 min=[-10, 0, -150] max=[10, 0, 0]",
        "look_at" => "label=aim bone=0 to=1",
        "remove_constraint" => "label=aim",
        "shape_key" => "label=smile value=0.5",
        "shape_key_move" => "label=smile vertices=[0, 3] by=[0, 0, 0.1]",
        "remove_bone" => "index=1",
        "remove_ik_chain" => "index=0",
        "remove_shape_key" => "label=smile",
        "humanoid" => {
            "joints=[0, 0, 1, 0, 0, 1.15, 0, 0, 1.35, 0, 0, 1.5, 0, 0, 1.6, 0, 0, 1.8, 0.2, 0, 1.45, 0.45, 0.02, 1.45, 0.7, 0, 1.45, 0.8, 0, 1.45, 0.1, 0, 0.95, 0.1, -0.02, 0.5, 0.1, 0, 0.08, 0.1, -0.15, 0]"
        }
        _ => "",
    };
    format!("{name} {rest}")
}

#[cfg(test)]
mod tests {
    use crate::{Command, History, Mesh};

    fn cylinder() -> Mesh {
        // An upright 1 m arm of 8 rings, two bones.
        let mut points = Vec::new();
        let mut faces = Vec::new();
        let n = 8u32;
        for ring in 0..=8u32 {
            for side in 0..n {
                let a = std::f32::consts::TAU * side as f32 / n as f32;
                points.push([0.1 * a.cos(), 0.1 * a.sin(), ring as f32 / 8.]);
                if ring < 8 {
                    let i = ring * n + side;
                    let j = ring * n + (side + 1) % n;
                    faces.push(vec![i, j, j + n, i + n]);
                }
            }
        }
        faces.push((0..n).rev().collect());
        faces.push((8 * n..9 * n).collect());
        Mesh::build(&points, &faces).unwrap()
    }

    fn run(h: &mut History, line: &str) {
        h.run(Command::parse(line).unwrap_or_else(|e| panic!("{line}: {e}")))
            .unwrap_or_else(|e| panic!("{line}: {e}"));
    }

    #[test]
    fn ik_by_commands_reaches_replays_and_undoes() {
        let base = cylinder();
        let mut h = History::new(base.clone());
        for line in [
            "bone index=0 label=upper parent=0 head=[0,0,0] tail=[0,0.01,0.5]",
            "bone index=1 label=lower parent=1 head=[0,0.01,0.5] tail=[0,0,1]",
            "bind_weights",
            "ik_chain index=0 label=arm tip=1 length=2 target=[0.5,0,0.5] pole=[0,1,0.5]",
        ] {
            run(&mut h, line);
        }
        let rig = &h.mesh().rig;
        let posed = rig.posed();
        let tip = posed.tail(rig.bones(), 1);
        let d: f32 = (0..3).map(|k| (tip[k] - [0.5, 0., 0.5][k]).powi(2)).sum::<f32>().sqrt();
        assert!(d < 1e-3, "tip {tip:?}");
        // The skinned top ring follows the lower bone.
        let top = crate::VertexId(8 * 8);
        let moved = rig.deform(&posed, top, h.mesh().position(top).unwrap());
        assert!(moved[0] > 0.3, "{moved:?}");
        // Saved as text, replayed the same.
        let text = h.to_text();
        assert!(text.contains("ik_chain index=0 label=arm"));
        let again = History::from_text(base, &text).unwrap();
        assert_eq!(again.mesh(), h.mesh());
        // FK switch is one step that undoes exactly.
        let before = h.mesh().clone();
        run(&mut h, "ik_switch index=0 ik=0");
        assert!(!h.mesh().rig.setup().chains[0].ik);
        assert!(h.undo());
        assert_eq!(h.mesh(), &before);
    }

    #[test]
    fn a_constraint_loop_by_commands_is_refused_by_name_and_changes_nothing() {
        let mut h = History::new(cylinder());
        for line in [
            "bone index=0 label=a parent=0 head=[0,0,0] tail=[0,0,0.5]",
            "bone index=1 label=b parent=0 head=[0.5,0,0] tail=[0.5,0,0.5]",
            "copy_rotation label=follow bone=1 from=0",
        ] {
            run(&mut h, line);
        }
        let before = h.mesh().clone();
        let e = h.run(Command::parse("look_at label=back bone=0 to=1").unwrap()).unwrap_err();
        assert_eq!(e.code, "constraint_loop");
        assert!(e.message.contains("follow") && e.message.contains("back"), "{}", e.message);
        assert_eq!(h.mesh(), &before);
    }

    #[test]
    fn shape_keys_edit_mix_and_lock_geometry() {
        let mut h = History::new(cylinder());
        run(&mut h, "shape_key label=bulge value=0.5");
        run(&mut h, "shape_key_move label=bulge vertices=[0,1] by=[0,0,0.2]");
        let rig = &h.mesh().rig;
        let posed = rig.posed();
        let v = crate::VertexId(0);
        let p = h.mesh().position(v).unwrap();
        let q = rig.deform(&posed, v, p);
        assert!((q[2] - p[2] - 0.1).abs() < 1e-6);
        // Faces are kept while a shape key names vertices.
        assert!(h.run(Command::parse("box position=[3,0,0] size=[1,1,1]").unwrap()).is_err());
    }

    #[test]
    fn removing_a_bone_keeps_children_weights_and_valid_chains() {
        let mut h = History::new(cylinder());
        run(&mut h, &super::sample("humanoid"));
        run(&mut h, "bind_weights");
        let rig = &h.mesh().rig;
        let n = rig.bones().len();
        let names =
            |r: &crate::rig::Rig| r.bones().iter().map(|b| b.name.clone()).collect::<Vec<_>>();
        let before = names(rig);
        let spine = before.iter().position(|b| b == "Spine").unwrap();
        let chest_parent = rig.bones()[spine + 1].parent;
        assert_eq!(chest_parent, Some(spine));
        run(&mut h, &format!("remove_bone index={spine}"));
        let rig = &h.mesh().rig;
        assert_eq!(rig.bones().len(), n - 1);
        // Chest now hangs from Hips.
        let chest = names(rig).iter().position(|b| b == "Chest").unwrap();
        assert_eq!(rig.bones()[chest].parent, Some(0));
        for (i, b) in rig.bones().iter().enumerate() {
            assert!(b.parent.is_none_or(|p| p < i));
        }
        // Weights still sum to one and name live bones.
        for v in h.mesh().vertices() {
            let row = rig.weights(v).unwrap();
            assert!((row.iter().map(|x| x.1).sum::<f32>() - 1.).abs() < 1e-5);
            assert!(row.iter().all(|x| x.0 < rig.bones().len()));
        }
        // The four limb chains do not pass through the spine and stay valid.
        assert_eq!(rig.setup().chains.len(), 4);
        for c in &rig.setup().chains {
            let list = crate::rig_pose::chain_bones(rig.bones(), c.tip, c.length).unwrap();
            assert!(rig.bones()[c.tip].name.starts_with("Lower"), "{list:?}");
        }
        // Removing an arm bone drops that arm's chain only.
        let upper = names(rig).iter().position(|b| b == "UpperArm.L").unwrap();
        run(&mut h, &format!("remove_bone index={upper}"));
        assert_eq!(h.mesh().rig.setup().chains.len(), 3);
        assert!(h.undo());
        assert_eq!(h.mesh().rig.setup().chains.len(), 4);
    }

    #[test]
    fn removing_a_chain_keeps_the_pose() {
        let mut h = History::new(cylinder());
        for line in [
            "bone index=0 label=upper parent=0 head=[0,0,0] tail=[0,0.01,0.5]",
            "bone index=1 label=lower parent=1 head=[0,0.01,0.5] tail=[0,0,1]",
            "ik_chain index=0 label=arm tip=1 length=2 target=[0.5,0,0.5] pole=[0,1,0.5]",
        ] {
            run(&mut h, line);
        }
        let before = h.mesh().rig.posed();
        run(&mut h, "remove_ik_chain index=0");
        let after = h.mesh().rig.posed();
        for i in 0..2 {
            assert!(crate::rig_pose::angle_between(before.rot[i], after.rot[i]) <= 0.1);
        }
        run(&mut h, "shape_key label=k value=1");
        run(&mut h, "remove_shape_key label=k");
        assert!(h.mesh().rig.setup().shapes.is_empty());
    }

    #[test]
    fn humanoid_by_command_makes_nineteen_bones_and_four_chains() {
        let mut h = History::new(cylinder());
        run(&mut h, &super::sample("humanoid"));
        let rig = &h.mesh().rig;
        assert_eq!(rig.bones().len(), 19);
        assert_eq!(rig.setup().chains.len(), 4);
        assert!(h.run(Command::parse(&super::sample("humanoid")).unwrap()).is_err());
    }
}
