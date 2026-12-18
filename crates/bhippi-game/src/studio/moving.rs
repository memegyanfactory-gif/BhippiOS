//! Moving many points in the Model editor (engine plan G4.24), the parts
//! that need no window: a soft edit's plan as drags to draw while the mouse
//! is held, numbers typed during a drag (Maya's numeric input, Blender's
//! `G X 2 Enter`) and where the manipulator's pivot sits.
//!
//! The view is Y up and the command lists Z up ([`super::modelling`]); the
//! mirror planes are named as the user sees them (X, Y, Z of the view) and
//! turned into the lists' axes here.

use std::sync::Arc;

use bhippi_geom::ops::Axis;
use bhippi_geom::soft::Plan;
use bhippi_texture::view::Deform;

type V3 = [f32; 3];
type Matrix = [[f32; 4]; 3];

/// The view's axis (0 X, 1 Y up, 2 Z) for an axis of the lists.
pub fn view_axis(a: Axis) -> usize {
    match a {
        Axis::X => 0,
        Axis::Y => 2,
        Axis::Z => 1,
    }
}

/// The lists' axis for one of the view's.
pub fn list_axis(view: usize) -> Axis {
    match view {
        0 => Axis::X,
        1 => Axis::Z,
        _ => Axis::Y,
    }
}

/// `m` seen in the mirror across the view's plane `axis = 0`.
fn mirrored(m: Matrix, axis: usize) -> Matrix {
    let s = |i: usize| if i == axis { -1. } else { 1. };
    std::array::from_fn(|i| std::array::from_fn(|j| m[i][j] * s(i) * if j < 3 { s(j) } else { 1. }))
}

/// A soft edit's plan as the drags that draw it: the edit `to` for the
/// direct points, its mirror image for the mirrored ones and the middle of
/// both for those on the plane. The plan is made on the shown mesh
/// ([`super::Model::mesh`], Y up), so its mirror axis is the view's.
pub fn soft_drags(plan: &Plan, to: Matrix) -> Vec<Deform> {
    let deform = |list: &[(bhippi_geom::VertexId, f64)], to: Matrix| Deform {
        vertices: Arc::new(list.iter().map(|(v, _)| v.0).collect()),
        to,
        weights: Some(Arc::new(list.iter().map(|(_, w)| *w as f32).collect())),
    };
    let mut out = vec![deform(&plan.direct, to)];
    if let Some(a) = plan.mirror {
        let flip = mirrored(to, a.index());
        let both: Matrix =
            std::array::from_fn(|i| std::array::from_fn(|j| (to[i][j] + flip[i][j]) / 2.));
        out.push(deform(&plan.mirrored, flip));
        out.push(deform(&plan.middle, both));
    }
    out.retain(|d| !d.vertices.is_empty());
    out
}

/// What the manipulator turns and scales about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pivot {
    /// The middle of what is chosen.
    #[default]
    Selection,
    /// The model's origin.
    Origin,
    /// Under the middle of what is chosen, at its lowest point.
    Floor,
}

impl Pivot {
    pub const ALL: [Pivot; 3] = [Pivot::Selection, Pivot::Origin, Pivot::Floor];

    pub fn label(self) -> &'static str {
        match self {
            Pivot::Selection => "Pivot at the selection's centre",
            Pivot::Origin => "Pivot at the model's origin",
            Pivot::Floor => "Pivot on the floor under the selection",
        }
    }

    /// The pivot for a choice whose box runs from `lo` to `hi` (view axes).
    pub fn at(self, lo: V3, hi: V3) -> V3 {
        let mid = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.);
        match self {
            Pivot::Selection => mid,
            Pivot::Origin => [0.; 3],
            Pivot::Floor => [mid[0], lo[1], mid[2]],
        }
    }
}

/// A number typed while dragging, and the axis it is along.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typed {
    pub text: String,
    /// The view's axis, when one was typed (X, Y or Z).
    pub axis: Option<usize>,
}

impl Typed {
    /// Whether anything was typed: then X, Y and Z pick an axis instead of
    /// snapping, and letting the mouse go waits for Enter.
    pub fn is_active(&self) -> bool {
        !self.text.is_empty() || self.axis.is_some()
    }

    /// Takes a key; false when it is not one for typing. `started` says
    /// whether X, Y and Z count already (else only digits, `.` and `-`
    /// start typing).
    pub fn key(&mut self, key: &str) -> bool {
        match key {
            "x" | "y" | "z" if self.is_active() => {
                self.axis = Some(["x", "y", "z"].iter().position(|k| *k == key).unwrap_or(0));
            }
            "-" | "minus" => {
                if let Some(rest) = self.text.strip_prefix('-') {
                    self.text = rest.to_string();
                } else {
                    self.text.insert(0, '-');
                }
            }
            "." | "period" if !self.text.contains('.') => self.text.push('.'),
            "backspace" if self.is_active() => {
                if self.text.pop().is_none() {
                    self.axis = None;
                }
            }
            d if d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()) => self.text.push_str(d),
            _ => return false,
        }
        true
    }

    /// The number, when what is typed reads as one.
    pub fn value(&self) -> Option<f32> {
        let t = self.text.trim_end_matches('.');
        t.parse::<f32>().ok().filter(|v| v.is_finite())
    }

    /// As shown beside the pointer: `X 2.5`.
    pub fn shown(&self) -> String {
        let axis = self.axis.map_or("", |a| ["X ", "Y ", "Z "][a]);
        let text = if self.text.is_empty() { "…" } else { &self.text };
        format!("{axis}{text}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::modelling;
    use crate::studio::{After, Chosen, Ids, Kind, Studio};
    use bhippi_geom::soft::{Falloff, Soft, plan};

    #[test]
    fn axes_go_both_ways() {
        for a in [Axis::X, Axis::Y, Axis::Z] {
            assert_eq!(list_axis(view_axis(a)), a);
            let mut unit = [0.; 3];
            unit[view_axis(a)] = 1.;
            let m = modelling(unit);
            assert_eq!(m[a.index()].abs(), 1.);
        }
    }

    #[test]
    fn the_pivot_sits_where_asked() {
        let (lo, hi) = ([0., 1., 2.], [2., 3., 4.]);
        assert_eq!(Pivot::Selection.at(lo, hi), [1., 2., 3.]);
        assert_eq!(Pivot::Origin.at(lo, hi), [0.; 3]);
        assert_eq!(Pivot::Floor.at(lo, hi), [1., 1., 3.]);
    }

    #[test]
    fn typing_reads_like_blender() {
        let mut t = Typed::default();
        assert!(!t.key("x"), "X snaps until something is typed");
        for k in ["2", ".", "5"] {
            assert!(t.key(k));
        }
        assert!(t.key("z"));
        assert!(t.key("-"));
        assert_eq!((t.value(), t.axis), (Some(-2.5), Some(2)));
        assert_eq!(t.shown(), "Z -2.5");
        for _ in 0..4 {
            t.key("backspace");
        }
        assert!(t.text.is_empty() && t.axis.is_some());
        t.key("backspace");
        assert!(!t.is_active());
        assert!(!t.key("q"));
    }

    /// What is drawn during a soft drag is what the command then does,
    /// through a real asset: plan on the shown (Y up) mesh, command in the
    /// lists' axes.
    #[test]
    fn a_soft_drag_draws_what_its_command_does() {
        let d = std::env::temp_dir().join(format!("bhippi-moving-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let cases =
            [(None, Falloff::Smooth), (Some(0), Falloff::Linear), (Some(2), Falloff::Sphere)];
        for (i, (mirror, falloff)) in cases.into_iter().enumerate() {
            let s = Studio::open(&d, &format!("soft{i}")).unwrap();
            s.run(false, &["grid position=[0, 0, 0] size=4 columns=4 rows=4".into()]).unwrap();
            let model = s.model().unwrap().unwrap();
            let mesh = model.mesh();
            // Two points next to each other, off the mirror planes.
            let near = |x: f32, z: f32| {
                mesh.vertices()
                    .find(|v| {
                        let p = mesh.position(*v).unwrap();
                        (p[0] - x).abs() < 1e-4 && (p[2] - z).abs() < 1e-4
                    })
                    .unwrap()
            };
            let chosen = [near(1., 1.), near(1., 0.)];
            // The shown mesh's own axes are the view's.
            let soft = Soft {
                radius: 1.6,
                falloff,
                mirror: mirror.map(|k| [Axis::X, Axis::Y, Axis::Z][k]),
            };
            let p = plan(mesh, &chosen, &soft).unwrap();
            let by: V3 = [0.4, 0.7, -0.3];
            let to: Matrix = std::array::from_fn(|k| {
                let mut row = [0.; 4];
                (row[k], row[3]) = (1., by[k]);
                row
            });
            let shown = model.geometry.shape(&soft_drags(&p, to));
            let b = modelling(by);
            let ids: Vec<String> = chosen.iter().map(|v| v.0.to_string()).collect();
            let line = format!(
                "soft_move_points vertices=[{}] by=[{}, {}, {}] radius=1.6 falloff={} symmetry={}",
                ids.join(", "),
                b[0],
                b[1],
                b[2],
                falloff.name(),
                bhippi_geom::soft::symmetry_name(mirror.map(list_axis))
            );
            let points: Ids = chosen.iter().map(|v| v.0).collect();
            let c = Chosen::one(Kind::Vertex, points);
            s.model_edit(0, &[line], &c, After::Same).unwrap();
            let now = s.model().unwrap().unwrap();
            let mut moved = 0;
            for v in now.mesh().vertices() {
                let (want, got) = (now.mesh().position(v).unwrap(), shown.pos[v.index()]);
                assert!(
                    (0..3).all(|k| (want[k] - got[k]).abs() < 1e-4),
                    "{mirror:?} {v}: {want:?} {got:?}"
                );
                moved += usize::from(mesh.position(v) != Some(want));
            }
            assert!(moved > 2, "{mirror:?}: only {moved} moved");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
