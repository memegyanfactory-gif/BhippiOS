# Beacon Reach

Open the Beacon directory in the Game pane. The project contains 1,504 entities and four original GLB meshes. The saved scene is ready to render.

![Bhippi on the left and Blender Cycles on the right](Beacon-Reach.png)

Run these commands from the repository root with Blender 5.3 on PATH.

```powershell
cargo run -p bhippi-engine --example render_scene -- tools/coast/Beacon path target/Reach-Bhippi.png 1200 800 64 3
blender -b -t 3 -P tools/coast/cycles.py -- tools/coast/Beacon target/Reach-Cycles.png 1200 800 64
cargo run -p bhippi-engine --example render_scene -- tools/coast/Beacon realtime target/Reach-Viewport.png 1200 800 1 0
```

To regenerate the project in a fresh directory, build bhippi and run `python tools/coast/props.py target/Island target/debug/bhippi.exe` followed by `python tools/coast/scene.py target/Island`.

## Windows comparison, 2026-12-17

Both CPU renders used 64 samples per pixel, a bounce limit of three and up to three threads. The Bhippi dev build reported 35.299 seconds before PNG encoding. Cycles reported 60.901 seconds including the file write. The runs overlapped and used different timing boundaries. These figures describe this run only.

The lighthouse railings, stairs and boats align. Bhippi fades distant mountains and the edge of the ocean into haze. Cycles shows the far edge of the water and softer rock shading. Bhippi uses a filmic curve, while Blender uses AgX. The sky, fog and material responses differ. The real-time view adds procedural clouds and a stronger glow around the sun. The sample and bounce arguments only affect path mode.
