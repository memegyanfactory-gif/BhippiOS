# Project files

game.json                 name, dimension (2d/3d), start_scene, targets, quality, input actions
plan.json, PLAN.md        the plan ledger (write with game_plan_write; PLAN.md is generated)
scenes/*.scene.json       entities in tree order: { id, name, parent?, components { name: value } }
prefabs/*.prefab.json     reusable entity trees
scripts/*.ts              TypeScript behaviours: export onStart(state) / onUpdate(state, dt)
ui/hud.ui.json            the HUD: anchored panels, text, images, buttons (a click fires action ui:<id>)
materials/*.material.json surface looks
assets/                   pictures, models, sounds (lowercase-hyphenated names)
tests/*.test.ts           acceptance tests (locked once the user approves them)
docs/                     one page per system you touch

Names: lowercase, hyphenated, no spaces. Every file has a version and validates (game_validate).
