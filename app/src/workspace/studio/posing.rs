//! Posing with the mouse in the Model editor (engine plan G5.2), as in
//! Blender's pose mode: with the rig panel open a click on a bone chooses
//! it; dragging it turns it about the view's axis through its head (FK), or,
//! when it is part of a chain in IK, moves the chain's target in the plane
//! facing the view. The ring at an IK target can be dragged too. The pose is
//! shown live (bones and skin) and becomes one command when let go
//! (`pose_bone` or `ik_target`); Esc or the right button gives the drag up.

use std::borrow::Cow;

use bhippi_game::studio::geom::VertexId;
use bhippi_game::studio::geom::rig::Rig;
use bhippi_game::studio::geom::rig_pose::{self, Q, Setup};
use bhippi_game::studio::modelling;
use gpui::{AnyElement, Bounds, Pixels, Point};

use super::super::manip::{self, Lens, V2, V3};
use super::*;

/// Pixels from a bone or a ring that still take it.
const REACH: f32 = 7.;
/// Pixels the pointer moves before a press is a drag.
const SLOP: f32 = 3.;

/// A modelling point (Z up) as the view has it (Y up).
fn up([x, y, z]: V3) -> V3 {
    [x, z, -y]
}

fn to_segment(p: V2, a: V2, b: V2) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-9 {
        0.
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

#[derive(Clone, Copy)]
enum Grab {
    /// Turning a bone about the view's axis through its head.
    Turn { bone: usize, head: V2, axis: V3, world: Q, parent: Q },
    /// Moving an IK chain's target in the plane facing the view.
    Target { chain: usize, on: V3 },
}

pub(super) struct PoseDrag {
    lens: Lens,
    grab: Grab,
    from: V2,
    moved: bool,
    preview: Setup,
    /// What the drag amounts to, shown by the pointer.
    text: String,
    at: Point<Pixels>,
}

impl StudioView {
    /// The rig as shown: with the dragged pose while a bone is held.
    pub(super) fn shown_rig(&self) -> Option<Cow<'_, Rig>> {
        let rig = &self.model.as_ref()?.mesh().rig;
        Some(match &self.pose_drag {
            Some(d) => Cow::Owned(rig.with_setup(d.preview.clone())),
            None => Cow::Borrowed(rig),
        })
    }

    /// Whether the skin is bent by the pose: a bound skeleton or shape keys.
    pub(super) fn posable(rig: &Rig) -> bool {
        !rig.setup().shapes.is_empty() || (!rig.bones().is_empty())
    }

    /// The model's points bent by its pose and shape keys, Y up.
    pub(super) fn posed_shape(&self) -> Option<Arc<Shape>> {
        let model = self.model.as_ref()?;
        let rig = self.shown_rig()?;
        if self.paint || !Self::posable(&rig) {
            return None;
        }
        let posed = rig.posed();
        let drags: Vec<Deform> =
            self.settling.iter().flatten().chain(&self.live).cloned().collect();
        let base = model.geometry.placed(|v, p| up(rig.deform(&posed, VertexId(v), modelling(p))));
        if drags.is_empty() {
            return Some(base);
        }
        // A shape key being sculpted: the drags move the posed points.
        let mut out = (*base).clone();
        for d in &drags {
            for (i, &v) in d.vertices.iter().enumerate() {
                if let Some(p) = out.pos.get_mut(v as usize) {
                    *p = d.apply_at(i, *p);
                }
            }
        }
        Some(Arc::new(out))
    }

    fn view_lens(&self, view: usize) -> Option<Lens> {
        self.camera(view).map(|(c, rect)| super::stage::lens(&c, rect))
    }

    /// The bone or IK ring under the pointer.
    fn pose_hit(&self, lens: &Lens, at: V2) -> Option<Grab> {
        let rig = self.shown_rig()?;
        let bones = rig.bones();
        if bones.is_empty() {
            return None;
        }
        let setup = rig.setup();
        // Rings first: they sit on top.
        for (k, c) in setup.chains.iter().enumerate().filter(|(_, c)| c.ik) {
            let on = up(c.target);
            if let Some(p) = lens.project(on)
                && (p[0] - at[0]).hypot(p[1] - at[1]) <= REACH + 2.
            {
                return Some(Grab::Target { chain: k, on });
            }
        }
        let posed = rig.posed();
        let (mut best, mut near) = (None, REACH);
        for i in 0..bones.len() {
            let (Some(a), Some(b)) =
                (lens.project(up(posed.head[i])), lens.project(up(posed.tail(bones, i))))
            else {
                continue;
            };
            let d = to_segment(at, a, b);
            if d <= near {
                (best, near) = (Some((i, a)), d);
            }
        }
        let (i, head) = best?;
        // A bone in a chain that is in IK moves that chain's target.
        let chain = setup.chains.iter().position(|c| {
            c.ik && rig_pose::chain_bones(bones, c.tip, c.length).is_ok_and(|l| l.contains(&i))
        });
        if let Some(k) = chain {
            return Some(Grab::Target { chain: k, on: up(setup.chains[k].target) });
        }
        let parent = bones[i].parent.map_or(rig_pose::IDENTITY, |p| posed.rot[p]);
        Some(Grab::Turn {
            bone: i,
            head,
            axis: modelling(lens.forward),
            world: posed.rot[i],
            parent,
        })
    }

    /// A left press with the rig panel open: takes a bone or a ring.
    pub(super) fn pose_press(
        &mut self,
        view: usize,
        p: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.rig_open || self.paint || self.editing {
            return false;
        }
        let Some(lens) = self.view_lens(view) else { return false };
        let at = [f32::from(p.x), f32::from(p.y)];
        let Some(grab) = self.pose_hit(&lens, at) else { return false };
        let Some(model) = &self.model else { return false };
        let rig = &model.mesh().rig;
        let bone = match grab {
            Grab::Turn { bone, .. } => bone,
            Grab::Target { chain, .. } => rig.setup().chains[chain].tip,
        };
        if bone != self.bone_index {
            self.bone_index = bone;
            self.bone_name.update(cx, |input, cx| input.clear(cx));
            self.joint_start = None;
        }
        let preview = rig.setup().clone();
        self.pose_drag = Some(PoseDrag {
            lens,
            grab,
            from: at,
            moved: false,
            preview,
            text: String::new(),
            at: p,
        });
        self.remark(cx);
        cx.notify();
        true
    }

    /// The pointer moved while a bone or ring is held.
    pub(super) fn pose_move(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(bones) = self.model.as_ref().map(|m| m.mesh().rig.bones().to_vec()) else {
            return;
        };
        let Some(d) = &mut self.pose_drag else { return };
        let at = [f32::from(p.x), f32::from(p.y)];
        d.at = p;
        d.moved |= (at[0] - d.from[0]).hypot(at[1] - d.from[1]) > SLOP;
        if !d.moved {
            return;
        }
        match d.grab {
            Grab::Turn { bone, head, axis, world, parent } => {
                // The angle swept about the head on the screen (y down:
                // clockwise on screen is a turn about the view's forward).
                let a0 = (d.from[1] - head[1]).atan2(d.from[0] - head[0]);
                let a1 = (at[1] - head[1]).atan2(at[0] - head[0]);
                let turn = rig_pose::axis_angle(axis, a1 - a0);
                let now = rig_pose::mul(turn, world);
                d.preview.local.resize(bones.len(), rig_pose::IDENTITY);
                d.preview.local[bone] = rig_pose::mul(rig_pose::conj(parent), now);
                let deg = (a1 - a0).to_degrees();
                d.text = format!("Turn {:.1}°", (deg + 540.).rem_euclid(360.) - 180.);
            }
            Grab::Target { chain, on } => {
                let lens = d.lens;
                if let Some(hit) = manip::meet(lens.ray(at), on, lens.forward) {
                    let t = modelling(hit);
                    d.preview.chains[chain].target = t;
                    d.text = format!("Target {:.3}, {:.3}, {:.3} m", t[0], t[1], t[2]);
                }
            }
        }
        self.reshape();
        self.remark(cx);
        self.redraw_all(cx);
    }

    /// The drag's readout and where the pointer is.
    pub(super) fn pose_text(&self) -> Option<(String, Point<Pixels>)> {
        let d = self.pose_drag.as_ref().filter(|d| d.moved && !d.text.is_empty())?;
        Some((d.text.clone(), d.at))
    }

    /// Let go: the pose becomes one command.
    pub(super) fn pose_release(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.pose_drag.take() else { return };
        if !d.moved {
            // A click only chose the bone.
            self.reshape();
            self.remark(cx);
            return self.redraw_all(cx);
        }
        let tidy = |v: [f32; 3]| v.map(|c| (c * 1e4).round() / 1e4 + 0.);
        let line = match d.grab {
            Grab::Turn { bone, .. } => {
                let q = d.preview.local.get(bone).copied().unwrap_or(rig_pose::IDENTITY);
                format!("pose_bone index={bone} rotation={:?}", tidy(rig_pose::to_euler(q)))
            }
            Grab::Target { chain, .. } => {
                format!("ik_target index={chain} target={:?}", tidy(d.preview.chains[chain].target))
            }
        };
        self.reshape();
        self.remark(cx);
        self.run_pose_lines(vec![line], cx);
    }

    /// Esc or the right button: the pose goes back.
    pub(super) fn pose_cancel(&mut self, cx: &mut Context<Self>) -> bool {
        if self.pose_drag.take().is_none() {
            return false;
        }
        self.reshape();
        self.remark(cx);
        self.redraw_all(cx);
        true
    }

    /// Runs rig lines as one step that can be taken back.
    pub(super) fn run_pose_lines(&mut self, lines: Vec<String>, cx: &mut Context<Self>) {
        let chosen = self.chosen.clone();
        let before = self.facts.model_steps;
        let mode = self.mode;
        self.dial = None;
        self.job(
            move |s| s.model_edit(0, &lines, &chosen, After::Same),
            move |this, done, _| {
                let Some(chosen) = done else { return };
                let steps = this.facts.model_steps.saturating_sub(before);
                this.past.push(Past { steps, chosen, mode });
                this.future.clear();
            },
            cx,
        );
    }

    /// Rings at the IK targets of a view (chosen bone's chain in the accent).
    pub(super) fn pose_rings(
        &self,
        view: usize,
        rect: Bounds<Pixels>,
        origin: Point<Pixels>,
        theme: &Theme,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if !self.rig_open || self.paint {
            return out;
        }
        let (Some(lens), Some(rig)) = (self.view_lens(view), self.shown_rig()) else { return out };
        for c in rig.setup().chains.iter().filter(|c| c.ik) {
            let Some(p) = lens.project(up(c.target)) else { continue };
            let inside = p[0] >= f32::from(rect.origin.x)
                && p[1] >= f32::from(rect.origin.y)
                && p[0] <= f32::from(rect.origin.x + rect.size.width)
                && p[1] <= f32::from(rect.origin.y + rect.size.height);
            if !inside {
                continue;
            }
            let chosen = c.tip == self.bone_index;
            let colour = if chosen { theme.accent } else { theme.text };
            let r = 6.;
            out.push(
                div()
                    .absolute()
                    .left(px(p[0] - r) - origin.x)
                    .top(px(p[1] - r) - origin.y)
                    .size(px(2. * r))
                    .rounded_full()
                    .border_2()
                    .border_color(colour)
                    .child(
                        div()
                            .absolute()
                            .left(px(r - 1.5))
                            .top(px(r - 1.5))
                            .size(px(3.))
                            .rounded_full()
                            .bg(colour),
                    )
                    .into_any_element(),
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::to_segment;

    #[test]
    fn distance_to_a_bone_on_screen() {
        assert_eq!(to_segment([5., 3.], [0., 0.], [10., 0.]), 3.);
        assert_eq!(to_segment([-4., 3.], [0., 0.], [10., 0.]), 5.);
        assert_eq!(to_segment([1., 1.], [0., 0.], [0., 0.]), 2f32.sqrt());
    }
}
