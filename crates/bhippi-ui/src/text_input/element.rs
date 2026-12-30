//! The custom element that shapes, paints and hit-tests the input's text.

use std::ops::Range;

use gpui::{
    App, AvailableSpace, Bounds, ContentMask, Element, ElementId, ElementInputHandler, Entity,
    GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, PaintQuad, Pixels, Point,
    Size, Style, TextAlign, TextRun, TextStyle, UnderlineStyle, Window, WrappedLine, fill, point,
    px, relative, size,
};

use super::TextInput;
use crate::theme::Theme;

/// The text as last laid out, for hit-testing between frames.
pub(super) struct InputLayout {
    lines: Vec<WrappedLine>,
    /// Byte offset where each logical line starts.
    starts: Vec<usize>,
    pub line_height: Pixels,
    /// The visible viewport, in window coordinates.
    pub bounds: Bounds<Pixels>,
    pub scroll_top: Pixels,
    /// The lines are the placeholder, not the content.
    pub is_placeholder: bool,
    /// A masked input's real text: the lines show one bullet per character,
    /// so offsets are converted between the two.
    mask: Option<String>,
    /// Where the text ends and a typing suggestion begins, when the lines
    /// show one after the text.
    completion_at: Option<usize>,
}

/// What a masked input shows for each character.
pub(super) const BULLET: char = '•';

/// The display offset of `index` in a masked text.
fn masked_index(content: &str, index: usize) -> usize {
    let index = index.min(content.len());
    let chars = content.char_indices().take_while(|(i, _)| *i < index).count();
    chars * BULLET.len_utf8()
}

/// The content offset of a display offset in a masked text.
fn unmasked_index(content: &str, display: usize) -> usize {
    let chars = display.div_ceil(BULLET.len_utf8());
    content.char_indices().nth(chars).map_or(content.len(), |(i, _)| i)
}

impl InputLayout {
    fn new(
        lines: Vec<WrappedLine>,
        line_height: Pixels,
        is_placeholder: bool,
        mask: Option<String>,
    ) -> Self {
        let mut starts = Vec::with_capacity(lines.len());
        let mut start = 0;
        for line in &lines {
            starts.push(start);
            start += line.len() + 1;
        }
        Self {
            lines,
            starts,
            line_height,
            bounds: Bounds::default(),
            scroll_top: px(0.),
            is_placeholder,
            mask,
            completion_at: None,
        }
    }

    /// Whether a window position is on the typing suggestion.
    pub fn hits_completion(&self, position: Point<Pixels>) -> bool {
        let Some(at) = self.completion_at else { return false };
        if !self.bounds.contains(&position) {
            return false;
        }
        let local = position - self.content_origin();
        let start = self.position_for_index(at);
        // On the suggestion's first row, only right of where it starts.
        let after_start = local.y >= start.y + self.line_height || local.x >= start.x;
        local.y >= start.y && after_start && self.display_index_for_position(local) >= at
    }

    fn rows(line: &WrappedLine) -> usize {
        line.wrap_boundaries().len() + 1
    }

    pub fn row_count(&self) -> usize {
        self.lines.iter().map(Self::rows).sum::<usize>().max(1)
    }

    pub fn content_height(&self) -> Pixels {
        self.line_height * self.row_count() as f32
    }

    /// Window position of the content's top-left corner, after scrolling.
    pub fn content_origin(&self) -> Point<Pixels> {
        self.bounds.origin - point(px(0.), self.scroll_top)
    }

    /// Position of `index`, relative to the content's top-left corner.
    pub fn position_for_index(&self, index: usize) -> Point<Pixels> {
        let index = match &self.mask {
            Some(content) => masked_index(content, index),
            None => index,
        };
        let mut y = px(0.);
        for (line, start) in self.lines.iter().zip(&self.starts) {
            let end = start + line.len();
            if index <= end {
                let local = index.saturating_sub(*start);
                let position = line
                    .position_for_index(local, self.line_height)
                    .unwrap_or_else(|| point(px(0.), px(0.)));
                return point(position.x, y + position.y);
            }
            y += self.line_height * Self::rows(line) as f32;
        }
        // Past the end: the end of the last line.
        match (self.lines.last(), self.starts.last()) {
            (Some(line), Some(_)) => {
                let y = y - self.line_height * Self::rows(line) as f32;
                let position = line
                    .position_for_index(line.len(), self.line_height)
                    .unwrap_or_else(|| point(px(0.), px(0.)));
                point(position.x, y + position.y)
            }
            _ => point(px(0.), px(0.)),
        }
    }

    /// The byte index nearest `position`, relative to the content's top-left corner.
    pub fn index_for_position(&self, position: Point<Pixels>) -> usize {
        if self.is_placeholder {
            return 0;
        }
        let index = self.display_index_for_position(position);
        // The suggestion is not text yet: the caret stops before it.
        let index = self.completion_at.map_or(index, |at| index.min(at));
        match &self.mask {
            Some(content) => unmasked_index(content, index),
            None => index,
        }
    }

    fn display_index_for_position(&self, position: Point<Pixels>) -> usize {
        let mut y = px(0.);
        let last = self.lines.len().saturating_sub(1);
        for (ix, (line, start)) in self.lines.iter().zip(&self.starts).enumerate() {
            let height = self.line_height * Self::rows(line) as f32;
            if position.y < y + height || ix == last {
                let local_y = (position.y - y).max(px(0.)).min(height - px(1.));
                let local = point(position.x.max(px(0.)), local_y);
                let index = match line.closest_index_for_position(local, self.line_height) {
                    Ok(index) | Err(index) => index,
                };
                return start + index.min(line.len());
            }
            y += height;
        }
        0
    }

    /// Window bounds of `range` on its first row (for IME candidate windows).
    pub fn bounds_for_range(&self, range: Range<usize>) -> Bounds<Pixels> {
        let origin = self.content_origin();
        let start = self.position_for_index(range.start);
        let end = self.position_for_index(range.end);
        let right = if end.y == start.y { end.x } else { start.x + px(1.) };
        Bounds::from_corners(
            origin + start,
            origin + point(right.max(start.x + px(1.)), start.y + self.line_height),
        )
    }

    /// Selection highlight rectangles in window coordinates.
    fn selection_quads(&self, range: &Range<usize>, color: Hsla) -> Vec<PaintQuad> {
        if range.is_empty() || self.is_placeholder {
            return Vec::new();
        }
        let origin = self.content_origin();
        let width = self.bounds.size.width;
        let line_height = self.line_height;
        let start = self.position_for_index(range.start);
        let end = self.position_for_index(range.end);
        let rect = |left: Pixels, top: Pixels, right: Pixels, bottom: Pixels| {
            fill(
                Bounds::from_corners(origin + point(left, top), origin + point(right, bottom)),
                color,
            )
        };
        if start.y == end.y {
            return vec![rect(start.x, start.y, end.x, start.y + line_height)];
        }
        let mut quads = vec![rect(start.x, start.y, width, start.y + line_height)];
        if end.y > start.y + line_height {
            quads.push(rect(px(0.), start.y + line_height, width, end.y));
        }
        quads.push(rect(px(0.), end.y, end.x.max(px(4.)), end.y + line_height));
        quads
    }
}

pub(super) struct TextElement {
    input: Entity<TextInput>,
    text_color: Hsla,
    placeholder_color: Hsla,
    /// Words being dictated.
    ghost_color: Hsla,
    selection_color: Hsla,
    cursor_color: Hsla,
    /// The wavy line under misspelt words.
    misspelt_color: Hsla,
}

impl TextElement {
    pub fn new(
        input: Entity<TextInput>,
        theme: &Theme,
        disabled: bool,
        ink: Option<gpui::Rgba>,
    ) -> Self {
        let ink = ink.unwrap_or(theme.text);
        Self {
            input,
            text_color: if disabled { theme.text_faint.into() } else { ink.into() },
            placeholder_color: theme.text_faint.into(),
            ghost_color: theme.text_muted.into(),
            selection_color: theme.selection.into(),
            cursor_color: theme.accent.into(),
            misspelt_color: theme.danger.into(),
        }
    }

    /// The display text and its style runs (the placeholder when empty),
    /// and the real text when the input is masked.
    fn display(
        &self,
        style: &TextStyle,
        cx: &App,
    ) -> (String, Vec<TextRun>, bool, Option<String>, Option<usize>) {
        let input = self.input.read(cx);
        let is_placeholder = input.content.is_empty();
        let masked = input.masked && !is_placeholder;
        let (text, color) = if is_placeholder {
            (input.placeholder.to_string(), self.placeholder_color)
        } else if masked {
            (BULLET.to_string().repeat(input.content.chars().count()), self.text_color)
        } else {
            (input.content.clone(), self.text_color)
        };
        let mask = masked.then(|| input.content.clone());
        let base = TextRun { color, ..style.to_run(text.len()) };
        let runs = match input.marked_range.as_ref().filter(|_| !is_placeholder && !masked) {
            Some(marked) if marked.end <= text.len() => [
                TextRun { len: marked.start, ..base.clone() },
                TextRun {
                    len: marked.end - marked.start,
                    underline: Some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..base.clone()
                },
                TextRun { len: text.len() - marked.end, ..base },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect(),
            // Dictated words not yet final: italic and muted.
            _ => match input.ghost.as_ref().filter(|_| !is_placeholder && !masked) {
                Some(ghost) if ghost.end <= text.len() => {
                    let mut italic = base.font.clone();
                    italic.style = gpui::FontStyle::Italic;
                    [
                        TextRun { len: ghost.start, ..base.clone() },
                        TextRun {
                            len: ghost.end - ghost.start,
                            font: italic,
                            color: self.ghost_color,
                            ..base.clone()
                        },
                        TextRun { len: text.len() - ghost.end, ..base },
                    ]
                    .into_iter()
                    .filter(|run| run.len > 0)
                    .collect()
                }
                // Misspelt words: a red wavy line.
                _ if !is_placeholder && !masked => {
                    let mut runs = Vec::new();
                    let mut at = 0;
                    for m in input.shown_mistakes() {
                        if m.range.start < at || m.range.end > text.len() {
                            continue;
                        }
                        if m.range.start > at {
                            runs.push(TextRun { len: m.range.start - at, ..base.clone() });
                        }
                        runs.push(TextRun {
                            len: m.range.end - m.range.start,
                            underline: Some(UnderlineStyle {
                                color: Some(self.misspelt_color),
                                thickness: px(1.),
                                wavy: true,
                            }),
                            ..base.clone()
                        });
                        at = m.range.end;
                    }
                    if at < text.len() || runs.is_empty() {
                        runs.push(TextRun { len: text.len() - at, ..base });
                    }
                    runs
                }
                _ => vec![base],
            },
        };
        // A typing suggestion: faded, after the text.
        let mut text = text;
        let mut runs: Vec<TextRun> = runs;
        let mut completion_at = None;
        if let Some(completion) = input.visible_completion() {
            completion_at = Some(text.len());
            let mut run = style.to_run(completion.len());
            run.color = self.placeholder_color;
            runs.push(run);
            text.push_str(completion);
        }
        (text, runs, is_placeholder, mask, completion_at)
    }

    /// `style` is the one the text is painted in. While sizes are worked out
    /// the window no longer knows it.
    fn shape(
        &self,
        width: Option<Pixels>,
        style: &TextStyle,
        window: &mut Window,
        cx: &App,
    ) -> InputLayout {
        let (mut text, mut runs, is_placeholder, mask, completion_at) = self.display(style, cx);
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = style.line_height_in_pixels(window.rem_size());
        // A hint never wraps: a narrow field shows a shorter one.
        if let Some(width) = width.filter(|_| is_placeholder && completion_at.is_none())
            && let Some(run) = runs.first().cloned()
            && !text.contains('\n')
        {
            let system = window.text_system();
            let shown = fit_hint(&text, |hint| {
                let run = TextRun { len: hint.len(), ..run.clone() };
                system.layout_line(hint, font_size, &[run], None).width <= width
            });
            if shown != text {
                runs = vec![TextRun { len: shown.len(), ..run }];
                text = shown;
            }
        }
        let lines = window
            .text_system()
            .shape_text(text.into(), font_size, &runs, width, None)
            .map(|lines| lines.into_iter().collect())
            .unwrap_or_default();
        let mut layout = InputLayout::new(lines, line_height, is_placeholder, mask);
        layout.completion_at = completion_at;
        layout
    }
}

/// The longest form of a hint that `fits` on one line: whole, else without
/// its parts after a " · ", else cut after a word with "…".
fn fit_hint(hint: &str, fits: impl Fn(&str) -> bool) -> String {
    let mut short = hint;
    loop {
        if short.is_empty() || fits(short) {
            return short.to_string();
        }
        match short.rfind(" · ") {
            Some(at) => short = &short[..at],
            None => break,
        }
    }
    while let Some(at) = short.rfind(' ') {
        short = short[..at].trim_end_matches([' ', ',', ':', ';']);
        let cut = format!("{short}…");
        if fits(&cut) {
            return cut;
        }
    }
    hint.split(' ').next().unwrap_or_default().to_string()
}

pub(super) struct PrepaintState {
    layout: InputLayout,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let text_style = window.text_style();
        let element = Self {
            input: self.input.clone(),
            text_color: self.text_color,
            placeholder_color: self.placeholder_color,
            ghost_color: self.ghost_color,
            selection_color: self.selection_color,
            cursor_color: self.cursor_color,
            misspelt_color: self.misspelt_color,
        };
        let layout_id =
            window.request_measured_layout(style, move |known, available, window, cx| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                });
                let layout = element.shape(width, &text_style, window, cx);
                let max_lines = element.input.read(cx).max_lines;
                let rows = layout.row_count().clamp(1, max_lines);
                size(width.unwrap_or_default(), layout.line_height * rows as f32)
            });
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let mut layout = self.shape(Some(bounds.size.width), &style, window, cx);
        layout.bounds = bounds;

        let input = self.input.read(cx);
        let cursor = input.cursor_offset();
        let selected = input.selected_range.clone();
        let line_height = layout.line_height;
        let max_scroll = (layout.content_height() - bounds.size.height).max(px(0.));
        let mut scroll_top = input.scroll_top;
        if input.scroll_to_cursor {
            let cursor_y = layout.position_for_index(cursor).y;
            if cursor_y < scroll_top {
                scroll_top = cursor_y;
            } else if cursor_y + line_height > scroll_top + bounds.size.height {
                scroll_top = cursor_y + line_height - bounds.size.height;
            }
        }
        scroll_top = scroll_top.max(px(0.)).min(max_scroll);
        layout.scroll_top = scroll_top;
        self.input.update(cx, |input, _| {
            input.scroll_top = scroll_top;
            input.scroll_to_cursor = false;
        });

        let selections = layout.selection_quads(&selected, self.selection_color);
        let cursor = selected.is_empty().then(|| {
            let position = layout.content_origin() + layout.position_for_index(cursor);
            fill(
                Bounds::new(position, Size { width: px(1.5), height: line_height }),
                self.cursor_color,
            )
        });
        PrepaintState { layout, selections, cursor }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, disabled, caret) = {
            let input = self.input.read(cx);
            (input.focus_handle.clone(), input.disabled, input.caret_visible())
        };
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

        let layout = &prepaint.layout;
        let origin = layout.content_origin();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for quad in prepaint.selections.drain(..) {
                window.paint_quad(quad);
            }
            let mut y = origin.y;
            for line in &layout.lines {
                line.paint(
                    point(origin.x, y),
                    layout.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .ok();
                y += layout.line_height * InputLayout::rows(line) as f32;
            }
            if focus_handle.is_focused(window)
                && !disabled
                && caret
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });

        self.input.update(cx, |input, cx| input.follow_mouse(window, cx));

        let line_height = layout.line_height;
        let layout = std::mem::replace(
            &mut prepaint.layout,
            InputLayout::new(Vec::new(), line_height, true, None),
        );
        self.input.update(cx, |input, cx| {
            let rows = |l: &Option<InputLayout>| {
                l.as_ref().filter(|l| !l.is_placeholder).map_or(1, InputLayout::row_count)
            };
            let before = rows(&input.last_layout);
            input.last_layout = Some(layout);
            // A soft wrap added or removed a row: views that lay out around
            // the box (the home screen's chips) redraw with the new height.
            if rows(&input.last_layout) != before {
                cx.notify();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hint_stays_on_one_line() {
        let hint = "Message the agent while it works · Alt+Enter to queue";
        let shown = |room: usize| fit_hint(hint, |text| text.chars().count() <= room);
        assert_eq!(shown(60), hint);
        assert_eq!(shown(40), "Message the agent while it works");
        assert_eq!(shown(31), "Message the agent while it…");
        assert_eq!(shown(18), "Message the agent…");
        assert_eq!(shown(3), "Message", "one word is clipped, never empty");
        let after = "This agent reads messages after its turn: Enter queues · Tab to steer";
        let shown = |room: usize| fit_hint(after, |text| text.chars().count() <= room);
        assert_eq!(shown(45), "This agent reads messages after its turn…");
        assert_eq!(fit_hint("", |_| false), "");
    }

    #[test]
    fn masked_offsets_map_both_ways() {
        let content = "aé€b";
        // Display: four bullets of three bytes each.
        assert_eq!(masked_index(content, 0), 0);
        assert_eq!(masked_index(content, 1), 3);
        assert_eq!(masked_index(content, 3), 6);
        assert_eq!(masked_index(content, content.len()), 12);
        assert_eq!(unmasked_index(content, 0), 0);
        assert_eq!(unmasked_index(content, 3), 1);
        assert_eq!(unmasked_index(content, 6), 3);
        assert_eq!(unmasked_index(content, 12), content.len());
        for (i, _) in content.char_indices() {
            assert_eq!(unmasked_index(content, masked_index(content, i)), i);
        }
    }
}
