//! Languages the editor knows: how a file's name picks one, its comment
//! tokens, and how it indents.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    Rust,
    JavaScript,
    Jsx,
    TypeScript,
    Tsx,
    Python,
    Json,
    Toml,
    Markdown,
    Html,
    Css,
    Bash,
    Go,
    // Known by name and comments, drawn without colours.
    C,
    Cpp,
    CSharp,
    Java,
    Yaml,
    PowerShell,
    Batch,
    Sql,
    Xml,
    Ini,
    PlainText,
}

impl Lang {
    /// Every language, in the order the language picker lists them.
    pub const ALL: [Lang; 24] = [
        Lang::PlainText,
        Lang::Bash,
        Lang::Batch,
        Lang::C,
        Lang::Cpp,
        Lang::CSharp,
        Lang::Css,
        Lang::Go,
        Lang::Html,
        Lang::Ini,
        Lang::Java,
        Lang::JavaScript,
        Lang::Jsx,
        Lang::Json,
        Lang::Markdown,
        Lang::PowerShell,
        Lang::Python,
        Lang::Rust,
        Lang::Sql,
        Lang::Toml,
        Lang::TypeScript,
        Lang::Tsx,
        Lang::Xml,
        Lang::Yaml,
    ];

    /// The language for a file name (by extension or well-known name).
    pub fn from_path(path: &str) -> Lang {
        let name = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match name.as_str() {
            "cargo.lock" | "pipfile" | "poetry.lock" => return Lang::Toml,
            "makefile" | "dockerfile" | ".bashrc" | ".zshrc" | ".profile" | ".bash_profile" => {
                return Lang::Bash;
            }
            ".gitignore" | ".gitattributes" | ".editorconfig" | ".npmrc" | ".env" => {
                return Lang::Ini;
            }
            _ => {}
        }
        let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        match ext {
            "rs" => Lang::Rust,
            "js" | "mjs" | "cjs" => Lang::JavaScript,
            "jsx" => Lang::Jsx,
            "ts" | "mts" | "cts" => Lang::TypeScript,
            "tsx" => Lang::Tsx,
            "py" | "pyw" | "pyi" => Lang::Python,
            "json" | "jsonc" | "json5" | "webmanifest" => Lang::Json,
            "toml" => Lang::Toml,
            "md" | "markdown" | "mdx" => Lang::Markdown,
            "html" | "htm" | "xhtml" | "vue" | "svelte" => Lang::Html,
            "css" | "scss" | "less" => Lang::Css,
            "sh" | "bash" | "zsh" => Lang::Bash,
            "go" => Lang::Go,
            "c" | "h" => Lang::C,
            "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => Lang::Cpp,
            "cs" => Lang::CSharp,
            "java" | "kt" | "kts" => Lang::Java,
            "yml" | "yaml" => Lang::Yaml,
            "ps1" | "psm1" | "psd1" => Lang::PowerShell,
            "bat" | "cmd" => Lang::Batch,
            "sql" => Lang::Sql,
            "xml" | "svg" | "xaml" | "csproj" | "props" | "targets" | "plist" => Lang::Xml,
            "ini" | "cfg" | "conf" | "properties" | "env" => Lang::Ini,
            _ => Lang::PlainText,
        }
    }

    /// The name shown in the status bar.
    pub const fn name(self) -> &'static str {
        match self {
            Lang::Rust => "Rust",
            Lang::JavaScript => "JavaScript",
            Lang::Jsx => "JavaScript JSX",
            Lang::TypeScript => "TypeScript",
            Lang::Tsx => "TypeScript JSX",
            Lang::Python => "Python",
            Lang::Json => "JSON",
            Lang::Toml => "TOML",
            Lang::Markdown => "Markdown",
            Lang::Html => "HTML",
            Lang::Css => "CSS",
            Lang::Bash => "Shell Script",
            Lang::Go => "Go",
            Lang::C => "C",
            Lang::Cpp => "C++",
            Lang::CSharp => "C#",
            Lang::Java => "Java",
            Lang::Yaml => "YAML",
            Lang::PowerShell => "PowerShell",
            Lang::Batch => "Batch",
            Lang::Sql => "SQL",
            Lang::Xml => "XML",
            Lang::Ini => "Properties",
            Lang::PlainText => "Plain Text",
        }
    }

    /// The line comment token, or the block comment pair for languages
    /// without one (HTML, CSS, Markdown).
    pub const fn comment(self) -> Comment {
        match self {
            Lang::Rust
            | Lang::JavaScript
            | Lang::Jsx
            | Lang::TypeScript
            | Lang::Tsx
            | Lang::Go
            | Lang::C
            | Lang::Cpp
            | Lang::CSharp
            | Lang::Java
            | Lang::Json => Comment::Line("//"),
            Lang::Python
            | Lang::Toml
            | Lang::Bash
            | Lang::Yaml
            | Lang::PowerShell
            | Lang::Ini
            | Lang::PlainText => Comment::Line("#"),
            Lang::Sql => Comment::Line("--"),
            Lang::Batch => Comment::Line("REM"),
            Lang::Html | Lang::Markdown | Lang::Xml => Comment::Block("<!--", "-->"),
            Lang::Css => Comment::Block("/*", "*/"),
        }
    }

    /// Text for people: the rows of a long paragraph stand below each other.
    /// In code they stand a step further right than the line begins.
    pub const fn is_prose(self) -> bool {
        matches!(self, Lang::Markdown | Lang::PlainText)
    }

    /// Whether Enter after a trailing `:` indents the next line.
    pub const fn indents_after_colon(self) -> bool {
        matches!(self, Lang::Python | Lang::Yaml)
    }
}

/// How a language comments out a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comment {
    Line(&'static str),
    Block(&'static str, &'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_from_names() {
        assert_eq!(Lang::from_path("src/main.rs"), Lang::Rust);
        assert_eq!(Lang::from_path("a/b/App.TSX"), Lang::Tsx);
        assert_eq!(Lang::from_path("Cargo.lock"), Lang::Toml);
        assert_eq!(Lang::from_path("Makefile"), Lang::Bash);
        assert_eq!(Lang::from_path("notes"), Lang::PlainText);
        assert_eq!(Lang::from_path("x.py"), Lang::Python);
        assert!(Lang::Python.indents_after_colon());
        assert!(!Lang::Rust.indents_after_colon());
    }
}
