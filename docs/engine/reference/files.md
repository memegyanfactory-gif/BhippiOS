# Project files

game.json                 name, dimension (2d/3d), start_scene, targets, quality, input actions
plan.json, PLAN.md        the plan ledger (write with game_plan_write; PLAN.md is generated)
scenes/*.scene.json       entities in tree order: { id, name, parent?, components { name: value } }
prefabs/*.prefab.json     reusable entity trees: one root, plain entities. A scene entity
                          { id, name, prefab: "prefabs/x.prefab.json" } is an instance; its components
                          hold only what differs on the root, overrides: { "<id in the prefab>": { … } } the rest
scripts/*.ts              TypeScript behaviours: export onStart(state) / onUpdate(state, dt)
ui/hud.ui.json            the HUD: anchored panels, text, images, buttons; scripts use engine.ui.setText(id, text),
                          engine.ui.setVisible(id, bool), engine.ui.clicked(id); a button's on_click
                          "scripts/<file>.ts#<fn>" calls that export with the script's state
materials/*.material.json surface looks
graphs/*.graph.json       node graphs: meshes, scatter, textures, materials (topic `graphs`)
assets/                   pictures, models, sounds (lowercase-hyphenated names)
tests/*.test.ts           acceptance tests (locked once the user approves them)
docs/                     one page per system you touch

Names: lowercase, hyphenated, no spaces. Every file has a version and validates (game_validate).
