# Glass

Clear, frosted and tinted glass, a mirror and rough copper, to compare reflections, refraction and glass shadows.

```bash
cargo build --config 'profile.dev.package.bhippi-engine.opt-level=3' -p bhippi-engine --example render_scene
target/debug/examples/render_scene.exe tools/coast/Glass bhippi-renderer glass.png 960 540 64 4
target/debug/examples/render_scene.exe tools/coast/Glass eevee-plus glass-viewport.png 960 540 1 1
BEACON_BENCH=1 BHIPPI_BOUNCES=4 blender -b -t 3 -P tools/coast/cycles.py -- tools/coast/Glass glass-cycles.png 960 540 256
```
