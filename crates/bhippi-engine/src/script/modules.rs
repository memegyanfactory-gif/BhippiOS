//! What scripts import from each other: `import { lap } from "./track"`
//! finds `scripts/track.ts` (also `.js` libraries and `.json` data), once,
//! so everybody who imports a file shares it. A changed file runs again
//! together with everybody who uses it.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::rc::Rc;

use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{Ctx, Error, Module};

use super::transpile::{Js, transpile_mapped};
use crate::world::EngineError;

/// Reads a project file as JavaScript; `None` when it is not there.
pub type Reader = Box<dyn Fn(&str) -> Option<Result<Js, EngineError>>>;

/// Reads scripts, libraries and data from a project's folder, and nothing
/// outside it.
pub fn project_reader(project: &Path) -> Reader {
    let root = project.to_path_buf();
    Box::new(move |file| {
        let path = root.join(file);
        if !path.is_file() {
            return None;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => return Some(Err(EngineError::new("read_failed", file, e.to_string()))),
        };
        Some(read_as_js(file, &text))
    })
}

fn read_as_js(file: &str, text: &str) -> Result<Js, EngineError> {
    match file.rsplit('.').next() {
        Some("ts") => transpile_mapped(file, text),
        Some("json") => match serde_json::from_str::<serde_json::Value>(text) {
            Ok(value) => Ok(Js::plain(format!("export default {value};"))),
            Err(e) => Err(EngineError::new(
                "bad_json",
                format!("{file}:{}:{}", e.line(), e.column()),
                e.to_string(),
            )
            .fix("Correct the JSON at that line.")),
        },
        _ => Ok(Js::plain(text)),
    }
}

struct Known {
    version: u32,
    js: Rc<Js>,
}

#[derive(Default)]
struct Inner {
    reader: Option<Reader>,
    known: HashMap<String, Known>,
    /// Who imports what.
    uses: HashMap<String, BTreeSet<String>>,
    /// The first thing that went wrong while importing.
    error: Option<EngineError>,
}

/// The modules of one game, shared by the host and QuickJS.
#[derive(Clone, Default)]
pub(super) struct Modules(Rc<RefCell<Inner>>);

/// `scripts/a.ts?v=2` without its version.
fn bare(name: &str) -> &str {
    name.split_once("?v=").map_or(name, |(file, _)| file)
}

/// `path` from the project's root; `None` when it leaves the project.
fn inside(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p if p.contains([':', '\\']) => return None,
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// The files an import may mean, the likeliest first.
fn candidates(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    if [".ts", ".js", ".mjs", ".json"].iter().any(|x| path.ends_with(x)) {
        out.push(path.to_string());
    }
    if let Some(stem) = path.strip_suffix(".js") {
        out.push(format!("{stem}.ts"));
    }
    out.extend(
        [".ts", ".js", ".mjs", ".json", "/index.ts", "/index.js"].map(|x| format!("{path}{x}")),
    );
    out
}

impl Modules {
    pub fn set_reader(&self, reader: Reader) {
        self.0.borrow_mut().reader = Some(reader);
    }

    /// Takes new code for `file`. Returns the module's name, and who has to
    /// run again because they use it. `again`: also when nothing changed.
    pub fn put(&self, file: &str, js: Js, again: bool) -> (String, BTreeSet<String>) {
        let mut inner = self.0.borrow_mut();
        inner.error = None;
        if !again && let Some(k) = inner.known.get(file).filter(|k| k.js.code == js.code) {
            return (format!("{file}?v={}", k.version), BTreeSet::new());
        }
        let version = inner.known.get(file).map_or(1, |k| k.version + 1);
        inner.known.insert(file.to_string(), Known { version, js: Rc::new(js) });
        let mut users = BTreeSet::new();
        let mut look = vec![file.to_string()];
        while let Some(f) = look.pop() {
            let more: Vec<String> =
                inner.uses.iter().filter(|(_, u)| u.contains(&f)).map(|(i, _)| i.clone()).collect();
            for user in more {
                if user != file && users.insert(user.clone()) {
                    look.push(user);
                }
            }
        }
        for user in &users {
            if let Some(k) = inner.known.get_mut(user) {
                k.version += 1;
            }
        }
        inner.uses.retain(|user, _| user != file && !users.contains(user));
        (format!("{file}?v={version}"), users)
    }

    /// The module name of a file that is known.
    pub fn name(&self, file: &str) -> Option<String> {
        self.0.borrow().known.get(file).map(|k| format!("{file}?v={}", k.version))
    }

    pub fn take_error(&self) -> Option<EngineError> {
        self.0.borrow_mut().error.take()
    }

    /// `scripts/a.ts?v=2:11:4` as the place in the file somebody wrote.
    pub fn place(&self, place: &str) -> String {
        let Some((file, rest)) = place.split_once("?v=") else { return place.to_string() };
        let mut numbers = rest.split(':').skip(1).map_while(|n| n.parse::<u32>().ok());
        let Some(line) = numbers.next() else { return file.to_string() };
        let col = numbers.next();
        let written =
            self.0.borrow().known.get(file).and_then(|k| k.js.written_at(line, col.unwrap_or(1)));
        match (written, col) {
            (Some((l, c)), Some(_)) => format!("{file}:{l}:{c}"),
            (Some((l, _)), None) => format!("{file}:{l}"),
            (None, Some(c)) => format!("{file}:{line}:{c}"),
            (None, None) => format!("{file}:{line}"),
        }
    }

    fn find(&self, base: &str, name: &str) -> Result<String, EngineError> {
        if name.contains("?v=") {
            return Ok(name.to_string());
        }
        let from = bare(base);
        let relative = name.starts_with("./") || name.starts_with("../");
        let path = if relative {
            let folder = from.rsplit_once('/').map_or("", |(f, _)| f);
            inside(&format!("{folder}/{name}"))
        } else {
            inside(name)
        };
        let mut inner = self.0.borrow_mut();
        let tried = path.as_deref().map(candidates).unwrap_or_default();
        for file in &tried {
            if !inner.known.contains_key(file) {
                match inner.reader.as_ref().and_then(|read| read(file)) {
                    None => continue,
                    Some(js) => {
                        let known = Known { version: 1, js: Rc::new(js?) };
                        inner.known.insert(file.clone(), known);
                    }
                }
            }
            inner.uses.entry(from.to_string()).or_default().insert(file.clone());
            let version = inner.known[file].version;
            return Ok(format!("{file}?v={version}"));
        }
        let what = match (&path, relative) {
            (None, _) => format!("'{name}' lies outside the project."),
            (Some(_), false) => format!("'{name}' is not a file of this project."),
            (Some(_), true) => format!("'{name}' is not there (looked for {}).", tried.join(", ")),
        };
        let fix = if relative {
            "Write the file, or correct the path; it starts at the folder of the script that imports."
        } else {
            "Import the project's own files by path (\"./track\"). A library goes into scripts/ as one .js file."
        };
        Err(EngineError::new("import_failed", from, what).fix(fix))
    }

    fn keep(&self, error: EngineError) {
        self.0.borrow_mut().error.get_or_insert(error);
    }
}

impl Resolver for Modules {
    fn resolve<'js>(
        &mut self,
        _: &Ctx<'js>,
        base: &str,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        self.find(base, name).map_err(|e| {
            let error = Error::new_resolving_message(base, name, e.message.clone());
            self.keep(e);
            error
        })
    }
}

impl Loader for Modules {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        let js = self.0.borrow().known.get(bare(name)).map(|k| k.js.clone());
        let js = js.ok_or_else(|| Error::new_loading(name))?;
        Module::declare(ctx.clone(), name, js.code.as_str())
    }
}
