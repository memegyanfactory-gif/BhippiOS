//! One graph being edited by hand: commands with undo and redo. The node
//! editor is a view of this; it changes a graph in no other way.

use crate::commands::{GraphChange, GraphCommand, apply_all};
use crate::graph::{Graph, GraphError};

/// Steps that can be undone.
const DEPTH: usize = 200;

#[derive(Debug, Clone)]
pub struct Session {
    graph: Graph,
    undo: Vec<Graph>,
    redo: Vec<Graph>,
}

impl Session {
    pub fn new(graph: Graph) -> Self {
        Self { graph, undo: Vec::new(), redo: Vec::new() }
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// Runs commands as one step: all or none.
    pub fn run(&mut self, cmds: &[GraphCommand]) -> Result<Vec<GraphChange>, GraphError> {
        let mut next = self.graph.clone();
        let changes = apply_all(&mut next, cmds)?;
        self.replace(next);
        Ok(changes)
    }

    /// Takes a graph changed elsewhere (an agent wrote the file) as one
    /// step that can be undone. False when it is the same graph.
    pub fn replace(&mut self, next: Graph) -> bool {
        if next == self.graph {
            return false;
        }
        self.undo.push(std::mem::replace(&mut self.graph, next));
        if self.undo.len() > DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(g) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.graph, g));
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(g) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.graph, g));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_undo_and_redo_and_a_refused_one_leaves_no_step() {
        let first = crate::recipes::ground();
        let mut s = Session::new(first.clone());
        let remove = |n: &str| [GraphCommand::RemoveNode { node: n.into() }];
        assert!(s.run(&remove("nobody")).is_err());
        assert!(!s.can_undo());
        s.run(&remove("sand")).unwrap();
        let second = s.graph().clone();
        assert!(s.undo());
        assert_eq!(s.graph(), &first);
        assert!(s.redo());
        assert_eq!(s.graph(), &second);
        assert!(s.undo() && s.can_redo());
        s.run(&remove("gravel")).unwrap();
        assert!(!s.can_redo(), "a new edit drops what was undone");
        assert!(!s.replace(s.graph().clone()), "the same graph is no step");
        let link = s.graph().links[0].clone();
        let steps = s.undo.len();
        s.run(&[GraphCommand::Connect { from: link.from, to: link.to }]).unwrap();
        assert_eq!(s.undo.len(), steps, "linking what is linked is no step");
    }
}
