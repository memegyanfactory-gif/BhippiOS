//! TypeScript to JavaScript (engine plan G2.9, §5.5): `oxc` (MIT) strips
//! the types and keeps the ES module, in-process and in milliseconds, so the
//! player can load `scripts/*.ts` directly. Type errors are the checker's
//! job (`bhippi_game::typecheck`); this step reports only syntax errors,
//! with their line and column.

use std::path::Path;

use oxc_allocator::Allocator;
use oxc_codegen::Codegen;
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

/// The JavaScript of a TypeScript script. `file` names it in errors.
pub fn transpile(file: &str, source: &str) -> Result<String, EngineError> {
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
    Ok(Codegen::new().build(&program).code)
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
