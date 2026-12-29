//! Type checking scripts (engine plan G2.9, §5.5; decision G0.6): the
//! native TypeScript 7 checker (`tsc.exe`, Apache-2.0) bundled with Bhippi
//! checks `scripts/` and `tests/` against the generated `engine.d.ts`,
//! strict, without Node. Each error comes back in the §6.2 format, with the
//! checker's own "Did you mean …?" as `did_you_mean`.

use std::path::{Path, PathBuf};
use std::process::Command;

use bhippi_engine::script::dts::engine_dts;
use bhippi_engine::world::{EngineError, Registry};

/// The checker: `BHIPPI_TSC`, else the one embedded in Bhippi (unpacked
/// on first use, see [`crate::tools`]), else `tools\tsc.exe` or `tsc.exe`
/// beside the running program.
pub fn find_tsc() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BHIPPI_TSC").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    if let Ok(Some(p)) = crate::tools::ensure_tsc() {
        return Some(p);
    }
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [dir.join("tools").join("tsc.exe"), dir.join("tsc.exe")].into_iter().find(|p| p.is_file())
}

/// Writes the checker's setup into `<project>/.bhippi/`: `tsconfig.json`
/// and `types/engine.d.ts`.
pub fn write_setup(project: &Path, registry: &Registry) -> Result<PathBuf, EngineError> {
    let dir = project.join(".bhippi");
    let io = |e: std::io::Error| {
        EngineError::new("write_failed", dir.display().to_string(), e.to_string())
    };
    std::fs::create_dir_all(dir.join("types")).map_err(io)?;
    std::fs::write(dir.join("types").join("engine.d.ts"), engine_dts(registry)).map_err(io)?;
    let config = serde_json::json!({
        "compilerOptions": {
            "strict": true,
            "noEmit": true,
            "target": "es2022",
            "lib": ["es2022"],
            "module": "es2022",
            "moduleResolution": "bundler",
            "allowImportingTsExtensions": true,
            "resolveJsonModule": true,
            "allowJs": true,
            "skipLibCheck": true,
            "types": []
        },
        "include": ["../scripts/**/*.ts", "../tests/**/*.ts", "types/engine.d.ts"]
    });
    let path = dir.join("tsconfig.json");
    std::fs::write(&path, serde_json::to_string_pretty(&config).expect("json")).map_err(io)?;
    Ok(path)
}

/// Checks the project's scripts. `Ok(errors)`: empty when they type-check.
pub fn check(
    project: &Path,
    registry: &Registry,
    tsc: Option<&Path>,
) -> Result<Vec<EngineError>, EngineError> {
    let tsc = tsc.map(Path::to_path_buf).or_else(find_tsc).ok_or_else(|| {
        EngineError::new("tsc_missing", "tools/tsc.exe", "The TypeScript checker is not installed with Bhippi.")
            .fix("Reinstall Bhippi (the installer puts tools\\tsc.exe beside it), or set BHIPPI_TSC to a tsc.exe.")
    })?;
    let config = write_setup(project, registry)?;
    let mut command = Command::new(&tsc);
    command.arg("-p").arg(&config).arg("--pretty").arg("false").current_dir(project);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    let out = command.output().map_err(|e| {
        EngineError::new(
            "tsc_failed",
            tsc.display().to_string(),
            format!("Could not run the checker: {e}."),
        )
    })?;
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    let errors = parse_output(project, &text);
    if errors.is_empty() && !out.status.success() {
        return Err(EngineError::new(
            "tsc_failed",
            tsc.display().to_string(),
            text.trim().to_string(),
        ));
    }
    Ok(errors)
}

/// The checker's lines (`path(line,col): error TS1234: message`) as errors,
/// with paths relative to the project.
/// The engine API scripts call (`engine.<name>`).
const ENGINE_API: [&str; 10] =
    ["get", "set", "spawn", "despawn", "find", "input", "log", "time", "clock", "frame"];

/// When the checker suggests nothing for "Property 'x' does not exist",
/// the closest engine API name.
fn own_suggestion(message: &str) -> Vec<String> {
    let Some(name) = message.strip_prefix("Property '").and_then(|r| r.split('\'').next()) else {
        return Vec::new();
    };
    if !message.contains("does not exist") {
        return Vec::new();
    }
    bhippi_engine::world::did_you_mean(name, ENGINE_API)
}

pub fn parse_output(project: &Path, text: &str) -> Vec<EngineError> {
    let root = project.to_string_lossy().replace('\\', "/");
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((place, rest)) = line.split_once("): error ") else { continue };
        let Some((path, pos)) = place.rsplit_once('(') else { continue };
        let Some((line_no, col)) = pos.split_once(',') else { continue };
        let mut path = path.trim().replace('\\', "/");
        if let Some(stripped) = path.strip_prefix(&format!("{root}/")) {
            path = stripped.to_string();
        }
        while let Some(stripped) = path.strip_prefix("../") {
            path = stripped.to_string();
        }
        let (code, message) = rest.split_once(": ").unwrap_or(("TS", rest));
        let suggestion = message
            .split("Did you mean '")
            .nth(1)
            .and_then(|s| s.split('\'').next())
            .map(|s| vec![s.to_string()])
            .unwrap_or_else(|| own_suggestion(message));
        out.push(
            EngineError::new(
                "type_error",
                format!("{path}:{line_no}:{col}"),
                format!("{message} ({code})"),
            )
            .suggest(suggestion)
            .fix(
                "Fix the type at that line; engine.d.ts lists every component and the engine API.",
            ),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checker_lines_become_actionable_errors() {
        let project = Path::new("C:/games/run");
        let text = "C:/games/run/scripts/coin.ts(12,7): error TS2551: Property 'velocty' does not exist on type 'Body'. Did you mean 'velocity'?\n\
                    ../scripts/hud.ts(3,1): error TS2304: Cannot find name 'enginee'.\n\
                    Found 2 errors.";
        let errors = parse_output(project, text);
        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0].code, "type_error");
        assert_eq!(errors[0].location, "scripts/coin.ts:12:7");
        assert_eq!(errors[0].did_you_mean, vec!["velocity"]);
        assert!(errors[0].message.contains("TS2551"));
        assert_eq!(errors[1].location, "scripts/hud.ts:3:1");
        assert!(errors[1].did_you_mean.is_empty());
    }

    #[test]
    fn a_missing_checker_says_how_to_get_it() {
        let dir = std::env::temp_dir().join(format!("bhippi-tsc-missing-{}", std::process::id()));
        let e = check(&dir, &Registry::new(), Some(Path::new("Z:/no/such/tsc.exe"))).unwrap_err();
        assert_eq!(e.code, "tsc_failed");
        std::fs::remove_dir_all(dir).ok();
    }

    /// With the bundled checker present: a clean script passes and a typo
    /// is caught with its suggestion (skipped when tsc.exe is not here).
    #[test]
    fn the_real_checker_catches_a_typo() {
        let Some(tsc) = find_tsc() else {
            eprintln!("tsc.exe not found (BHIPPI_TSC): skipped");
            return;
        };
        let dir = std::env::temp_dir().join(format!("bhippi-tsc-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(
            dir.join("scripts/ok.ts"),
            "export function onUpdate(state: { id: number }, dt: number) { const t = engine.get(state.id, \"transform\"); if (t) { t.translation = [1, 2, 3]; engine.set(state.id, \"transform\", t); } }\n",
        )
        .unwrap();
        assert!(check(&dir, &Registry::new(), Some(&tsc)).unwrap().is_empty());
        std::fs::write(
            dir.join("scripts/bad.ts"),
            "export function onUpdate() { engine.lgo(\"x\"); }\n",
        )
        .unwrap();
        let errors = check(&dir, &Registry::new(), Some(&tsc)).unwrap();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].location, "scripts/bad.ts:1:37");
        assert_eq!(errors[0].did_you_mean, vec!["log"]);
        std::fs::remove_dir_all(dir).ok();
    }
}
