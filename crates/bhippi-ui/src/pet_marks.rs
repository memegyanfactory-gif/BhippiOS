//! Things inside a view the pet may stand on (docs/pets-plan.md SP4): chat
//! messages, widget cards and the composer record where they were drawn,
//! by the view that drew them. The app turns them into ledges.
//!
//! Views may be cached (drawn once, then replayed without running this
//! code), so a mark stays valid until its group is drawn again: rows
//! (`row3`, `row4`…) drawn in a newer frame replace the older rows of the
//! same view, which is how rows scrolled out of sight drop out.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpui::{IntoElement, Styled, canvas};

/// A rect in physical pixels, relative to the window's client area:
/// `[x, y, w, h]`.
pub type Mark = [f32; 4];

thread_local! {
    static MARKS: RefCell<HashMap<(u64, String), (Mark, u64)>> = RefCell::new(HashMap::new());
    static FRAME: Cell<u64> = const { Cell::new(0) };
}

/// A new frame starts.
pub fn begin_frame() {
    FRAME.with(|f| f.set(f.get() + 1));
}

/// `row12` → `row`: marks drawn together share a group.
fn group(what: &str) -> &str {
    what.trim_end_matches(|c: char| c.is_ascii_digit())
}

/// The marks still valid (the newest drawing of each view's group), with
/// the stale ones forgotten.
fn valid() -> Vec<((u64, String), Mark)> {
    MARKS.with(|m| {
        let mut m = m.borrow_mut();
        let mut newest: HashMap<(u64, String), u64> = HashMap::new();
        for ((o, what), (_, f)) in m.iter() {
            let e = newest.entry((*o, group(what).to_string())).or_insert(*f);
            *e = (*e).max(*f);
        }
        m.retain(|(o, what), (_, f)| newest.get(&(*o, group(what).to_string())) == Some(f));
        m.iter().map(|(k, (rect, _))| (k.clone(), *rect)).collect()
    })
}

/// An invisible layer over its parent (which must be `relative()`) that
/// records where it is, as `what` of view `owner` (an entity id).
pub fn mark(owner: u64, what: impl Into<String>) -> impl IntoElement {
    let what = what.into();
    canvas(
        move |bounds, window, _| {
            let s = window.scale_factor();
            let rect = [
                f32::from(bounds.origin.x) * s,
                f32::from(bounds.origin.y) * s,
                f32::from(bounds.size.width) * s,
                f32::from(bounds.size.height) * s,
            ];
            let frame = FRAME.with(Cell::get);
            MARKS.with(|m| m.borrow_mut().insert((owner, what), (rect, frame)));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Every valid mark of every view (to notice a change after painting).
pub fn painted() -> Vec<(String, Mark)> {
    valid().into_iter().map(|((o, what), rect)| (format!("{o}:{what}"), rect)).collect()
}

/// What view `owner` marked, top to bottom.
pub fn marks(owner: u64) -> Vec<(String, Mark)> {
    let mut out: Vec<(String, Mark)> =
        valid().into_iter().filter(|((o, _), _)| *o == owner).map(|((_, w), r)| (w, r)).collect();
    out.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(owner: u64, what: &str, y: f32) {
        let frame = FRAME.with(Cell::get);
        MARKS.with(|m| m.borrow_mut().insert((owner, what.into()), ([0., y, 100., 20.], frame)));
    }

    #[test]
    fn a_group_drawn_again_replaces_its_old_marks_and_cached_ones_stay() {
        begin_frame();
        put(1, "row0", 10.);
        put(1, "row1", 40.);
        put(1, "composer", 90.);
        // Next frames: the view is cached (nothing drawn); all marks stay.
        begin_frame();
        begin_frame();
        assert_eq!(marks(1).len(), 3);
        // Scrolled: rows 1 and 2 are drawn; row 0 went out of sight. The
        // composer was not drawn again but is still there.
        begin_frame();
        put(1, "row1", 20.);
        put(1, "row2", 50.);
        let names: Vec<String> = marks(1).into_iter().map(|(w, _)| w).collect();
        assert_eq!(names, ["row1", "row2", "composer"]);
        assert!(marks(2).is_empty());
    }
}
