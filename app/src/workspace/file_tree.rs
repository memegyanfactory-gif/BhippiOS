//! The Files pane's tree: a flat list of relative paths turned into the rows
//! on screen, given which folders are open and the filter text.

use std::collections::{BTreeMap, HashSet};

/// One folder level, built once from the file list.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Tree {
    /// Sub-folders by name, sorted case-insensitively.
    dirs: BTreeMap<SortKey, Tree>,
    /// File names, sorted case-insensitively.
    files: Vec<String>,
}

/// Case-insensitive order with the exact name as a tie-breaker.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct SortKey(String, String);

impl SortKey {
    fn new(name: &str) -> Self {
        Self(name.to_lowercase(), name.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    /// Full relative path with `/` separators.
    pub path: String,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    /// For folders: whether its children are shown below it.
    pub open: bool,
}

impl Tree {
    /// Builds the tree from relative paths (`/`-separated).
    pub fn new<'a>(paths: impl IntoIterator<Item = &'a str>) -> Self {
        let mut root = Tree::default();
        for path in paths {
            let mut parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            let Some(file) = parts.pop() else { continue };
            let mut node = &mut root;
            for dir in parts {
                node = node.dirs.entry(SortKey::new(dir)).or_default();
            }
            node.files.push(file.to_string());
        }
        root.sort();
        root
    }

    /// No files at all (a folder with nothing in it).
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.dirs.values().all(Tree::is_empty)
    }

    fn sort(&mut self) {
        self.files.sort_by_key(|f| SortKey::new(f));
        self.files.dedup();
        for dir in self.dirs.values_mut() {
            dir.sort();
        }
    }

    /// The rows to draw: folders first, then files. With a filter, only files
    /// whose path contains it (ignoring case) and the folders leading to them,
    /// all open; without one, a folder's contents show when it is in `open`.
    pub fn rows(&self, open: &HashSet<String>, filter: &str) -> Vec<TreeRow> {
        let filter = filter.trim().to_lowercase();
        let mut rows = Vec::new();
        self.push_rows("", 0, open, &filter, &mut rows);
        rows
    }

    /// Adds this level's rows; returns whether anything matched the filter.
    fn push_rows(
        &self,
        prefix: &str,
        depth: usize,
        open: &HashSet<String>,
        filter: &str,
        rows: &mut Vec<TreeRow>,
    ) -> bool {
        let mut any = false;
        for (key, dir) in &self.dirs {
            let path = join(prefix, &key.1);
            if filter.is_empty() {
                let is_open = open.contains(&path);
                rows.push(TreeRow {
                    path: path.clone(),
                    name: key.1.clone(),
                    depth,
                    is_dir: true,
                    open: is_open,
                });
                if is_open {
                    dir.push_rows(&path, depth + 1, open, filter, rows);
                }
                any = true;
            } else {
                // Only keep the folder when something inside it matches.
                let at = rows.len();
                rows.push(TreeRow {
                    path: path.clone(),
                    name: key.1.clone(),
                    depth,
                    is_dir: true,
                    open: true,
                });
                if dir.push_rows(&path, depth + 1, open, filter, rows) {
                    any = true;
                } else {
                    rows.truncate(at);
                }
            }
        }
        for name in &self.files {
            let path = join(prefix, name);
            if filter.is_empty() || path.to_lowercase().contains(filter) {
                rows.push(TreeRow { path, name: name.clone(), depth, is_dir: false, open: false });
                any = true;
            }
        }
        any
    }
}

fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() { name.to_string() } else { format!("{prefix}/{name}") }
}

/// The folders that contain `path`, outermost first: `a/b/c.rs` → `a`, `a/b`.
pub fn ancestors(path: &str) -> Vec<String> {
    let parts: Vec<&str> = path.split('/').collect();
    (1..parts.len()).map(|n| parts[..n].join("/")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Tree {
        Tree::new([
            "src/main.rs",
            "README.md",
            "src/ui/view.rs",
            "Cargo.toml",
            "assets/Logo.svg",
            "src/lib.rs",
        ])
    }

    fn names(rows: &[TreeRow]) -> Vec<String> {
        rows.iter().map(|r| format!("{}{}", "  ".repeat(r.depth), r.name)).collect()
    }

    #[test]
    fn an_empty_folder_lists_nothing() {
        assert!(Tree::new([]).is_empty());
        assert!(!tree().is_empty());
    }

    #[test]
    fn folders_first_and_closed_by_default() {
        let rows = tree().rows(&HashSet::new(), "");
        assert_eq!(names(&rows), ["assets", "src", "Cargo.toml", "README.md"]);
        assert!(rows[0].is_dir && !rows[0].open);
    }

    #[test]
    fn open_folders_show_their_contents() {
        let open = HashSet::from(["src".to_string(), "src/ui".to_string()]);
        let rows = tree().rows(&open, "");
        assert_eq!(
            names(&rows),
            [
                "assets",
                "src",
                "  ui",
                "    view.rs",
                "  lib.rs",
                "  main.rs",
                "Cargo.toml",
                "README.md"
            ]
        );
        assert_eq!(rows[3].path, "src/ui/view.rs");
        // An open folder inside a closed one stays hidden.
        let rows = tree().rows(&HashSet::from(["src/ui".to_string()]), "");
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn filter_keeps_matches_and_their_folders() {
        let rows = tree().rows(&HashSet::new(), "VIEW");
        assert_eq!(names(&rows), ["src", "  ui", "    view.rs"]);
        assert!(rows.iter().filter(|r| r.is_dir).all(|r| r.open));
        // Matches the folder part of the path too.
        assert_eq!(names(&tree().rows(&HashSet::new(), "assets/")), ["assets", "  Logo.svg"]);
        assert!(tree().rows(&HashSet::new(), "nothing").is_empty());
        assert_eq!(tree().rows(&HashSet::new(), "  ").len(), 4);
    }

    #[test]
    fn ancestors_outermost_first() {
        assert_eq!(ancestors("a/b/c.rs"), ["a", "a/b"]);
        assert!(ancestors("top.rs").is_empty());
    }
}
