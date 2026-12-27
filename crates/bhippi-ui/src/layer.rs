//! Popovers drawn over everything else. gpui's own `deferred` aborts the
//! app when one is drawn inside another ("cannot call defer_draw during
//! deferred drawing"); [`layer`] draws the inner one in place instead. Use
//! it for every popover: a test keeps `deferred` out of the code.

use std::cell::Cell;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

thread_local! {
    /// A layer's content is being placed right now.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

/// Draws `child` after all of its ancestors, over them.
pub fn layer(child: impl IntoElement) -> Layer {
    let content = Content(child.into_any_element()).into_any_element();
    Layer { child: Some(content), priority: 0 }
}

pub struct Layer {
    child: Option<AnyElement>,
    priority: usize,
}

impl Layer {
    /// Higher ones lie on top.
    pub fn with_priority(mut self, priority: usize) -> Self {
        self.priority = priority;
        self
    }
}

impl IntoElement for Layer {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Layer {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        match self.child.as_mut() {
            Some(child) => (child.request_layout(window, cx), ()),
            None => (window.request_layout(gpui::Style::default(), [], cx), ()),
        }
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if INSIDE.get() {
            if let Some(child) = self.child.as_mut() {
                child.prepaint(window, cx);
            }
        } else if let Some(child) = self.child.take() {
            let offset = window.element_offset();
            window.defer_draw(child, offset, self.priority);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Still here: it was placed inside another layer.
        if let Some(child) = self.child.as_mut() {
            child.paint(window, cx);
        }
    }
}

/// What a layer holds; says so while it is being placed.
struct Content(AnyElement);

impl IntoElement for Content {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Content {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let before = INSIDE.replace(true);
        self.0.prepaint(window, cx);
        INSIDE.set(before);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    /// gpui's `deferred` aborts the app when nested; [`super::layer`] is
    /// what popovers use.
    #[test]
    fn no_popover_uses_gpui_deferred() {
        fn look(dir: &std::path::Path, bad: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    look(&path, bad);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("layer.rs")
                {
                    let text = std::fs::read_to_string(&path).unwrap();
                    let calls = |l: &&str| l.contains("deferred(") && !l.contains("fn ");
                    bad.extend(text.lines().filter(calls).map(|l| format!("{path:?}: {l}")));
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut bad = Vec::new();
        look(&root.join("src"), &mut bad);
        look(&root.join("../../app/src"), &mut bad);
        look(&root.join("../bhippi-editor/src"), &mut bad);
        look(&root.join("../bhippi-video-ui/src"), &mut bad);
        assert!(bad.is_empty(), "use bhippi_ui::layer instead: {bad:#?}");
    }
}
