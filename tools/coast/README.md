# Beacon Reach

## Fox character and lighting comparison · 2026-12-17

[Interactive matched detail viewer](Fox.html) · [Side by side PNG](Fox.png)

| Mode | Total seconds | Render timer seconds |
|---|---:|---:|
| Blender Cycles CPU | 56.788 | 54.865 |
| Bhippi Renderer CPU | 9.393 | 9.304 |
| Blender Eevee on Mesa llvmpipe CPU | 30.900 | 28.879 |
| Bhippi Eevee Plus viewport | 0.665 | 0.560 |

One fresh process each, sequential after preview runs. The totals include loading,
PNG encoding and exit. Only Blender includes PNG output in its render timer. The
viewport draws one frame. Eevee uses 64 samples on a software Vulkan device, so the
raster results do not measure GPU parity. Both path tracers use 64 samples and three
bounces. The scene uses a sun, a spot and an emissive rim. Blender 5.3 uses AgX
and a scattering cone. Bhippi uses its own display curve and depth approximation.
The face and paws line up. Bhippi has stronger saturation, harder contact shadows
and less visible grain. These results cover a single frozen pose at 960 × 720.

Source: [Khronos Fox](https://github.com/KhronosGroup/glTF-Sample-Models/tree/main/2.0/Fox)
by PixelMannen, tomkranis, AsoboStudio and scurest, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The local sample at target/gltf-corpus/Fox.glb was converted from centimetres
to metres and frozen at frame 1 with fox_units.py. The resulting fox.glb passed asset_inspect.

Use the optimized render_scene build below. Supply an isolated software Vulkan ICD.
The run used Mesa 26.3.1 release MSVC x64, llvmpipe LLVM 23.1.6. The script checks
the renderer name before rendering. No system graphics settings are changed.

```powershell
blender -b --factory-startup -t 3 --python-exit-code 1 -P tools/coast/fox_units.py
python tools/coast/character.py target/foxbench target/debug/examples/render_scene.exe blender target/foxbench/x64/lvp_icd.x86_64.json
```

## Lighthouse scene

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
