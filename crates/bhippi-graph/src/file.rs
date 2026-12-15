//! Graphs on disk: which files they are, reading, writing, and the folder
//! their image paths start from.

use std::path::{Path, PathBuf};

use crate::graph::{Graph, GraphError};

/// The end of a graph file's name.
pub const SUFFIX: &str = ".graph.json";

/// Whether a path names a graph file.
pub fn is_graph_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.len() > SUFFIX.len() && n.to_ascii_lowercase().ends_with(SUFFIX))
}

/// Reads and checks a graph file.
pub fn load(path: &Path) -> Result<Graph, GraphError> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        GraphError::new("read_failed", path.display().to_string(), e.to_string())
            .fix("Give the path of a *.graph.json file that exists.")
    })?;
    Graph::from_json(&text)
}

/// Writes a graph, making its folder; the old file stays whole if writing
/// fails (it is replaced in one step).
pub fn save(path: &Path, graph: &Graph) -> Result<(), GraphError> {
    let fail = |e: std::io::Error| {
        GraphError::new("write_failed", path.display().to_string(), e.to_string())
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&temp, graph.to_json()).map_err(fail)?;
    std::fs::rename(&temp, path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        fail(e)
    })
}

/// The folder a graph's image paths start from: the game project's root
/// (the nearest folder above with a `game.json`), else the graph's folder.
pub fn base_dir_for(path: &Path) -> PathBuf {
    let own = path.parent().unwrap_or(Path::new("."));
    own.ancestors().find(|d| d.join("game.json").is_file()).unwrap_or(own).to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphs_are_saved_read_back_and_find_their_project() {
        let root = std::env::temp_dir().join(format!("bhippi-graph-file-{}", std::process::id()));
        let file = root.join("graphs/ground.graph.json");
        let g = crate::recipes::ground();
        save(&file, &g).unwrap();
        save(&file, &g).unwrap();
        assert_eq!(load(&file).unwrap(), g);
        assert_eq!(std::fs::read_dir(root.join("graphs")).unwrap().count(), 1, "no temp file left");
        assert_eq!(base_dir_for(&file), root.join("graphs"));
        std::fs::write(root.join("game.json"), "{}").unwrap();
        assert_eq!(base_dir_for(&file), root);
        assert_eq!(load(&root.join("no.graph.json")).unwrap_err().code, "read_failed");
        assert!(is_graph_file(&file) && !is_graph_file(Path::new("graph.json")));
        let _ = std::fs::remove_dir_all(root);
    }
}
