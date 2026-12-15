//! A model's history (engine plan §10.1, task G3.2): the mesh it started
//! from and the list of commands run on it. The list is the model: saved as
//! text it replays to the same mesh byte for byte, any step can be undone
//! and redone, and a step in the middle can be changed, after which the
//! rest replays.
//!
//! Commands name elements by id, and the kernel gives ids out in order and
//! never reuses them, so replaying the same list on the same start always
//! names the same elements.

use crate::check::{Budget, Finding, check};
use crate::command::{Change, Command, CommandError};
use crate::mesh::Mesh;

/// The first line of a saved command list.
const HEADER: &str = "bhippi-commands 1";
/// A copy of the mesh is kept every this many commands, so going back to
/// any step replays at most this many.
const EVERY: usize = 16;

/// A start mesh, the commands run on it, and where in them the mesh is.
#[derive(Debug, Clone, PartialEq)]
pub struct History {
    base: Mesh,
    commands: Vec<Command>,
    /// How many of the commands the mesh has had (fewer than all after undo).
    applied: usize,
    mesh: Mesh,
    /// `marks[i]` is the mesh after `(i + 1) * EVERY` commands.
    marks: Vec<Mesh>,
}

impl Default for History {
    fn default() -> Self {
        Self::new(Mesh::new())
    }
}

impl History {
    /// A history that starts from this mesh.
    pub fn new(base: Mesh) -> Self {
        Self { mesh: base.clone(), base, commands: Vec::new(), applied: 0, marks: Vec::new() }
    }

    /// The mesh as it is now.
    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }
    /// The mesh the history started from.
    pub fn base(&self) -> &Mesh {
        &self.base
    }
    /// Every command, including undone ones that can still be redone.
    pub fn commands(&self) -> &[Command] {
        &self.commands
    }
    /// How many commands the mesh has had.
    pub fn applied(&self) -> usize {
        self.applied
    }
    pub fn can_undo(&self) -> bool {
        self.applied > 0
    }
    pub fn can_redo(&self) -> bool {
        self.applied < self.commands.len()
    }

    /// A number that is the same exactly when the mesh's saved text is the
    /// same (FNV-1a, 64 bits).
    pub fn hash(&self) -> u64 {
        mesh_hash(&self.mesh)
    }

    /// The mesh after the first `count` commands of `commands`, replayed
    /// from the nearest kept copy. `marks` must belong to these commands up
    /// to `count`.
    fn state_at(&self, count: usize) -> Mesh {
        let mark = (count / EVERY).min(self.marks.len());
        let mut mesh = if mark == 0 { self.base.clone() } else { self.marks[mark - 1].clone() };
        for (i, c) in self.commands[mark * EVERY..count].iter().enumerate() {
            c.apply(&mut mesh).unwrap_or_else(|e| {
                panic!("step {} ran before and must run again: {e}", mark * EVERY + i + 1)
            });
        }
        mesh
    }

    /// The checks (G3.7) on the mesh as it is now, each finding naming the
    /// step and command after which it first appeared and stayed. Findings
    /// already in the start mesh have no step.
    pub fn checks(&self, budget: &Budget) -> Vec<Finding> {
        let mut mesh = self.base.clone();
        let mut found: Vec<Finding> = check(&mesh, budget);
        for (i, c) in self.commands[..self.applied].iter().enumerate() {
            let change = c
                .apply(&mut mesh)
                .unwrap_or_else(|e| panic!("step {} ran before and must run again: {e}", i + 1));
            let mut now = check(&mesh, budget);
            Finding::blame(&mut now, &found, i + 1, &c.to_string(), change.rebuilt);
            found = now;
        }
        found
    }

    /// What the command would change now, without running it.
    pub fn dry_run(&self, command: &Command) -> Result<Change, CommandError> {
        command.dry_run(&self.mesh).map_err(|e| e.at_step(self.applied + 1))
    }

    /// Runs a command and adds it to the list. Undone commands that were
    /// waiting to be redone are dropped. On an error nothing changes.
    pub fn run(&mut self, command: Command) -> Result<Change, CommandError> {
        let change = command.apply(&mut self.mesh).map_err(|e| e.at_step(self.applied + 1))?;
        self.commands.truncate(self.applied);
        self.marks.truncate(self.applied / EVERY);
        self.commands.push(command);
        self.applied += 1;
        if self.applied.is_multiple_of(EVERY) {
            self.marks.push(self.mesh.clone());
        }
        Ok(change)
    }

    /// Takes the last command back. False when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        if self.applied == 0 {
            return false;
        }
        self.mesh = self.state_at(self.applied - 1);
        self.applied -= 1;
        true
    }

    /// Runs the next undone command again. False when there is none.
    pub fn redo(&mut self) -> bool {
        let Some(command) = self.commands.get(self.applied) else { return false };
        command.apply(&mut self.mesh).unwrap_or_else(|e| {
            panic!("step {} ran before and must run again: {e}", self.applied + 1)
        });
        self.applied += 1;
        if self.applied.is_multiple_of(EVERY) && self.marks.len() < self.applied / EVERY {
            self.marks.push(self.mesh.clone());
        }
        true
    }

    /// Replaces the list from `index` on with `tail` and replays it. When a
    /// step is refused, the error names it and nothing changes.
    fn rewrite(&mut self, index: usize, tail: Vec<Command>) -> Result<(), CommandError> {
        let mut mesh = self.state_at(index);
        let mut marks = self.marks[..(index / EVERY).min(self.marks.len())].to_vec();
        for (i, c) in tail.iter().enumerate() {
            let step = index + i + 1;
            c.apply(&mut mesh).map_err(|e| e.at_step(step))?;
            if step.is_multiple_of(EVERY) {
                marks.push(mesh.clone());
            }
        }
        self.commands.truncate(index);
        self.commands.extend(tail);
        self.applied = self.commands.len();
        self.mesh = mesh;
        self.marks = marks;
        Ok(())
    }

    fn need_step(&self, index: usize, one_past: bool) -> Result<(), CommandError> {
        let len = self.commands.len();
        if index < len || (one_past && index == len) {
            return Ok(());
        }
        Err(CommandError {
            code: "missing_step",
            location: format!("step {}", index + 1),
            message: format!("There is no step {}; the list has {len}.", index + 1),
            did_you_mean: Vec::new(),
            fix: format!("Use a step from 1 to {}.", if one_past { len + 1 } else { len }),
        })
    }

    /// Changes one step (counted from 0) and replays the steps after it,
    /// undone ones too. When the new step or a later one is refused, the
    /// error names that step and the history is unchanged.
    pub fn replace(&mut self, index: usize, command: Command) -> Result<(), CommandError> {
        self.need_step(index, false)?;
        let mut tail = self.commands[index..].to_vec();
        tail[0] = command;
        self.rewrite(index, tail)
    }

    /// Puts a new step before step `index` and replays the rest.
    pub fn insert(&mut self, index: usize, command: Command) -> Result<(), CommandError> {
        self.need_step(index, true)?;
        let mut tail = vec![command];
        tail.extend_from_slice(&self.commands[index..]);
        self.rewrite(index, tail)
    }

    /// Takes one step out and replays the rest.
    pub fn remove(&mut self, index: usize) -> Result<(), CommandError> {
        self.need_step(index, false)?;
        self.rewrite(index, self.commands[index + 1..].to_vec())
    }

    /// The command list as text: a header, then one command per line.
    /// Undone commands are saved too; loading runs them all.
    pub fn to_text(&self) -> String {
        let mut out = String::from(HEADER);
        out.push('\n');
        for c in &self.commands {
            out.push_str(&c.to_string());
            out.push('\n');
        }
        out
    }

    /// Reads a saved list and runs it on `base`. Empty lines and lines
    /// starting with `#` are skipped. An error names the step (and the line
    /// when they differ).
    pub fn from_text(base: Mesh, text: &str) -> Result<Self, CommandError> {
        let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim()));
        if lines.next().map(|(_, l)| l) != Some(HEADER) {
            return Err(CommandError {
                code: "bad_command_text",
                location: "line 1".into(),
                message: format!("A command list starts with the line `{HEADER}`."),
                did_you_mean: Vec::new(),
                fix: format!("Put `{HEADER}` on the first line."),
            });
        }
        let mut history = Self::new(base);
        for (line, text) in lines {
            if text.is_empty() || text.starts_with('#') {
                continue;
            }
            let step = history.applied + 1;
            let placed = |mut e: CommandError| {
                e = e.at_step(step);
                if line != step + 1 {
                    e.location = format!("line {line}, {}", e.location);
                }
                e
            };
            let command = Command::parse(text).map_err(placed)?;
            command.apply(&mut history.mesh).map_err(placed)?;
            history.commands.push(command);
            history.applied += 1;
            if history.applied.is_multiple_of(EVERY) {
                history.marks.push(history.mesh.clone());
            }
        }
        Ok(history)
    }
}

/// FNV-1a (64 bits) of the mesh's saved text.
pub fn mesh_hash(mesh: &Mesh) -> u64 {
    mesh.to_text()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}
