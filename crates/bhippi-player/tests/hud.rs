//! The HUD through a running game (engine plan G2.12): `engine.ui.*` from a
//! script changes what the renderer draws, and a click on a button reaches
//! the script (its `on_click` handler and `engine.ui.clicked`).

use std::path::{Path, PathBuf};

use bhippi_engine::files::kinds::Dimension;
use bhippi_engine::input::ActionMap;
use bhippi_engine::render::GameRenderer;
use bhippi_engine::world::World;
use bhippi_player::runtime::Runtime;

const SIZE: (u32, u32) = (200, 120);

fn project(tag: &str, script: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("bhippi-hud-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let write = |path: &str, text: &str| {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    write(
        "ui/hud.ui.json",
        r#"{ "version": 1, "root": { "id": "root", "kind": "panel", "anchor": "stretch", "color": [0, 0, 0, 1], "children": [
            { "id": "score", "kind": "text", "anchor": "top-left", "offset": [8, 8], "text": "", "font_size": 24 },
            { "id": "pause", "kind": "button", "anchor": "bottom-right", "offset": [8, 8], "size": [80, 32],
              "text": "Pause", "on_click": "scripts/hud.ts#pause" } ] } }"#,
    );
    write("scripts/hud.ts", script);
    root
}

fn start(root: &Path) -> (Runtime, bhippi_engine::world::Registry) {
    let registry = bhippi_engine::registry();
    let rt = Runtime::start(root, World::new(), 1, Dimension::ThreeD, ActionMap::default(), false)
        .expect("the game starts");
    (rt, registry)
}

/// Bright pixels (text ink) in the rectangle x, y, w, h.
fn ink(f: &bhippi_engine::render::Frame, r: [u32; 4]) -> usize {
    let mut n = 0;
    for y in r[1]..r[1] + r[3] {
        for x in r[0]..r[0] + r[2] {
            let i = ((y * f.width + x) * 4) as usize;
            if f.bgra[i] > 128 && f.bgra[i + 1] > 128 && f.bgra[i + 2] > 128 {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn engine_ui_set_text_changes_what_is_drawn() {
    let root = project(
        "text",
        r#"export function onUpdate(state: { n?: number }) {
  state.n = (state.n ?? 0) + 1;
  if (state.n === 2) engine.ui.setText("score", "Score: 120");
  if (state.n === 3) engine.ui.setVisible("score", false);
}
"#,
    );
    let (mut rt, reg) = start(&root);
    let mut r = match GameRenderer::new(&root) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("no graphics adapter ({e}): skipped");
            return;
        }
    };
    let score_box = [0, 0, 130, 40];
    rt.step(&reg, 1, vec![], vec![]).unwrap();
    let before = rt.draw(&mut r, SIZE).unwrap();
    assert_eq!(ink(&before, score_box), 0, "no score text yet");
    rt.step(&reg, 1, vec![], vec![]).unwrap();
    let layout = rt.hud_layout(SIZE);
    let score = layout.iter().find(|p| p.id == "score").unwrap();
    assert_eq!(score.text.as_deref(), Some("Score: 120"));
    assert!(score.rect[2] > 60.0 && score.rect[2] < 130.0, "measured with the font: {:?}", score);
    let after = rt.draw(&mut r, SIZE).unwrap();
    let drawn = ink(&after, score_box);
    assert!(drawn > 60, "the new text is drawn: {drawn} bright pixels");
    // The button's label is drawn too, inside the button.
    assert!(ink(&after, [112, 80, 80, 32]) > 20, "the Pause label");
    rt.step(&reg, 1, vec![], vec![]).unwrap();
    let hidden = rt.draw(&mut r, SIZE).unwrap();
    assert_eq!(ink(&hidden, score_box), 0, "setVisible(false) hides it");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_button_click_reaches_the_script() {
    let root = project(
        "click",
        r#"export function pause(state: { paused?: boolean }) {
  state.paused = !state.paused;
  engine.ui.setText("pause", state.paused ? "Resume" : "Pause");
}
export function onUpdate(state: { paused?: boolean }) {
  if (engine.ui.clicked("pause")) engine.log("clicked; paused " + state.paused);
}
"#,
    );
    let (mut rt, reg) = start(&root);
    // The Pause button sits at the bottom-right: 200−8−80 = 112 .. 192, 120−8−32 = 80 .. 112.
    assert!(rt.pointer([150.0, 95.0], Some(true), SIZE), "the HUD takes the press");
    assert!(rt.pointer([152.0, 96.0], Some(false), SIZE), "and the release");
    let (logs, _) = rt.step(&reg, 1, vec![], vec![]).unwrap();
    assert_eq!(logs, vec!["clicked; paused true".to_string()]);
    let pause = rt.hud_layout(SIZE).into_iter().find(|p| p.id == "pause").unwrap();
    assert_eq!(pause.text.as_deref(), Some("Resume"));
    // A click elsewhere goes to the game, not the HUD.
    assert!(!rt.pointer([20.0, 100.0], Some(true), SIZE));
    let (logs, _) = rt.step(&reg, 1, vec![], vec![]).unwrap();
    assert!(logs.is_empty());
    std::fs::remove_dir_all(&root).ok();
}
