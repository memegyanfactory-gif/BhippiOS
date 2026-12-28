//! The video as text (`docs/video-plan.md` §14.15), in the place of its
//! timeline: the same file that agents read and write, one clip on one line.
//! What is typed changes the video as soon as it is right. Until then the
//! last good version stays, and it is said what is wrong.
//!
//! - [`steps`]: from one text to the next without moving what is read;
//! - [`draw`]: the field, and the row over it.

mod draw;
mod steps;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_editor::problems::Severity;
use bhippi_editor::{CodeEditor, EditorEvent, Lang, LineLook, LineMark};
use bhippi_ui::motion::ease_in_out_cubic;
use bhippi_ui::theme::{Theme, with_alpha};
use bhippi_video::doc::Facts;
use bhippi_video::file::{self, About, Read, Row};
use bhippi_video::history::History;
use bhippi_video::json::Wrong;
use bhippi_video::store::{Draft, Unread};
use bhippi_video::{CommandError, Id, StepId, TrackId, Video, Who};
use gpui::{
    App, Context, Entity, EventEmitter, Focusable as _, SharedString, Subscription, Task, Window,
    prelude::*,
};

use crate::cut::{Cut, CutEvent};
use crate::line::{Line, LineEvent};
use crate::who;
use steps::{Steps, steps};

/// It is read when nobody has typed for so long.
const RESTS: Duration = Duration::from_millis(240);
/// Lines that somebody else changed shine so long, in seconds: first as they
/// are, then less and less.
const SHINES: f32 = 1.8;
const FADES: f32 = 1.2;
/// With more clips than this its text is made away from the thread that draws.
const MANY: usize = 1_500;
const LETTERS: f32 = 12.5;

pub enum TextEvent {
    /// The caret stands on this line now.
    On(Row),
    /// A step of the video back, or again.
    Undo(bool),
    Say(SharedString),
}

/// Where it is written.
struct Field {
    editor: Entity<CodeEditor>,
    /// Somebody writes in it now.
    keys: bool,
    _watch: [Subscription; 3],
}

/// What somebody else has just changed.
struct Shine {
    since: Instant,
    who: Who,
    lines: Vec<usize>,
}

/// Another text for the field.
struct Made {
    steps: Steps,
    /// From there to what was typed the last time and is not right yet.
    draft: Option<Steps>,
    rows: Vec<Row>,
    /// Something odd in it that does no harm.
    hint: Option<Wrong>,
    /// It is not the video's: it stands in its file and has a mistake.
    theirs: Option<(Arc<str>, Wrong)>,
}

/// A text with a mistake that somebody wrote into the video's file.
struct Theirs {
    text: Arc<str>,
    /// The version of the field's text that says just this.
    version: u64,
}

pub struct Text {
    cut: Entity<Cut>,
    line: Entity<Line>,
    open: bool,
    field: Option<Field>,
    /// The video that the text says, and its step.
    base: Option<(StepId, Arc<Video>)>,
    /// What stands on which line, and the line of each clip.
    rows: Vec<Row>,
    clips: HashMap<Id, usize>,
    /// The version of the field's text that was read or written last, and so
    /// many lines it had.
    read: u64,
    many: usize,
    wrong: Option<Wrong>,
    hint: Option<Wrong>,
    /// It is shown as it stands in the file, or was made from that.
    theirs: Option<Theirs>,
    /// What was typed last is no step of the video.
    own: bool,
    /// It is to be said when it has been read.
    saves: bool,
    reads: Option<Task<()>>,
    writes: Option<Task<()>>,
    shine: Option<Shine>,
    /// Where the playhead is, and the lines of all that is seen then.
    at: i64,
    now: Vec<usize>,
    /// How the lines look is not told to the field yet.
    stale: bool,
    dark: bool,
    _watch: [Subscription; 2],
}

impl EventEmitter<TextEvent> for Text {}

impl Text {
    pub fn new(cut: Entity<Cut>, line: Entity<Line>, cx: &mut Context<Self>) -> Self {
        let watch = [
            cx.subscribe(&cut, |this, _, e: &CutEvent, cx| this.cut_says(e, cx)),
            cx.subscribe(&line, |this, _, e: &LineEvent, cx| {
                if matches!(e, LineEvent::Picked) {
                    this.picked(cx);
                }
            }),
        ];
        Self {
            cut,
            line,
            open: false,
            field: None,
            base: None,
            rows: Vec::new(),
            clips: HashMap::new(),
            read: 0,
            many: 0,
            wrong: None,
            hint: None,
            theirs: None,
            own: false,
            saves: false,
            reads: None,
            writes: None,
            shine: None,
            at: 0,
            now: Vec::new(),
            stale: true,
            dark: false,
            _watch: watch,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Instead of the timeline, or away again.
    pub fn open(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.open == on {
            return;
        }
        self.open = on;
        if on {
            if self.field.is_none() {
                self.field = Some(new_field(window, cx));
            }
            self.at = self.line.read(cx).needle();
            if !self.is_typed(cx) {
                self.write(None, cx);
            }
            self.stale = true;
            self.bring_chosen(true, cx);
        }
        cx.notify();
    }

    /// Something was typed that is not in the video, not yet or because it is
    /// wrong.
    fn is_typed(&self, cx: &App) -> bool {
        let Some(field) = &self.field else { return false };
        let version = field.editor.read(cx).buffer.version();
        let theirs = self.theirs.as_ref().is_some_and(|t| t.version == version);
        !theirs && (self.wrong.is_some() || version != self.read)
    }

    /// It says what the video says, or what stands in the file.
    fn is_so(&self, cut: &Cut) -> bool {
        match (&self.theirs, cut.unread()) {
            (None, None) => self.base.as_ref().is_some_and(|(_, v)| Arc::ptr_eq(v, cut.video())),
            (Some(a), Some(b)) => Arc::ptr_eq(&a.text, &b.text),
            _ => false,
        }
    }

    /// It has a mistake, which waits while the timeline is seen.
    pub fn is_wrong(&self, cx: &App) -> bool {
        self.wrong.is_some() || self.field.is_none() && self.cut.read(cx).draft().is_some()
    }

    /// Somebody writes in it.
    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.open && self.field.as_ref().is_some_and(|f| f.editor.read(cx).is_focused(window))
    }

    /// What was typed a moment ago is put into the video at once.
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.reads.take().is_some()
            && let Some(read) = self.reading(cx)
        {
            self.taken(read(), cx);
        }
    }

    /// For trials: whether it is there with all its lines.
    pub fn is_whole(&self, cx: &App) -> bool {
        let drawn = self.field.as_ref().is_some_and(|f| f.editor.read(cx).is_drawn());
        self.open && drawn && self.writes.is_none() && self.reads.is_none() && !self.rows.is_empty()
    }

    /// For trials: what it is doing.
    pub fn state(&self, cx: &App) -> String {
        let Some(field) = self.field.as_ref().filter(|_| self.open) else { return "away".into() };
        let buffer = &field.editor.read(cx).buffer;
        let (line, column) = buffer.line_col(buffer.primary().head);
        let how = match &self.wrong {
            Some(wrong) => format!("wrong: {wrong}"),
            None if self.is_typed(cx) => "typed".into(),
            None => "right".into(),
        };
        let keys = if field.keys { "keys" } else { "no keys" };
        let place = format!("caret {}:{}", line + 1, column + 1);
        format!("{} lines, {place}, {keys}, now {:?}, {how}", buffer.line_count(), self.now)
    }

    // ------------------------------------------------- what others tell it

    fn cut_says(&mut self, e: &CutEvent, cx: &mut Context<Self>) {
        let who = match e {
            CutEvent::Changed { who, .. } => Some(Who::new(who, "")),
            CutEvent::Open | CutEvent::Said => None,
            CutEvent::Footage(_) | CutEvent::Act(_) | CutEvent::Does(..) | CutEvent::Works => {
                return;
            }
        };
        if !self.open {
            return;
        }
        // What is typed stays, and is put into the newer video once it is right.
        if !self.is_so(self.cut.read(cx)) && !self.is_typed(cx) {
            self.write(who, cx);
        }
        self.see(cx);
        self.stale = true;
        cx.notify();
    }

    /// Something else is chosen.
    fn picked(&mut self, cx: &mut Context<Self>) {
        self.stale = true;
        if self.open {
            self.bring_chosen(false, cx);
            cx.notify();
        }
    }

    /// Another comp is open, or the main video.
    pub fn switched(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.see(cx);
        if !self.is_written() {
            let comp = self.line.read(cx).comp();
            let line = comp.map_or(Some(0), |id| self.line_of(About::Comp, id));
            self.bring(line, cx);
        }
        cx.notify();
    }

    /// Where the playhead is now.
    pub fn moved(&mut self, at: i64, cx: &mut Context<Self>) {
        if self.open && self.at != at {
            self.at = at;
            self.see(cx);
        }
    }

    /// The lines of all that is seen or heard now.
    fn see(&mut self, cx: &mut Context<Self>) {
        let tracks = &self.line.read(cx).place().tracks;
        let hit = tracks.iter().filter_map(|t| t.hit(self.at));
        let mut now: Vec<usize> = hit.filter_map(|c| self.clips.get(&c.id).copied()).collect();
        now.sort_unstable();
        if self.now != now {
            (self.now, self.stale) = (now, true);
            cx.notify();
        }
    }

    fn is_written(&self) -> bool {
        self.field.as_ref().is_some_and(|f| f.keys)
    }

    fn line_of(&self, what: About, id: &str) -> Option<usize> {
        self.rows.iter().find(|r| r.what == what && *r.id == *id).map(|r| r.line)
    }

    /// The line of what is chosen comes into sight, as long as nobody writes.
    /// `opens`: without that, the comp that is open, or what is seen now.
    fn bring_chosen(&mut self, opens: bool, cx: &mut Context<Self>) {
        if self.is_written() {
            return;
        }
        let line = self.line.read(cx);
        let way = line.picked().transition.as_ref();
        let chosen = line
            .lead()
            .and_then(|id| self.clips.get(id).copied())
            .or_else(|| way.and_then(|id| self.line_of(About::Transition, id)));
        let here = || {
            let seen = line.place().track(TrackId::PICTURE).and_then(|t| t.hit(self.at));
            let comp = || self.line_of(About::Comp, line.comp()?);
            let seen = seen.and_then(|c| self.clips.get(&c.id).copied()).or_else(comp);
            seen.or(self.now.first().copied())
        };
        let to = if opens { chosen.or_else(here) } else { chosen };
        self.bring(to, cx);
    }

    fn bring(&mut self, line: Option<usize>, cx: &mut Context<Self>) {
        if let (Some(field), Some(line)) = (&self.field, line) {
            field.editor.update(cx, |e, cx| e.bring(line, cx));
        }
    }

    // --------------------------------------------- from the video to its text

    /// Writes the video as it is now, or what is wrong in its file. `by`: the
    /// one who changed it.
    fn write(&mut self, by: Option<Who>, cx: &mut Context<Self>) {
        let cut = self.cut.read(cx);
        if self.field.is_none() || !cut.is_open() {
            return;
        }
        let (now, video) = (cut.history().map_or(0, History::head), cut.video().clone());
        let unread = cut.unread().cloned();
        // What was typed when the video was closed is there again.
        let draft = cut.draft().filter(|_| self.base.is_none()).cloned();
        let from = draft.as_ref().map(|d| d.from).or(unread.as_ref().map(|u| u.from));
        let from = from.and_then(|step| Some((step, self.cut.update(cx, |c, _| c.at(step))?)));
        let base = from.unwrap_or((now, video));
        let Some(field) = &self.field else { return };
        let buffer = &field.editor.read(cx).buffer;
        let (old, version, video) = (buffer.rope().clone(), buffer.version(), base.1.clone());
        let make = move || {
            let (old, text) = (old.to_string(), file::write(&video));
            // Nothing is looked up for that: it says what is in its files.
            let read = file::read_written(&text, &|_| Ok(Facts::default())).ok();
            let (read, rows) = read.map_or((None, Vec::new()), |(read, rows)| (Some(read), rows));
            let hint = read.and_then(|r| r.hints.into_iter().next());
            let mut made = Made { steps: Steps::default(), draft: None, rows, hint, theirs: None };
            let mut shown = text;
            if let Some(Unread { text, why, .. }) = unread {
                (made.rows, made.hint) = (still_there(&text, &made.rows), None);
                shown = text.to_string();
                made.theirs = Some((text, why));
            }
            made.steps = steps(&old, &shown);
            if let Some(draft) = draft {
                made.rows = still_there(&draft.text, &made.rows);
                made.draft = Some(steps(&shown, &draft.text));
            }
            made
        };
        if base.1.tally().clips <= MANY {
            self.writes = None;
            return self.put(make(), base, by, cx);
        }
        self.writes = Some(cx.spawn(async move |this, cx| {
            let made = cx.background_spawn(async move { make() }).await;
            let _ = this.update(cx, |this, cx| {
                this.writes = None;
                let now = this.field.as_ref().map(|f| f.editor.read(cx).buffer.version());
                // Somebody has begun to type: that goes on top of what it was.
                if now == Some(version) {
                    this.put(made, base, by, cx);
                }
            });
        }));
    }

    fn put(
        &mut self,
        made: Made,
        base: (StepId, Arc<Video>),
        by: Option<Who>,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = &self.field else { return };
        let first = self.rows.is_empty();
        let drafted = made.draft.is_some();
        let (read, many) = field.editor.update(cx, |e, cx| {
            e.follow(made.steps.changes, cx);
            let read = e.buffer.version();
            if let Some(draft) = made.draft {
                e.follow(draft.changes, cx);
            }
            (read, e.buffer.line_count())
        });
        (self.read, self.many, self.base) = (read, many, Some(base));
        (self.hint, self.own, self.reads) = (made.hint, false, None);
        let (theirs, wrong) = made.theirs.unzip();
        self.theirs = theirs.map(|text| Theirs { text, version: read });
        self.wrong = wrong;
        self.know(made.rows);
        if drafted {
            self.read_after(Duration::ZERO, cx);
        }
        if first {
            self.see(cx);
        }
        if let Some(wrong) = &self.wrong {
            if !self.is_written() {
                self.bring(wrong.line.checked_sub(1), cx);
            }
        } else if first {
            self.bring_chosen(true, cx);
        } else if let Some(who) = by {
            let things = |l: &usize| self.rows.binary_search_by_key(l, |r| r.line).is_ok();
            let lines: Vec<usize> = made.steps.lines.into_iter().filter(things).collect();
            if !self.is_written() && !lines.is_empty() && who.key != Who::you().key {
                self.bring(lines.first().copied(), cx);
            }
            self.shine = (bhippi_ui::status::motion(cx) && !lines.is_empty()).then(|| Shine {
                since: Instant::now(),
                who,
                lines,
            });
        }
        self.stale = true;
        cx.notify();
    }

    fn know(&mut self, rows: Vec<Row>) {
        let clips = rows.iter().filter(|r| r.what == About::Clip);
        self.clips = clips.map(|r| (r.id.clone(), r.line)).collect();
        self.rows = rows;
    }

    /// What is wrong is thrown away: the text says again what the video is,
    /// and so does its file.
    fn forget(&mut self, cx: &mut Context<Self>) {
        let theirs = self.theirs.is_some();
        self.cut.update(cx, |cut, cx| {
            cut.keep_draft(None, cx);
            if theirs {
                cut.write_again(cx);
            }
        });
        self.write(None, cx);
    }

    /// Shows what is wrong in it.
    pub fn show_wrong(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(line) = self.wrong.as_ref().map(|w| w.line).filter(|l| *l > 0) {
            self.go_to_line(line, window, cx);
        }
    }

    // --------------------------------------------- from the text to the video

    fn field_says(&mut self, e: &EditorEvent, cx: &mut Context<Self>) {
        match e {
            EditorEvent::Edited => self.typed(cx),
            EditorEvent::SelectionChanged => self.stands(cx),
            _ => {}
        }
    }

    /// Somebody has typed. It is read once they rest.
    fn typed(&mut self, cx: &mut Context<Self>) {
        let Some(field) = &self.field else { return };
        let buffer = &field.editor.read(cx).buffer;
        let (many, at) = (buffer.line_count(), buffer.char_to_line(buffer.primary().head));
        if many != self.many {
            let by = many as isize - self.many as isize;
            shift(&mut self.rows, at.saturating_sub(by.max(0) as usize), by);
            self.many = many;
            let rows = std::mem::take(&mut self.rows);
            self.know(rows);
            self.see(cx);
        }
        self.shine = None;
        self.stale = true;
        self.read_after(RESTS, cx);
        cx.notify();
    }

    fn read_after(&mut self, rests: Duration, cx: &mut Context<Self>) {
        let Some(read) = self.reading(cx) else { return };
        self.reads = Some(cx.spawn(async move |this, cx| {
            if !rests.is_zero() {
                cx.background_executor().timer(rests).await;
            }
            let read = cx.background_spawn(async move { read() }).await;
            let _ = this.update(cx, |this, cx| {
                this.reads = None;
                this.taken(read, cx);
            });
        }));
    }

    /// Reads the text as it is now, on any thread.
    fn reading(&self, cx: &App) -> Option<impl FnOnce() -> Taken + Send + use<>> {
        let buffer = &self.field.as_ref()?.editor.read(cx).buffer;
        let (version, rope) = (buffer.version(), buffer.rope().clone());
        let into = self.cut.read(cx).looks_into();
        Some(move || {
            let text = rope.to_string();
            Taken { version, read: file::read_written(&text, &*into), text }
        })
    }

    /// The text was read: the video becomes what it says, or it is wrong.
    fn taken(&mut self, taken: Taken, cx: &mut Context<Self>) {
        self.read = taken.version;
        self.stale = true;
        let saves = std::mem::take(&mut self.saves);
        let from = self.base.as_ref().map(|(step, _)| *step);
        match taken.read {
            Err(wrong) => (self.wrong, self.hint) = (Some(wrong), None),
            Ok((read, rows)) => {
                self.know(rows);
                self.hint = read.hints.into_iter().next();
                let Some((step, from)) = self.base.clone() else { return };
                let theirs = self.theirs.as_ref().map(|t| t.text.clone());
                let typed = self.cut.update(cx, |cut, cx| {
                    let alone = Arc::ptr_eq(&from, cut.video());
                    let moved = cut.typed((step, &from), read.video, cx)?;
                    if let Some(text) = theirs {
                        cut.mended(&text, cx);
                    }
                    Ok::<_, CommandError>((moved, alone))
                });
                match typed {
                    Err(why) => self.wrong = Some(Wrong { line: 0, message: why.message }),
                    Ok((moved, alone)) => {
                        let cut = self.cut.read(cx);
                        let head = cut.history().map_or(step, History::head);
                        self.base = Some((head, cut.video().clone()));
                        (self.wrong, self.theirs, self.own) = (None, None, moved.is_none());
                        // Others changed it too, or it is time to tidy up.
                        if !alone || !self.is_written() {
                            self.write(None, cx);
                        }
                        if saves {
                            cx.emit(TextEvent::Say("Saved".into()));
                        }
                    }
                }
            }
        }
        // What is not right yet is there again after a restart.
        let draft = from.filter(|_| self.is_typed(cx)).map(|from| {
            let text = taken.text.into();
            Draft { from, text }
        });
        self.cut.update(cx, |cut, cx| cut.keep_draft(draft, cx));
        cx.notify();
    }

    /// The keys went somewhere else: what was typed is read at once, and a
    /// right text is written as it always is.
    fn left(&mut self, cx: &mut Context<Self>) {
        if let Some(field) = &mut self.field {
            field.keys = false;
        }
        if self.reads.is_some() {
            self.read_after(Duration::ZERO, cx);
        } else if self.wrong.is_none() {
            self.write(None, cx);
        }
        cx.notify();
    }

    /// Whoever saves expects that it is read now.
    fn save(&mut self, cx: &mut Context<Self>) {
        self.saves = true;
        self.read_after(Duration::ZERO, cx);
    }

    /// The caret was put somewhere: what stands there is chosen.
    fn stands(&mut self, cx: &mut Context<Self>) {
        if self.is_typed(cx) || !self.is_written() {
            return;
        }
        let Some(field) = &self.field else { return };
        let buffer = &field.editor.read(cx).buffer;
        let line = buffer.char_to_line(buffer.primary().head);
        if let Ok(i) = self.rows.binary_search_by_key(&line, |r| r.line) {
            cx.emit(TextEvent::On(self.rows[i].clone()));
        }
    }

    /// Ctrl+Z in the field. True: letters are taken back in it. Otherwise it
    /// is a step of the video, which the text follows.
    fn is_its_own(&self, back: bool, cx: &App) -> bool {
        let Some(field) = &self.field else { return false };
        let buffer = &field.editor.read(cx).buffer;
        let can = if back { buffer.can_undo() } else { buffer.can_redo() };
        can && (self.own || self.is_typed(cx))
    }

    /// To the line that is wrong.
    fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &self.field else { return };
        let editor = field.editor.clone();
        editor.update(cx, |e, cx| {
            let line = line.saturating_sub(1).min(e.buffer.line_count().saturating_sub(1));
            let first = e.buffer.indent_of(line).chars().count();
            e.go_to(line, first, cx);
            e.focus(window);
        });
    }

    // --------------------------------------------------- how its lines look

    /// Tells the field how its lines look. True: it has to be drawn for that.
    fn mark(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if std::mem::replace(&mut self.dark, theme.is_dark()) != theme.is_dark() {
            self.stale = true;
        }
        if let Some(shine) = &self.shine {
            self.stale = true;
            if shine.since.elapsed().as_secs_f32() < SHINES {
                window.request_animation_frame();
            } else {
                self.shine = None;
            }
        }
        let Some(field) = &self.field else { return false };
        if !std::mem::take(&mut self.stale) {
            return false;
        }
        let mut looks = Vec::new();
        let mut ground = |lines: Vec<usize>, ink: gpui::Rgba| {
            let look = |lines| LineLook { lines, ground: Some(ink.into()), bar: None };
            looks.extend(runs(lines).into_iter().map(look));
        };
        if let Some(shine) = &self.shine {
            let left = SHINES - shine.since.elapsed().as_secs_f32();
            let much = 0.3 * ease_in_out_cubic((left / FADES).clamp(0., 1.));
            ground(shine.lines.clone(), with_alpha(who::colour(&shine.who, theme), much));
        }
        let picked = self.line.read(cx).picked();
        let clips = picked.clips.iter().filter_map(|id| self.clips.get(id).copied());
        let way = picked.transition.as_ref();
        let way = way.and_then(|id| self.line_of(About::Transition, id));
        ground(clips.chain(way).collect(), with_alpha(theme.text, 0.07));
        let wrong = self.wrong.as_ref().and_then(|w| w.line.checked_sub(1));
        ground(wrong.into_iter().collect(), with_alpha(theme.danger, 0.15));
        let bar = Some(theme.accent_green.into());
        let now = runs(self.now.clone()).into_iter();
        looks.extend(now.map(|lines| LineLook { lines, ground: None, bar }));
        let hint = self.hint.as_ref().and_then(|w| w.line.checked_sub(1));
        let mark = |line, severity| LineMark { line, severity };
        let wrong = wrong.map(|l| mark(l, Severity::Error));
        let marks = wrong.into_iter().chain(hint.map(|l| mark(l, Severity::Warning))).collect();
        field.editor.update(cx, |e, cx| {
            e.set_looks(looks, cx);
            e.set_marks(marks, cx);
        });
        true
    }
}

/// What came out of a text.
struct Taken {
    version: u64,
    text: String,
    read: Result<(Read, Vec<Row>), Wrong>,
}

fn new_field(window: &mut Window, cx: &mut Context<Text>) -> Field {
    let editor = cx.new(|cx| {
        let mut e = CodeEditor::new("", Lang::Json, cx);
        e.set_calm();
        e.set_font_size(LETTERS, cx);
        // One clip, one line, on as many rows as it takes: nobody has to
        // scroll sideways to read it.
        e.buffer.insert_spaces = true;
        e.buffer.tab_size = 2;
        e
    });
    let handle = editor.focus_handle(cx);
    let watch = [
        cx.subscribe(&editor, |this, _, e: &EditorEvent, cx| this.field_says(e, cx)),
        cx.on_focus(&handle, window, |this, _, cx| {
            if let Some(field) = &mut this.field {
                field.keys = true;
            }
            this.stands(cx);
            cx.notify();
        }),
        cx.on_blur(&handle, window, |this, _, cx| this.left(cx)),
    ];
    Field { editor, keys: false, _watch: watch }
}

/// What stands on which line of a text with a mistake in it: the same as in
/// the right one, as far as it is there.
fn still_there(text: &str, right: &[Row]) -> Vec<Row> {
    let id = |line: &str| -> Option<String> {
        let (_, rest) = line.trim_start().trim_start_matches(['{', ' ']).split_once("\"id\"")?;
        let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
        Some(rest[..rest.find('"')?].to_string())
    };
    let mut rows: Vec<Row> = Vec::new();
    let mut next = 0;
    for (line, text) in text.split('\n').enumerate() {
        let Some(id) = id(text) else { continue };
        if let Some(i) = right[next..].iter().position(|r| *r.id == *id) {
            rows.push(Row { line, ..right[next + i].clone() });
            next += i + 1;
        }
    }
    rows
}

/// Lines were put in below this one, or taken out.
fn shift(rows: &mut [Row], below: usize, by: isize) {
    for row in rows.iter_mut().filter(|r| r.line > below) {
        row.line = row.line.saturating_add_signed(by);
    }
}

/// Lines that follow each other, as one.
fn runs(mut lines: Vec<usize>) -> Vec<Range<usize>> {
    lines.sort_unstable();
    let mut out: Vec<Range<usize>> = Vec::new();
    for line in lines {
        match out.last_mut() {
            Some(run) if line <= run.end => run.end = run.end.max(line + 1),
            _ => out.push(line..line + 1),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_that_follow_each_other_are_one() {
        assert_eq!(runs(vec![7, 3, 4, 4, 5, 9]), [3..6, 7..8, 9..10]);
        assert!(runs(Vec::new()).is_empty());
    }

    #[test]
    fn a_wrong_text_still_has_its_lines() {
        let right = "[\n  { \"id\": \"lake\", \"at\": 0 },\n  { \"id\": \"fire\", \"at\": 9 },\n  \
                     { \"id\": \"moon\", \"at\": 20 }\n]";
        let row = |line, id: &str| Row { line, comp: None, what: About::Clip, id: id.into() };
        let rows = [row(1, "lake"), row(2, "fire"), row(3, "moon")];
        assert_eq!(still_there(right, &rows), rows);
        // One line more, one that says nothing any more, and one copied.
        let wrong = "[\n\n  { \"id\": \"lake\", \"at\" 0 },\n  { \"id\" \"fire\" },\n  \
                     { \"id\": \"moon\" },\n  { \"id\": \"moon\" }\n]";
        assert_eq!(still_there(wrong, &rows), [row(2, "lake"), row(4, "moon")]);
    }

    #[test]
    fn what_is_below_moves_along() {
        let row = |line| Row { line, comp: None, what: About::Clip, id: "a".into() };
        let mut rows = [row(2), row(3), row(4)];
        // A new line under the third one, and then two lines less.
        shift(&mut rows, 2, 1);
        assert_eq!(rows.each_ref().map(|r| r.line), [2, 4, 5]);
        shift(&mut rows, 3, -2);
        assert_eq!(rows.each_ref().map(|r| r.line), [2, 2, 3]);
    }
}
