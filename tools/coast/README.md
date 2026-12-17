# Beacon Reach

Open the Beacon directory in the Game pane. The project contains 978 entities including a 20-tile wave field and a directional beacon. The saved scene is ready to render.

![Eevee Plus, Bhippi Renderer and Blender Cycles](Beacon-Dusk.png)

Run these commands from the repository root with Blender 5.3 on PATH.

```powershell
cargo run -p bhippi-engine --example render_scene -- tools/coast/Beacon bhippi-renderer target/Reach-Bhippi.png 1200 800 64 3
blender -b -t 3 -P tools/coast/cycles.py -- tools/coast/Beacon target/Reach-Cycles.png 1200 800 64
cargo run -p bhippi-engine --example render_scene -- tools/coast/Beacon eevee-plus target/Reach-Viewport.png 1200 800 1 0
```

To regenerate the project in a fresh directory, build bhippi and run `python tools/coast/props.py target/Island target/debug/bhippi.exe` followed by `python tools/coast/scene.py target/Island`.

## Dusk benchmark on Windows, 2026-12-17

The times below cover one fresh process per renderer, including scene import, rendering, PNG output and exit. No two runs overlapped. The benchmark skips saving the optional Blender project. Both stills used three CPU threads at most, 960 by 640, 64 samples per pixel and three bounces. The viewport produced one rasterized frame. Its startup time does not measure interactive frame rate.

| Renderer | End to end | Internal timer |
|---|---:|---:|
| Eevee Plus (Bhippi viewport) | 1.892 s | 1.277 s |
| Bhippi Renderer (CPU) | 31.045 s | 30.955 s |
| Blender 5.3 Cycles (CPU) | 43.612 s | 35.313 s |

The Bhippi internal timer excludes PNG encoding. Cycles includes it. Use the end-to-end column to compare waiting time. The lighthouse and camera are shared. Bhippi approximates atmospheric shafts with a soft cone clipped by camera depth. Cycles uses a scattering volume and AgX. The test exercises different shading workloads. Neither native CUDA nor OptiX was used.

Run this from the repository root with the Python and Blender executables available. The compiler override optimizes the engine crate in the dev build.

```powershell
cargo build --config 'profile.dev.package.bhippi-engine.opt-level=3' -p bhippi-engine --example render_scene
python tools/coast/benchmark.py target/debug/examples/render_scene.exe blender
```

The new relief command samples procedural stone and periodic wave height fields at mesh vertices. Geometry is baked into the GLB files by model_run. The basalt uses grunge masks and baked texture maps. Both new GLBs pass asset_inspect. The water repeats every 13 metres. Fresnel reflection uses a smooth-surface approximation for low roughness in CPU stills. The stylized trees, buildings and distant peaks remain visible.

## Earlier daylight comparison, 2026-12-17

[Original daylight frames](Beacon-Reach.png)

Both CPU renders used 64 samples per pixel, a bounce limit of three and up to three threads. The Bhippi dev build reported 35.299 seconds before PNG encoding. Cycles reported 60.901 seconds including the file write. The runs overlapped and used different timing boundaries. These figures describe this run only.

The lighthouse railings, stairs and boats align. Bhippi fades distant mountains and the edge of the ocean into haze. Cycles shows the far edge of the water and softer rock shading. Bhippi uses a filmic curve, while Blender uses AgX. The sky, fog and material responses differ. The real-time view adds procedural clouds and a stronger glow around the sun. The sample and bounce arguments only affect path mode.
