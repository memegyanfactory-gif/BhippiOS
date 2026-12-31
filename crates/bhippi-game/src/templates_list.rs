// The game templates (engine plan G2.23): small, playable starting projects
// (3D runner, 3D physics puzzle, 2D platformer, 2D top-down), each with its
// scripts, HUD, a passing test and a docs page. 2D pictures are drawn here,
// so the repository holds no binary art.

/// A template: its key, name, one line, whether it is 2D, and its files.
pub struct Template {
    pub key: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub two_d: bool,
    pub files: &'static [(&'static str, &'static str)],
}

pub const ALL: [Template; 6] = [
    Template {
        key: "daylight",
        name: "Daylight",
        about: "Open ground, warm sunlight and a camera. Drag in your first model from Library.",
        two_d: false,
        files: &[
            ("game.json", include_str!("../templates/daylight/game.json")),
            ("scenes/main.scene.json", include_str!("../templates/daylight/scenes/main.scene.json")),
            ("docs/README.md", include_str!("../templates/daylight/docs/README.md")),
            ("scripts/camera.ts", include_str!("../templates/daylight/scripts/camera.ts")),
            ("tests/daylight.test.ts", include_str!("../templates/daylight/tests/daylight.test.ts")),
        ],
    },
    Template {
        key: "world",
        name: "Ready World",
        about: "3D: a town by the sea with harbour, airfield, traffic, night and rain. Walk, fly and ride through it.",
        two_d: false,
        files: &[
            ("docs/README.md", include_str!("../templates/world/docs/README.md")),
            ("game.json", include_str!("../templates/world/game.json")),
            ("scenes/main.scene.json", include_str!("../templates/world/scenes/main.scene.json")),
            ("scripts/world.ts", include_str!("../templates/world/scripts/world.ts")),
            ("tests/walk.test.ts", include_str!("../templates/world/tests/walk.test.ts")),
            ("ui/hud.ui.json", include_str!("../templates/world/ui/hud.ui.json")),
            ("world/town.json", include_str!("../templates/world/world/town.json")),
        ],
    },
    Template {
        key: "runner",
        name: "Runner",
        about: "3D: run forward, change lanes, jump over blocks.",
        two_d: false,
        files: &[
            ("docs/README.md", include_str!("../templates/runner/docs/README.md")),
            ("game.json", include_str!("../templates/runner/game.json")),
            ("scenes/main.scene.json", include_str!("../templates/runner/scenes/main.scene.json")),
            ("scripts/runner.ts", include_str!("../templates/runner/scripts/runner.ts")),
            ("tests/lane-change.test.ts", include_str!("../templates/runner/tests/lane-change.test.ts")),
            ("ui/hud.ui.json", include_str!("../templates/runner/ui/hud.ui.json")),
        ],
    },
    Template {
        key: "physics-puzzle",
        name: "Topple",
        about: "3D physics: slide a pusher to knock boxes off a table.",
        two_d: false,
        files: &[
            ("docs/README.md", include_str!("../templates/physics-puzzle/docs/README.md")),
            ("game.json", include_str!("../templates/physics-puzzle/game.json")),
            ("scenes/main.scene.json", include_str!("../templates/physics-puzzle/scenes/main.scene.json")),
            ("scripts/puzzle.ts", include_str!("../templates/physics-puzzle/scripts/puzzle.ts")),
            ("tests/push-boxes.test.ts", include_str!("../templates/physics-puzzle/tests/push-boxes.test.ts")),
            ("ui/hud.ui.json", include_str!("../templates/physics-puzzle/ui/hud.ui.json")),
        ],
    },
    Template {
        key: "platformer",
        name: "Platformer",
        about: "2D: run and jump across a tile level.",
        two_d: true,
        files: &[
            ("docs/README.md", include_str!("../templates/platformer/docs/README.md")),
            ("game.json", include_str!("../templates/platformer/game.json")),
            ("scenes/main.scene.json", include_str!("../templates/platformer/scenes/main.scene.json")),
            ("scripts/player.ts", include_str!("../templates/platformer/scripts/player.ts")),
            ("tests/run-right.test.ts", include_str!("../templates/platformer/tests/run-right.test.ts")),
            ("ui/hud.ui.json", include_str!("../templates/platformer/ui/hud.ui.json")),
        ],
    },
    Template {
        key: "top-down",
        name: "Coin Hunt",
        about: "2D top-down: walk around and collect coins.",
        two_d: true,
        files: &[
            ("docs/README.md", include_str!("../templates/top-down/docs/README.md")),
            ("game.json", include_str!("../templates/top-down/game.json")),
            ("scenes/main.scene.json", include_str!("../templates/top-down/scenes/main.scene.json")),
            ("scripts/coins.ts", include_str!("../templates/top-down/scripts/coins.ts")),
            ("tests/collect-coin.test.ts", include_str!("../templates/top-down/tests/collect-coin.test.ts")),
            ("ui/hud.ui.json", include_str!("../templates/top-down/ui/hud.ui.json")),
        ],
    },
];
