//! TypeScript to JavaScript (engine plan G2.9, §5.5): `oxc` (MIT) strips
//! the types and keeps the ES module, in-process and in milliseconds, so the
//! player can load `scripts/*.ts` directly. Type errors are the checker's
//! job (`bhippi_game::typecheck`); this step reports only syntax errors,
//! with their line and column.

use std::path::Path;

use oxc_allocator::Allocator;
use oxc_codegen::{Codegen, CodegenOptions};
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer};

use crate::world::EngineError;

/// Line and column (from 1) of a byte offset.
fn line_col(source: &str, offset: usize) -> (usize, usize) {
    let before = &source[..offset.min(source.len())];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, col)
}

/// JavaScript, and where each part of it stands in the file it was made from.
#[derive(Debug, Default)]
pub struct Js {
    pub code: String,
    /// (line, column) here and there, all from 0, in the code's order.
    places: Vec<[u32; 4]>,
}

impl Js {
    /// Code that runs as it was written.
    pub fn plain(code: impl Into<String>) -> Self {
        Self { code: code.into(), places: Vec::new() }
    }

    /// The line and column (from 1) in the written file.
    pub fn written_at(&self, line: u32, col: u32) -> Option<(u32, u32)> {
        let (line, col) = (line.checked_sub(1)?, col.saturating_sub(1));
        let after = self.places.partition_point(|p| (p[0], p[1]) <= (line, col));
        let before = after.checked_sub(1).map(|i| self.places[i]).filter(|p| p[0] == line);
        let p = before.or_else(|| self.places.get(after).copied().filter(|p| p[0] == line))?;
        Some((p[2] + 1, p[3] + 1))
    }
}

/// The JavaScript of a TypeScript script. `file` names it in errors.
pub fn transpile(file: &str, source: &str) -> Result<String, EngineError> {
    transpile_mapped(file, source).map(|js| js.code)
}

/// The same, with the places errors are told by.
pub fn transpile_mapped(file: &str, source: &str) -> Result<Js, EngineError> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    if let Some(d) = parsed.diagnostics.iter().next() {
        let offset = d.labels.first().map_or(0, |l| l.offset() as usize);
        let (line, col) = line_col(source, offset);
        return Err(EngineError::new(
            "script_syntax",
            format!("{file}:{line}:{col}"),
            d.message.to_string(),
        )
        .fix("Fix the syntax at that line; the script reloads when saved."));
    }
    let mut program = parsed.program;
    let scoping = SemanticBuilder::new().build(&program).semantic.into_scoping();
    let transformed = Transformer::new(&allocator, Path::new(file), &TransformOptions::default())
        .build_with_scoping(scoping, &mut program);
    if let Some(d) = transformed.diagnostics.iter().next() {
        let offset = d.labels.first().map_or(0, |l| l.offset() as usize);
        let (line, col) = line_col(source, offset);
        return Err(EngineError::new(
            "script_syntax",
            format!("{file}:{line}:{col}"),
            d.message.to_string(),
        ));
    }
    let options = CodegenOptions { source_map_path: Some(file.into()), ..Default::default() };
    let made = Codegen::new().with_options(options).build(&program);
    let places = made.map.map_or_else(Vec::new, |map| {
        map.get_tokens()
            .filter(|t| t.get_source_id().is_some())
            .map(|t| [t.get_dst_line(), t.get_dst_col(), t.get_src_line(), t.get_src_col()])
            .collect()
    });
    Ok(Js { code: made.code, places })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_are_stripped_and_the_module_kept() {
        let ts = r#"
interface Mover { speed: number }
type Id = number;
export function onUpdate(state: Mover & { id?: Id }, dt: number): void {
  const step: number = state.speed * dt;
  engine.log(`moved ${step}`);
}
export const name = "mover" as const;
"#;
        let js = transpile("scripts/mover.ts", ts).unwrap();
        assert!(js.contains("export function onUpdate(state, dt)"), "{js}");
        assert!(!js.contains("interface") && !js.contains(": number"), "{js}");
        assert!(js.contains("export const name"), "{js}");
    }

    #[test]
    fn syntax_errors_name_the_line_and_column() {
        let e = transpile("scripts/bad.ts", "export function f() {\n  let x = ;\n}\n").unwrap_err();
        assert_eq!(e.code, "script_syntax");
        assert!(e.location.starts_with("scripts/bad.ts:2:"), "{}", e.location);
    }

    /// The transpiled script runs in the host.
    #[test]
    fn transpiled_scripts_run() {
        let js = transpile(
            "scripts/t.ts",
            "export function onUpdate(_s: object, dt: number) { engine.log(String(dt > 0)); }",
        )
        .unwrap();
        let mut host = super::super::ScriptHost::new(1).unwrap();
        host.load("scripts/t.ts", &js).unwrap();
        let mut w = crate::world::World::new();
        let logs = host
            .update(&mut w, &crate::world::Registry::new(), &Default::default(), 0.016)
            .unwrap();
        assert_eq!(logs, vec!["true".to_string()]);
    }
}
