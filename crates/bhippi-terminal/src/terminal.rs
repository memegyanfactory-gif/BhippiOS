//! A shell (or any program) running in a ConPTY, feeding an `alacritty_terminal` grid.
//!
//! No GPUI here: [`Terminal`] is a thread-safe handle the view (or a test) drives.
//! Nothing that talks to the pseudo console runs on the caller's thread, so
//! a slow or stuck console can never hang the window: a start thread opens
//! the console and starts the program (then waits for its exit and closes
//! the console), a reader thread parses the output into the grid, and an io
//! thread does the writes and resizes the caller queues.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Grid, Scroll};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Config, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use anyhow::Context as _;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// Lines of scrollback kept above the screen.
pub const DEFAULT_SCROLLBACK: usize = 10_000;

/// The shell started when no program is given.
pub const DEFAULT_SHELL: &str = "powershell.exe";

/// Grid size in cells, plus the cell size in pixels (some programs ask for it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    pub cols: u16,
    pub rows: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

impl TerminalSize {
    /// The smallest grid the emulator accepts.
    pub const MIN_COLS: u16 = 2;
    pub const MIN_ROWS: u16 = 1;

    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols: cols.max(Self::MIN_COLS),
            rows: rows.max(Self::MIN_ROWS),
            cell_width: 8,
            cell_height: 16,
        }
    }

    /// How many whole cells fit in `width` x `height` pixels.
    pub fn fit(width: f32, height: f32, cell_width: f32, cell_height: f32) -> Self {
        let count = |space: f32, cell: f32| {
            if cell > 0.0 && space.is_finite() && space > 0.0 {
                (space / cell).floor().min(u16::MAX as f32) as u16
            } else {
                0
            }
        };
        Self {
            cell_width: cell_width.round().clamp(1.0, u16::MAX as f32) as u16,
            cell_height: cell_height.round().clamp(1.0, u16::MAX as f32) as u16,
            ..Self::new(count(width, cell_width), count(height, cell_height))
        }
    }

    fn pty_size(self) -> PtySize {
        PtySize {
            rows: self.rows,
            cols: self.cols,
            pixel_width: self.cols.saturating_mul(self.cell_width),
            pixel_height: self.rows.saturating_mul(self.cell_height),
        }
    }
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self::new(80, 24)
    }
}

impl Dimensions for TerminalSize {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        self.rows as usize
    }

    fn columns(&self) -> usize {
        self.cols as usize
    }
}

/// What to run and where.
#[derive(Debug, Clone)]
pub struct TerminalOptions {
    /// Program to run; `None` runs [`DEFAULT_SHELL`] with `-NoLogo`.
    pub program: Option<String>,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Added to (or overriding) the inherited environment.
    pub env: Vec<(String, String)>,
    pub size: TerminalSize,
    pub scrollback: usize,
    /// The cursor's shape and blink until a program sets its own.
    pub cursor: crate::cursor::CursorPrefs,
}

impl Default for TerminalOptions {
    fn default() -> Self {
        Self {
            program: None,
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            size: TerminalSize::default(),
            scrollback: DEFAULT_SCROLLBACK,
            cursor: crate::cursor::CursorPrefs::default(),
        }
    }
}

impl TerminalOptions {
    /// The default shell in `cwd`.
    pub fn shell(cwd: Option<PathBuf>, env: Vec<(String, String)>) -> Self {
        Self { cwd, env, ..Self::default() }
    }

    /// `program args…` in `cwd`, e.g. an agent CLI for raw-CLI mode.
    pub fn program(
        program: impl Into<String>,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        env: Vec<(String, String)>,
    ) -> Self {
        Self { program: Some(program.into()), args, cwd, env, ..Self::default() }
    }

    fn command(&self) -> CommandBuilder {
        let mut command = match &self.program {
            Some(program) => {
                let mut command = CommandBuilder::new(program);
                command.args(&self.args);
                command
            }
            None => {
                let mut command = CommandBuilder::new(DEFAULT_SHELL);
                command.arg("-NoLogo");
                command.args(&self.args);
                command
            }
        };
        if let Some(cwd) = &self.cwd {
            command.cwd(OsString::from(cwd.as_os_str()));
        }
        // Tell programs that look (git, ls ports, TUIs) what they are talking to.
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.env("TERM_PROGRAM", "bhippi");
        for (key, value) in &self.env {
            command.env(key, value);
        }
        command
    }
}

/// How the program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitStatus {
    /// The process exit code; `None` if it could not be read.
    pub code: Option<u32>,
}

impl ExitStatus {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// State the emulator reports through events (title, replies to queries, bell).
#[derive(Default)]
struct EventState {
    title: Mutex<Option<String>>,
    /// Bytes the emulator wants written back to the program (cursor reports and similar).
    replies: Mutex<Vec<u8>>,
    bell: AtomicBool,
    title_changed: AtomicBool,
}

/// Receives the emulator's events. Public only because it names the [`Term`] type.
#[derive(Clone)]
pub struct EventProxy(Arc<EventState>);

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        match event {
            Event::Title(title) => {
                *lock(&self.0.title) = Some(title);
                self.0.title_changed.store(true, Ordering::Release);
            }
            Event::ResetTitle => {
                *lock(&self.0.title) = None;
                self.0.title_changed.store(true, Ordering::Release);
            }
            Event::PtyWrite(text) => lock(&self.0.replies).extend_from_slice(text.as_bytes()),
            Event::Bell => self.0.bell.store(true, Ordering::Release),
            _ => {}
        }
    }
}

/// The emulator type the view reads.
pub type TermGrid = Term<EventProxy>;

/// Something for the io thread to do to the pseudo console.
enum Op {
    Write(Vec<u8>),
    Resize(PtySize),
}

struct Shared {
    term: Mutex<TermGrid>,
    events: Arc<EventState>,
    /// Queues writes and resizes for the io thread (also before the program
    /// has started: they are done once it has). `None` once it has exited.
    ops: Mutex<Option<mpsc::Sender<Op>>>,
    /// Set once the program runs.
    killer: Mutex<Option<Box<dyn ChildKiller + Send + Sync>>>,
    /// Kill was asked for (perhaps before the program had started).
    kill_requested: AtomicBool,
    process_id: Mutex<Option<u32>>,
    /// Why the program could not start, until the view takes it.
    start_error: Mutex<Option<anyhow::Error>>,
    exit: Mutex<Option<ExitStatus>>,
    size: Mutex<TerminalSize>,
    /// Woken (at most one pending message) when output or state changes.
    wake: async_channel::Sender<()>,
    /// Local dev-server URLs printed by the program.
    dev_urls: Mutex<crate::dev_url::DevUrlScanner>,
}

impl Shared {
    fn wake(&self) {
        // A full channel already has a wakeup pending: the reader coalesces.
        let _ = self.wake.try_send(());
    }

    /// Queues bytes for the program; never waits for the console.
    fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let gone = || io::Error::new(io::ErrorKind::BrokenPipe, "the program has exited");
        match lock(&self.ops).as_ref() {
            Some(ops) => ops.send(Op::Write(bytes.to_vec())).map_err(|_| gone()),
            None => Err(gone()),
        }
    }

    fn flush_replies(&self) {
        let replies = std::mem::take(&mut *lock(&self.events.replies));
        if !replies.is_empty() {
            let _ = self.write(&replies);
        }
    }

    /// Closes the pseudo console so the reader sees the end of output: the
    /// io thread, which owns it, ends when nothing can queue for it.
    fn close(&self) {
        lock(&self.ops).take();
    }

    fn kill(&self) {
        self.kill_requested.store(true, Ordering::Release);
        if let Some(killer) = lock(&self.killer).as_mut() {
            let _ = killer.kill();
        }
    }
}

/// A running (or finished) program in a pseudo console. Killed on drop.
pub struct Terminal {
    shared: Arc<Shared>,
    wakeups: async_channel::Receiver<()>,
    scrollback: usize,
}

impl Terminal {
    /// Starts the program and waits until it runs (or could not start).
    /// Blocks while Windows makes the console and the process: a window uses
    /// [`Self::start`] instead.
    pub fn spawn(options: TerminalOptions) -> anyhow::Result<Self> {
        let (terminal, started) = Self::begin(options);
        match started.recv() {
            Ok(true) => Ok(terminal),
            _ => Err(terminal
                .take_start_error()
                .unwrap_or_else(|| anyhow::anyhow!("the terminal could not start"))),
        }
    }

    /// Starts the program without waiting for it: the terminal is usable at
    /// once (what is typed or resized meanwhile is done when it runs). If it
    /// cannot start, a wakeup follows and [`Self::take_start_error`] says why.
    pub fn start(options: TerminalOptions) -> Self {
        Self::begin(options).0
    }

    /// The terminal, and a channel that says whether the program started.
    fn begin(options: TerminalOptions) -> (Self, mpsc::Receiver<bool>) {
        let size = options.size;
        let events = Arc::new(EventState::default());
        let config = Config {
            scrolling_history: options.scrollback,
            default_cursor_style: options.cursor.style(),
            ..Config::default()
        };
        let term = Term::new(config, &size, EventProxy(events.clone()));
        let (wake, wakeups) = async_channel::bounded(1);
        let (ops, queued) = mpsc::channel();
        let shared = Arc::new(Shared {
            term: Mutex::new(term),
            events,
            ops: Mutex::new(Some(ops)),
            killer: Mutex::new(None),
            kill_requested: AtomicBool::new(false),
            process_id: Mutex::new(None),
            start_error: Mutex::new(None),
            exit: Mutex::new(None),
            size: Mutex::new(size),
            wake,
            dev_urls: Mutex::new(crate::dev_url::DevUrlScanner::default()),
        });
        let scrollback = options.scrollback;
        let (started_tx, started) = mpsc::channel();
        let start_shared = shared.clone();
        let start = thread::Builder::new().name("terminal-start".into()).spawn(move || {
            let shared = start_shared;
            match launch(&options, queued, &shared) {
                Ok(mut child) => {
                    let _ = started_tx.send(true);
                    let code = child.wait().ok().map(|status| status.exit_code());
                    *lock(&shared.exit) = Some(ExitStatus { code });
                }
                Err(err) => {
                    *lock(&shared.start_error) = Some(err);
                    *lock(&shared.exit) = Some(ExitStatus { code: None });
                    let _ = started_tx.send(false);
                }
            }
            shared.close();
            shared.wake();
        });
        if let Err(err) = start {
            *lock(&shared.start_error) =
                Some(anyhow::Error::new(err).context("could not start the terminal's thread"));
            *lock(&shared.exit) = Some(ExitStatus { code: None });
            shared.close();
            shared.wake();
        }
        (Self { shared, wakeups, scrollback }, started)
    }

    /// The program could not start (its error has not been taken yet).
    pub fn start_failed(&self) -> bool {
        lock(&self.shared.start_error).is_some()
    }

    /// Why the program could not start (once).
    pub fn take_start_error(&self) -> Option<anyhow::Error> {
        lock(&self.shared.start_error).take()
    }

    /// Changes the cursor programs start with (Settings › Terminal).
    pub fn set_cursor(&self, cursor: crate::cursor::CursorPrefs) {
        let scrollback = self.scrollback;
        self.with_term(|term| {
            term.set_options(Config {
                scrolling_history: scrollback,
                default_cursor_style: cursor.style(),
                ..Config::default()
            });
        });
        self.shared.wake();
    }

    /// Whether the cursor blinks now (the program's choice, else the setting).
    pub fn cursor_blinks(&self) -> bool {
        self.with_term(|term| term.cursor_style().blinking)
    }

    /// A receiver woken when output arrives or the title or exit state changes.
    /// Wakeups are coalesced: at most one is pending, read the state after each.
    pub fn wakeups(&self) -> async_channel::Receiver<()> {
        self.wakeups.clone()
    }

    /// Sends raw bytes (already-encoded keys, text) to the program.
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        self.shared.write(bytes)
    }

    /// Sends typed text, scrolling back to the bottom first.
    pub fn input(&self, bytes: &[u8]) -> io::Result<()> {
        self.with_term(|term| {
            if term.grid().display_offset() != 0 {
                term.scroll_display(Scroll::Bottom);
            }
            term.selection = None;
        });
        self.write(bytes)
    }

    /// Pastes text, wrapped in bracketed-paste markers when the program asked for them.
    pub fn paste(&self, text: &str) -> io::Result<()> {
        let bracketed = self.with_term(|term| term.mode().contains(TermMode::BRACKETED_PASTE));
        self.input(&crate::keys::paste_bytes(text, bracketed))
    }

    /// Resizes the grid and the pseudo console. Does nothing if the size is unchanged.
    pub fn resize(&self, size: TerminalSize) {
        {
            let mut current = lock(&self.shared.size);
            if *current == size {
                return;
            }
            *current = size;
        }
        self.with_term(|term| term.resize(size));
        if let Some(ops) = lock(&self.shared.ops).as_ref() {
            let _ = ops.send(Op::Resize(size.pty_size()));
        }
    }

    pub fn size(&self) -> TerminalSize {
        *lock(&self.shared.size)
    }

    /// The title the program set (OSC 0/2), if any.
    pub fn title(&self) -> Option<String> {
        lock(&self.shared.events.title).clone()
    }

    /// True once since the last call if the title changed.
    pub fn take_title_changed(&self) -> bool {
        self.shared.events.title_changed.swap(false, Ordering::AcqRel)
    }

    /// True once since the last call if the program rang the bell.
    pub fn take_bell(&self) -> bool {
        self.shared.events.bell.swap(false, Ordering::AcqRel)
    }

    /// The newest local URL ("http://localhost:5173/") the program printed.
    pub fn dev_url(&self) -> Option<String> {
        lock(&self.shared.dev_urls).latest().map(str::to_string)
    }

    /// True once after the program printed a new local URL.
    pub fn take_dev_url_changed(&self) -> bool {
        lock(&self.shared.dev_urls).take_changed()
    }

    /// The newest sign-in page URL an agent CLI printed (see
    /// [`crate::dev_url::is_sign_in_url`]).
    pub fn sign_in_url(&self) -> Option<String> {
        lock(&self.shared.dev_urls).sign_in_url().map(str::to_string)
    }

    /// True once after the program printed a new sign-in URL.
    pub fn take_sign_in_url_changed(&self) -> bool {
        lock(&self.shared.dev_urls).take_sign_in_changed()
    }

    /// `Some` once the program has exited.
    pub fn exit_status(&self) -> Option<ExitStatus> {
        *lock(&self.shared.exit)
    }

    pub fn is_running(&self) -> bool {
        self.exit_status().is_none()
    }

    /// The program's process id, once it runs.
    pub fn process_id(&self) -> Option<u32> {
        *lock(&self.shared.process_id)
    }

    /// Ends the program (and with it the pseudo console); one still being
    /// started is ended as soon as it runs.
    pub fn kill(&self) {
        if self.is_running() {
            self.shared.kill();
        }
    }

    /// Scrolls the view through the scrollback.
    pub fn scroll(&self, scroll: Scroll) {
        self.with_term(|term| term.scroll_display(scroll));
    }

    /// Runs `f` with the emulator locked. Keep it short: the reader waits on it.
    pub fn with_term<R>(&self, f: impl FnOnce(&mut TermGrid) -> R) -> R {
        f(&mut lock(&self.shared.term))
    }

    /// The visible screen as text, one line per row, trailing spaces trimmed.
    pub fn screen_text(&self) -> String {
        self.with_term(|term| screen_text(term))
    }

    /// The newest `lines` lines with what scrolled away, as plain text, and
    /// whether there is more above them.
    pub fn tail_text(&self, lines: usize) -> (String, bool) {
        self.with_term(|term| tail_text(term, lines))
    }

    /// The selected text, if anything is selected.
    pub fn selection_text(&self) -> Option<String> {
        self.with_term(|term| term.selection_to_string()).filter(|text| !text.is_empty())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.kill();
    }
}

/// One row's text, as wide as the grid.
fn row_text(grid: &Grid<Cell>, line: Line) -> String {
    let mut text = String::new();
    for col in 0..grid.columns() {
        let cell = &grid[Point::new(line, Column(col))];
        if !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            text.push(cell.c);
        }
    }
    text
}

/// The newest `lines` lines of `term`, oldest first, and whether there are
/// more above. A line that was too long for the screen is one line again.
pub fn tail_text<T>(term: &Term<T>, lines: usize) -> (String, bool) {
    let grid = term.grid();
    let top = grid.topmost_line().0;
    let last = grid.last_column();
    let mut row = grid.bottommost_line().0;
    let mut found: Vec<String> = Vec::new();
    while row >= top && found.len() < lines {
        let mut parts = vec![row_text(grid, Line(row))];
        while row > top && grid[Point::new(Line(row - 1), last)].flags.contains(Flags::WRAPLINE) {
            row -= 1;
            parts.push(row_text(grid, Line(row)));
        }
        row -= 1;
        parts.reverse();
        let text = parts.concat().trim_end().to_string();
        // The empty rows under the newest line are not lines yet.
        if !(found.is_empty() && text.is_empty()) {
            found.push(text);
        }
    }
    found.reverse();
    (found.join("\n"), row >= top)
}

/// The visible rows of `term` as text.
pub fn screen_text<T>(term: &Term<T>) -> String {
    let grid = term.grid();
    let offset = grid.display_offset() as i32;
    let mut lines = Vec::with_capacity(grid.screen_lines());
    for row in 0..grid.screen_lines() as i32 {
        lines.push(row_text(grid, Line(row - offset)).trim_end().to_string());
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

/// Opens the pseudo console, starts the program in it and the threads that
/// serve it. Runs on the start thread: Windows can take its time here.
fn launch(
    options: &TerminalOptions,
    queued: mpsc::Receiver<Op>,
    shared: &Arc<Shared>,
) -> anyhow::Result<Box<dyn portable_pty::Child + Send + Sync>> {
    // The size may have been set while this thread was getting going.
    let size = *lock(&shared.size);
    let pair =
        native_pty_system().openpty(size.pty_size()).context("could not open a pseudo console")?;
    let command = options.command();
    let program = command.get_argv().first().cloned().unwrap_or_default();
    // npm can be replacing opencode.exe while the Launch button is clicked.
    // Only retry failed CreateProcess calls. Never run an exited command twice.
    let started = pair.slave.spawn_command(command);
    #[cfg(windows)]
    let mut started = started;
    #[cfg(windows)]
    if std::path::Path::new(&program)
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("opencode.exe"))
    {
        for delay in [250, 750, 1500, 2500] {
            let Err(error) = &started else { break };
            let message = format!("{error:#}");
            if !["(os error 216)", "(os error 193)", "(os error 32)"]
                .iter()
                .any(|code| message.contains(code))
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(delay));
            started = pair.slave.spawn_command(options.command());
        }
    }
    let child =
        started.with_context(|| format!("could not start {}", program.to_string_lossy()))?;
    // The pseudo console closes once the master and slave are both gone.
    drop(pair.slave);
    *lock(&shared.process_id) = child.process_id();
    *lock(&shared.killer) = Some(child.clone_killer());
    if shared.kill_requested.load(Ordering::Acquire) {
        shared.kill();
    }
    let reader = pair.master.try_clone_reader().context("no pty reader");
    let writer = pair.master.take_writer().context("no pty writer");
    let (reader, writer) = match (reader, writer) {
        (Ok(reader), Ok(writer)) => (reader, writer),
        (Err(err), _) | (_, Err(err)) => {
            shared.kill();
            return Err(err);
        }
    };
    let master = pair.master;
    let io = thread::Builder::new()
        .name("terminal-io".into())
        .spawn(move || serve_ops(queued, writer, master));
    let reader_shared = shared.clone();
    let reading = thread::Builder::new()
        .name("terminal-reader".into())
        .spawn(move || read_output(reader, &reader_shared));
    if let Err(err) = io.and(reading) {
        shared.kill();
        return Err(err).context("could not start the terminal's threads");
    }
    Ok(child)
}

/// The io thread: does the queued writes and resizes in order, then (when
/// nothing can queue any more) lets go of the pseudo console.
fn serve_ops(
    queued: mpsc::Receiver<Op>,
    mut writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
) {
    for op in queued {
        match op {
            Op::Write(bytes) => {
                if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
                    break;
                }
            }
            Op::Resize(size) => {
                let _ = master.resize(size);
            }
        }
    }
    drop(writer);
    drop(master);
}

fn read_output(mut reader: Box<dyn Read + Send>, shared: &Shared) {
    let mut parser: Processor = Processor::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                {
                    let mut term = lock(&shared.term);
                    parser.advance(&mut *term, &buf[..n]);
                }
                lock(&shared.dev_urls).feed(&buf[..n]);
                shared.flush_replies();
                shared.wake();
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    shared.wake();
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn wait_until(terminal: &Terminal, what: impl Fn(&Terminal) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if what(terminal) {
                return true;
            }
            thread::sleep(Duration::from_millis(50));
        }
        false
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the installed npm OpenCode CLI"]
    fn installed_opencode_starts_in_terminal() -> anyhow::Result<()> {
        let path = PathBuf::from(std::env::var_os("APPDATA").unwrap())
            .join("npm/node_modules/@opencode/cli/bin/opencode.exe");
        let terminal = Terminal::spawn(TerminalOptions::program(
            path.to_string_lossy(),
            vec!["--version".into()],
            None,
            vec![],
        ))?;
        assert!(wait_until(&terminal, |t| t.exit_status().is_some()));
        assert!(terminal.exit_status().unwrap().success());
        Ok(())
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires both Claude Code and OpenCode"]
    fn typed_cli_names_in_powershell() -> anyhow::Result<()> {
        let terminal = Terminal::spawn(TerminalOptions::shell(None, vec![]))?;
        terminal.write(b"claude --version; if (!$?) {exit 11}; opencode --version; if (!$?) {exit 12}; exit 0\r")?;
        assert!(wait_until(&terminal, |t| t.exit_status().is_some()));
        assert_eq!(terminal.exit_status(), Some(ExitStatus { code: Some(0) }));
        Ok(())
    }

    #[test]
    fn the_newest_lines_reach_into_the_scrollback() {
        use alacritty_terminal::event::VoidListener;
        let mut term = Term::new(Config::default(), &TerminalSize::new(10, 3), VoidListener);
        let mut parser: Processor = Processor::new();
        let text = "one\r\n\x1b[31mtwo\x1b[0m\r\n0123456789abcde\r\nfour\r\nfive\r\n";
        parser.advance(&mut term, text.as_bytes());
        // No colour codes, and the long line is whole.
        assert_eq!(tail_text(&term, 3), ("0123456789abcde\nfour\nfive".into(), true));
        assert_eq!(tail_text(&term, 60), ("one\ntwo\n0123456789abcde\nfour\nfive".into(), false));
        let empty = Term::new(Config::default(), &TerminalSize::new(10, 3), VoidListener);
        assert_eq!(tail_text(&empty, 5), (String::new(), false));
    }

    #[test]
    fn size_fits_whole_cells() {
        let size = TerminalSize::fit(805.0, 410.0, 8.0, 17.0);
        assert_eq!((size.cols, size.rows), (100, 24));
        assert_eq!((size.cell_width, size.cell_height), (8, 17));
        // Never below the emulator's minimum, even with no space.
        let tiny = TerminalSize::fit(0.0, -5.0, 8.0, 17.0);
        assert_eq!((tiny.cols, tiny.rows), (TerminalSize::MIN_COLS, TerminalSize::MIN_ROWS));
        let nan = TerminalSize::fit(f32::NAN, 100.0, 0.0, 17.0);
        assert_eq!(nan.cols, TerminalSize::MIN_COLS);
        let pty = TerminalSize::fit(80.0, 34.0, 8.0, 17.0).pty_size();
        assert_eq!((pty.cols, pty.rows, pty.pixel_width, pty.pixel_height), (10, 2, 80, 34));
    }

    #[test]
    fn runs_a_program_to_its_exit_code() -> anyhow::Result<()> {
        let options = TerminalOptions::program(
            "cmd.exe",
            ["/d", "/c", "echo bhippi-%BHIPPI_TEST%& exit 7"].map(String::from).to_vec(),
            Some(std::env::temp_dir()),
            vec![("BHIPPI_TEST".into(), "ok".into())],
        );
        let terminal = Terminal::spawn(options)?;
        assert!(wait_until(&terminal, |t| t.exit_status().is_some()), "no exit");
        assert_eq!(terminal.exit_status(), Some(ExitStatus { code: Some(7) }));
        assert!(!terminal.exit_status().is_some_and(|s| s.success()));
        assert!(
            wait_until(&terminal, |t| t.screen_text().contains("bhippi-ok")),
            "screen: {}",
            terminal.screen_text()
        );
        assert!(terminal.write(b"x").is_err(), "writes after exit fail");
        Ok(())
    }

    #[test]
    fn input_reaches_the_shell_and_resize_applies() -> anyhow::Result<()> {
        let options = TerminalOptions::program(
            "cmd.exe",
            ["/d", "/q", "/k", "prompt $G"].map(String::from).to_vec(),
            None,
            Vec::new(),
        );
        let terminal = Terminal::spawn(options)?;
        let wakeups = terminal.wakeups();
        assert!(wait_until(&terminal, |t| t.screen_text().contains('>')), "no prompt");
        terminal.input(b"echo typed-%COMSPEC:~0,1%\r")?;
        assert!(
            wait_until(&terminal, |t| t.screen_text().contains("typed-")),
            "screen: {}",
            terminal.screen_text()
        );
        // Output arrived, so a wakeup is pending (coalesced to one).
        assert!(wakeups.len() <= 1);
        terminal.resize(TerminalSize::new(50, 10));
        assert_eq!(terminal.size().cols, 50);
        assert_eq!(terminal.with_term(|term| term.columns()), 50);
        assert!(terminal.is_running());
        terminal.kill();
        assert!(wait_until(&terminal, |t| !t.is_running()), "not killed");
        Ok(())
    }
}
