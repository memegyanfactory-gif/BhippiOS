//! A turn's steps the way Claude's app shows them: one muted activity line
//! per run of tool calls and thinking ("Ran 3 commands, read 2 files,
//! edited hook.rs +12 −3 ›"), which opens into one row per step (an icon
//! and a short label: Read `src/hook.rs`, Edit `hook.rs` +12 −3, the
//! command's description), and each row opens into its input and output,
//! cut to a few lines with "Show more".
//!
//! While the newest group runs, the live line under the transcript says
//! what it is doing (its spinner, step and clock animate there, outside
//! the cached transcript), and the group's own line stays hidden until the
//! group finishes or the user opens it.

use gpui::{
    AnyElement, Div, FontWeight, HighlightStyle, Hsla, SharedString, Stateful, StyledText, TextRun,
    div, font, prelude::*, px, relative,
};

use super::{ChatView, chevron, step_icon};
use crate::activity::{self, Span, ToolGroup};
use crate::code_text::code_text;
use crate::icons::{Icon, icon};
use crate::kit::Ellipsis as _;
use crate::markdown::{MarkdownStyle, render_markdown};
use crate::steps::{self, DetailLine, StepLabel};
use crate::theme::{FONT_UI, ICON_SM, RADIUS, RADIUS_SM, TEXT_CAPS, TEXT_META, Theme, mono_font};
use crate::transcript::{ThinkingBlock, ToolCall, ToolState, TranscriptItem};

/// Lines of a step's input or output shown before "Show more".
pub const DETAIL_LINES: usize = 12;
/// Lines shown after "Show more"; longer outputs say how many are left.
pub const DETAIL_MAX_LINES: usize = 400;
/// Height of the activity line and of each step row.
pub const STEP_ROW_H: f32 = 28.;

/// A step that is drawn (task-list updates are shown by the task card).
fn visible_step(item: &TranscriptItem) -> bool {
    match item {
        TranscriptItem::Tool(tool) => !steps::is_task_list_update(tool),
        TranscriptItem::Thinking(_) => true,
        _ => false,
    }
}

/// The key that opens the step group starting at `start`.
pub(super) fn group_key(items: &[TranscriptItem], start: usize) -> Option<String> {
    match items.get(start) {
        Some(TranscriptItem::Approval(a)) if activity::is_step(&items[start]) => {
            Some(format!("group:approval:{}", a.approval_id))
        }
        Some(TranscriptItem::Tool(tool)) => Some(format!("group:{}", tool.tool_call_id)),
        Some(TranscriptItem::Thinking(block)) => Some(format!("group:think:{}", block.message_id)),
        _ => None,
    }
}

impl ChatView {
    /// Whether the step group draws anything (it is not only task-list updates).
    pub(super) fn group_visible(&self, group: ToolGroup) -> bool {
        self.transcript.items()[group.start..group.end].iter().any(visible_step)
    }

    /// The group is still at work: its newest step is a running tool call,
    /// or thinking that has not ended, while the turn runs.
    pub(super) fn group_running(&self, group: ToolGroup) -> bool {
        use bhippi_protocol::ChatStatus;
        if !matches!(self.transcript.status(), ChatStatus::Running | ChatStatus::Waiting) {
            return false;
        }
        let items = self.transcript.items();
        match items[group.start..group.end].iter().rev().find(|item| visible_step(item)) {
            Some(TranscriptItem::Tool(tool)) => tool.state == ToolState::Running,
            Some(TranscriptItem::Thinking(block)) => {
                group.end == items.len()
                    && self.thinking_times.get(&block.message_id).is_some_and(|(_, t)| t.is_none())
            }
            _ => false,
        }
    }

    /// The agent's summary of the finished turn, when `group` is that
    /// turn's last run of steps (no steps follow it in the turn).
    fn closing_note(&self, group: ToolGroup) -> Option<crate::transcript::TurnNote> {
        let span = &self.spans[self.span_at(group.start)?];
        if !span.finished {
            return None;
        }
        let items = self.transcript.items();
        if items[group.end..span.end].iter().any(visible_step) {
            return None;
        }
        self.transcript.turn_note(&span.message_id).cloned()
    }

    /// Seconds a thinking block took, when it was seen live.
    fn thought_secs(&self, block: &ThinkingBlock) -> Option<u64> {
        self.thinking_times
            .get(&block.message_id)
            .and_then(|(_, took)| *took)
            .map(|took| took.as_secs().max(1))
    }

    /// The activity line of the step group at `group` and, when open, its
    /// steps. `None` draws nothing (the live line below already says it).
    pub(super) fn render_step_group(
        &self,
        group: ToolGroup,
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Option<AnyElement> {
        let items = self.transcript.items();
        let key = group_key(items, group.start)?;
        let open = self.expanded.contains(&key);
        let running = self.group_running(group);
        // The live line under the transcript says what runs now; this line
        // then only sums up the steps already done (or is not drawn).
        let live_below = running && !open && self.status_line.read(cx).is_shown();
        let steps: Vec<&TranscriptItem> =
            items[group.start..group.end].iter().filter(|item| visible_step(item)).collect();
        if steps.is_empty() {
            return None;
        }
        let tools: Vec<&ToolCall> = steps
            .iter()
            .filter_map(|item| match item {
                TranscriptItem::Tool(tool) => Some(tool),
                _ => None,
            })
            .collect();
        let thinking: Vec<&ThinkingBlock> = steps
            .iter()
            .filter_map(|item| match item {
                TranscriptItem::Thinking(block) => Some(block),
                _ => None,
            })
            .collect();

        let done: Vec<&ToolCall> =
            tools.iter().copied().filter(|t| t.state != ToolState::Running).collect();
        let generation = self.generation_cards(group.start, &tools, theme, cx);
        if live_below && done.is_empty() {
            return generation.map(IntoElement::into_any_element);
        }
        let running = running && !live_below;
        // The line's words.
        let text: AnyElement = if live_below {
            summary_text(&activity::summarize(done.iter().copied()), theme).into_any_element()
        } else if running {
            let words = match steps.last() {
                Some(TranscriptItem::Tool(tool)) => steps::running_text(tool),
                _ => "Thinking…".to_string(),
            };
            div().child(words).into_any_element()
        } else if tools.is_empty() {
            let secs: Option<u64> =
                thinking.iter().map(|b| self.thought_secs(b)).sum::<Option<u64>>();
            match secs {
                Some(s) => format!("Thought for {}", super::elapsed_label(s)),
                None => "Thought".to_string(),
            }
            .into_any_element()
        } else if let Some(note) = self.closing_note(group) {
            // The turn's last steps: the agent's own summary of the turn.
            div()
                .flex()
                .gap(px(6.))
                .child(note.detail.clone())
                .children(
                    note.needs_action
                        .clone()
                        .map(|needs| div().text_color(theme.warn).child(format!("\u{b7} {needs}"))),
                )
                .into_any_element()
        } else {
            let summary = activity::summarize(tools.iter().copied());
            summary_text(&summary, theme).into_any_element()
        };

        let start = group.start;
        let toggle_key = key.clone();
        // The images its steps read or made, as small thumbnails.
        let thumbs = self.group_thumbs(&key, &done, theme, cx);
        let header = activity_line(&key, text, running, open, thumbs, theme)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&toggle_key, start, cx)));

        let mut column = div().flex().flex_col().w_full().child(header);
        if open {
            let mono = mono_font(cx);
            let rows: Vec<AnyElement> = steps
                .iter()
                .map(|item| match item {
                    TranscriptItem::Tool(tool) => self.tool_step(tool, start, theme, &mono, cx),
                    TranscriptItem::Thinking(block) => self.thinking_step(block, start, theme, cx),
                    _ => div().into_any_element(),
                })
                .collect();
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .mt(px(2.))
                    .ml(px(7.))
                    .pl(px(12.))
                    .border_l_1()
                    .border_color(theme.border)
                    .children(rows),
            );
        }
        Some(column.children(generation).into_any_element())
    }

    /// One tool call: icon, label, line counts, state, and when opened its
    /// input and output.
    fn tool_step(
        &self,
        tool: &ToolCall,
        group_start: usize,
        theme: &Theme,
        mono: &gpui::Font,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let key = format!("tool:{}", tool.tool_call_id);
        let open = self.expanded.contains(&key);
        let label = steps::step_label(tool);
        // An edit opens its file in the side view (several files: their
        // cards); its text is never drawn here. A failed edit opens its error.
        let reported = self.transcript.file_changes(&tool.tool_call_id);
        let files = crate::file_cards::tool_files(tool, reported);
        // A video is edited with commands, and these can be read here.
        let edit = (tool.kind == bhippi_protocol::ToolKind::Edit || !files.is_empty())
            && !crate::videos::is_step(tool);
        if edit && (files.len() == 1 || tool.state != ToolState::Failed && files.is_empty()) {
            return self.edit_step(tool, &label, files.into_iter().next(), theme, mono, cx);
        }
        let id = SharedString::from(format!("step-{}", tool.tool_call_id));
        let hover = theme.bg_hover;
        let state: Option<AnyElement> = match tool.state {
            ToolState::Running => Some(
                icon(Icon::Loader)
                    .size(px(ICON_SM))
                    .text_color(theme.text_faint)
                    .into_any_element(),
            ),
            ToolState::Failed => Some(
                div()
                    .flex_none()
                    .text_size(px(TEXT_META))
                    .text_color(theme.danger)
                    .child("Failed")
                    .into_any_element(),
            ),
            ToolState::Ok => None,
        };
        let row = div()
            .id(id.clone())
            .group(id.clone())
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .h(px(STEP_ROW_H))
            .px(px(6.))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(icon(step_icon(tool)).flex_none().size(px(ICON_SM)).text_color(theme.text_faint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(13.))
                    .child(label_text(&label, theme, mono)),
            )
            .children(label.counts.map(|counts| line_counts(counts, theme)))
            .children(label.found.as_ref().map(|found| what_was_found(found, theme)))
            .children(self.step_thumbs(tool, theme, cx))
            .children(state)
            .child(hover_chevron(open, id, theme))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, group_start, cx)));
        let mut column = div().flex().flex_col().w_full().child(row);
        if open && files.len() > 1 {
            let id = format!("step-{}", tool.tool_call_id);
            column = column.child(
                div()
                    .ml(px(28.))
                    .mt(px(2.))
                    .mb(px(6.))
                    .child(self.file_cards(&id, &files, theme, cx)),
            );
        } else if open {
            column = column.child(self.tool_detail(tool, group_start, theme, mono, cx));
        }
        column.into_any_element()
    }

    /// An edit of one file: a click shows the file (its changes) in the
    /// side view. While it runs, or with no file known, it is a plain row.
    fn edit_step(
        &self,
        tool: &ToolCall,
        label: &StepLabel,
        file: Option<crate::file_cards::FileCard>,
        theme: &Theme,
        mono: &gpui::Font,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let id = SharedString::from(format!("step-{}", tool.tool_call_id));
        let hover = theme.bg_hover;
        let faint = theme.text_faint;
        let running = tool.state == ToolState::Running;
        div()
            .id(id.clone())
            .group(id.clone())
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .h(px(STEP_ROW_H))
            .px(px(6.))
            .rounded(px(RADIUS_SM))
            .child(icon(step_icon(tool)).flex_none().size(px(ICON_SM)).text_color(theme.text_faint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(13.))
                    .child(label_text(label, theme, mono)),
            )
            .children(label.counts.map(|counts| line_counts(counts, theme)))
            .children(self.step_thumbs(tool, theme, cx))
            .when(running, |row| {
                row.child(
                    icon(Icon::Loader).flex_none().size(px(ICON_SM)).text_color(theme.text_faint),
                )
            })
            .when_some(file, |row, file| {
                row.cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .tooltip(crate::kit::tooltip(format!("Open {}", file.name())))
                    .child(
                        icon(Icon::ArrowRight)
                            .flex_none()
                            .size(px(ICON_SM))
                            .text_color(gpui::Rgba { a: 0., ..faint })
                            .group_hover(id, move |s| s.text_color(faint)),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(super::ChatViewEvent::OpenFile(file.clone()));
                    }))
            })
            .into_any_element()
    }

    /// The opened tool call: its command, changed lines or arguments, then
    /// its output, each cut to [`DETAIL_LINES`] until "Show more".
    fn tool_detail(
        &self,
        tool: &ToolCall,
        group_start: usize,
        theme: &Theme,
        mono: &gpui::Font,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let more_key = format!("more:{}", tool.tool_call_id);
        let more = self.expanded.contains(&more_key);
        let limit = if more { DETAIL_MAX_LINES } else { DETAIL_LINES };
        let mut hidden = 0;
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .mt(px(2.))
            .mb(px(6.))
            .ml(px(28.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.code_border)
            .bg(theme.code_bg)
            .overflow_hidden();
        // An edit's text belongs in the side view, not here.
        if let Some((label, lines)) = steps::shown_input(tool) {
            let (shown, rest) = steps::clip(&lines, limit);
            hidden += rest;
            body = body.child(caps(label, theme)).child(detail_lines(shown, theme, mono));
        }
        let output = steps::output_lines(&tool.output);
        body = body.child(caps("Output", theme));
        if output.is_empty() {
            body = body.child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(
                if tool.state == ToolState::Running {
                    "Waiting for output…"
                } else {
                    "No output"
                },
            ));
        } else {
            let (shown, rest) = steps::clip(&output, limit);
            hidden += rest;
            body = body.child(detail_lines(shown, theme, mono));
        }
        if hidden > 0 || more {
            let text = if more && hidden == 0 {
                "Show less".to_string()
            } else if more {
                format!("{hidden} more lines not shown · Show less")
            } else {
                format!("Show {hidden} more lines")
            };
            let link = theme.text_muted;
            let hover = theme.text;
            body = body.child(
                div().flex().child(
                    div()
                        .id(SharedString::from(format!("more-{}", tool.tool_call_id)))
                        .text_size(px(TEXT_META))
                        .text_color(link)
                        .cursor_pointer()
                        .hover(move |s| s.text_color(hover))
                        .child(text)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle(&more_key, group_start, cx)
                        })),
                ),
            );
        }
        body
    }

    /// "Thought for 3s": opens into the thinking text.
    fn thinking_step(
        &self,
        block: &ThinkingBlock,
        group_start: usize,
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let key = format!("thinking:{}", block.message_id);
        let open = self.expanded.contains(&key);
        let running = self.thinking_times.get(&block.message_id).is_some_and(|(_, t)| t.is_none())
            && self.busy();
        let label = if running {
            "Thinking…".to_string()
        } else {
            match self.thought_secs(block) {
                Some(s) => format!("Thought for {}", super::elapsed_label(s)),
                None => "Thought".to_string(),
            }
        };
        let id = SharedString::from(format!("step-think-{}", block.message_id));
        let hover = theme.bg_hover;
        let row = div()
            .id(id.clone())
            .group(id.clone())
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .h(px(STEP_ROW_H))
            .px(px(6.))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(icon(Icon::Zap).flex_none().size(px(ICON_SM)).text_color(theme.text_faint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(13.))
                    .text_color(theme.text_muted)
                    .child(label),
            )
            .child(hover_chevron(open, id, theme))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, group_start, cx)));
        let mut column = div().flex().flex_col().w_full().child(row);
        if open {
            let lines: Vec<&str> = block.text.trim().lines().collect();
            let (shown, rest) = steps::clip(&lines, DETAIL_MAX_LINES);
            // Set as the answers are, but quieter.
            let style = MarkdownStyle {
                theme: Theme { text: theme.text_muted, ..*theme },
                font: font(FONT_UI),
                mono: mono_font(cx),
                font_size: px(13.),
                code_font_size: px(TEXT_META),
                line_height: 1.55,
                text_system: cx.text_system().clone(),
                streaming: running,
                on_local_link: Some(Self::local_link_opener(cx)),
            };
            column = column.child(
                div()
                    .ml(px(28.))
                    .mb(px(6.))
                    .text_size(px(13.))
                    .line_height(relative(1.55))
                    .text_color(theme.text_muted)
                    .child(render_markdown(
                        &format!("think-{}", block.message_id),
                        &crate::markdown::parse(&shown.join("\n")),
                        &style,
                    ))
                    .when(rest > 0, |d| {
                        d.child(
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_faint)
                                .child(format!("… {rest} more lines")),
                        )
                    }),
            );
        }
        column.into_any_element()
    }
}

/// The activity line: (a still loader while it runs), the words, a chevron.
pub(super) fn activity_line(
    key: &str,
    text: AnyElement,
    running: bool,
    open: bool,
    thumbs: Option<AnyElement>,
    theme: &Theme,
) -> Stateful<Div> {
    let id = SharedString::from(format!("act-{key}"));
    let hover = theme.text;
    div()
        .id(id.clone())
        .group(id.clone())
        .flex()
        .items_center()
        .gap(px(6.))
        .w_full()
        .min_h(px(STEP_ROW_H - 4.))
        .text_size(px(14.))
        .line_height(relative(1.5))
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(move |s| s.text_color(hover))
        .when(running, |line| {
            line.child(
                icon(Icon::Loader).flex_none().size(px(ICON_SM)).text_color(theme.text_muted),
            )
        })
        // The words give way (with an ellipsis); the chevron stays after them.
        .child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .gap(px(4.))
                .min_w_0()
                .overflow_hidden()
                .child(div().flex_shrink().min_w_0().ellipsis().child(text))
                .child(
                    chevron(open, theme.text_faint)
                        .flex_none()
                        .group_hover(id, move |s| s.text_color(hover)),
                )
                .children(thumbs),
        )
}

/// A step row's chevron: shown while the row is open or hovered.
fn hover_chevron(open: bool, group: SharedString, theme: &Theme) -> impl IntoElement {
    let faint = theme.text_faint;
    let rest = if open { faint } else { gpui::Rgba { a: 0., ..faint } };
    chevron(open, rest).flex_none().group_hover(group, move |s| s.text_color(faint))
}

/// "Ran 3 commands, edited **hook.rs** +12 −3", in its colours.
fn summary_text(summary: &activity::ToolSummary, theme: &Theme) -> StyledText {
    let (text, ranges) = summary.layout();
    let highlights: Vec<_> = ranges
        .into_iter()
        .filter_map(|(range, span)| {
            let (color, weight) = match span {
                Span::Text(_) => return None,
                Span::File(_) => (theme.text, Some(FontWeight::MEDIUM)),
                Span::Added(_) => (theme.diff_add, None),
                Span::Removed(_) => (theme.diff_del, None),
                Span::Failed(_) => (theme.danger, None),
            };
            Some((
                range,
                HighlightStyle {
                    color: Some(color.into()),
                    font_weight: weight,
                    ..HighlightStyle::default()
                },
            ))
        })
        .collect();
    StyledText::new(text).with_highlights(highlights)
}

/// A step label: the verb in the secondary colour, the subject as inline code.
fn label_text(label: &StepLabel, theme: &Theme, mono: &gpui::Font) -> StyledText {
    let ui = font(FONT_UI);
    let run = |len: usize, font: gpui::Font, color: Hsla, background: Option<Hsla>| TextRun {
        len,
        font,
        color,
        background_color: background,
        underline: None,
        strikethrough: None,
    };
    let mut text = String::new();
    let mut runs = Vec::new();
    if !label.verb.is_empty() {
        text.push_str(&label.verb);
        runs.push(run(label.verb.len(), ui.clone(), theme.text_muted.into(), None));
    }
    if let Some(subject) = &label.subject {
        if !text.is_empty() {
            text.push(' ');
            runs.push(run(1, ui, theme.text_muted.into(), None));
        }
        // Thin spaces pad the code background.
        let code = format!("\u{2009}{subject}\u{2009}");
        runs.push(run(code.len(), mono.clone(), theme.text.into(), Some(theme.code_bg.into())));
        text.push_str(&code);
    }
    StyledText::new(text).with_runs(runs)
}

/// What a check found: a tick when all is well, else how much there is to
/// look at.
fn what_was_found((well, words): &(bool, String), theme: &Theme) -> impl IntoElement {
    let (glyph, ink) =
        if *well { (Icon::Check, theme.success) } else { (Icon::AlertTriangle, theme.warn) };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
        .child(icon(glyph).flex_none().size(px(12.)).text_color(ink))
        .child(words.clone())
}

/// "+12 −3" in the diff colours.
fn line_counts((added, removed): (usize, usize), theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .gap(px(4.))
        .text_size(px(TEXT_META))
        .child(div().text_color(theme.diff_add).child(format!("+{added}")))
        .when(removed > 0, |d| {
            d.child(div().text_color(theme.diff_del).child(format!("\u{2212}{removed}")))
        })
}

/// A small caps section label ("COMMAND", "OUTPUT").
fn caps(label: &str, theme: &Theme) -> impl IntoElement {
    div()
        .text_size(px(TEXT_CAPS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_faint)
        .child(label.to_uppercase())
}

/// Detail lines in the code font; added and removed lines tinted.
fn detail_lines(lines: &[DetailLine], theme: &Theme, mono: &gpui::Font) -> Div {
    let block = div()
        .flex()
        .flex_col()
        .w_full()
        .font(mono.clone())
        .text_size(px(TEXT_META))
        .line_height(relative(1.5))
        .text_color(theme.text);
    // Plain text is one block (cheap to lay out); a diff goes line by line.
    if lines.iter().all(|l| matches!(l, DetailLine::Plain(_))) {
        let text: Vec<&str> = lines.iter().map(DetailLine::text).collect();
        return block.child(code_text(text.join("\n").replace('\t', "    ")));
    }
    let tint = |color: gpui::Rgba| gpui::Rgba { a: 0.12, ..color };
    block.children(lines.iter().map(|line| {
        let (sign, color, bg) = match line {
            DetailLine::Added(_) => ("+", theme.diff_add, Some(tint(theme.diff_add))),
            DetailLine::Removed(_) => ("\u{2212}", theme.diff_del, Some(tint(theme.diff_del))),
            DetailLine::Meta(_) => (" ", theme.text_faint, None),
            DetailLine::Plain(_) => (" ", theme.text, None),
        };
        div()
            .flex()
            .w_full()
            .px(px(4.))
            .rounded(px(2.))
            .when_some(bg, |d, bg| d.bg(bg))
            .child(div().flex_none().w(px(14.)).text_color(color).child(sign))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(if matches!(line, DetailLine::Meta(_)) {
                        color
                    } else {
                        theme.text
                    })
                    .child(code_text(line.text().replace('\t', "    "))),
            )
    }))
}
