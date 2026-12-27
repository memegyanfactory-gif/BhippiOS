//! What looks different in a narrow pane than in a wide one.

use gpui::{
    AnyElement, App, AvailableSpace, Canvas, IntoElement, Pixels, Size, Window, canvas, size,
};

/// Built when it is known how much room there is, so that it is right in the
/// first frame already.
pub(crate) fn in_room<E: IntoElement>(
    build: impl FnOnce(Size<Pixels>, &mut Window, &mut App) -> E + 'static,
) -> Canvas<AnyElement> {
    canvas(
        move |b, window, cx| {
            let mut all = build(b.size, window, cx).into_any_element();
            let [w, h] = [b.size.width, b.size.height].map(AvailableSpace::Definite);
            all.prepaint_as_root(b.origin, size(w, h), window, cx);
            all
        },
        |_, mut all, window, cx| all.paint(window, cx),
    )
}
