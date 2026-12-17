# Daylight

An empty 3D stage with a camera, warm sunlight, sky and solid ground.

Select **Sky** in Scene and open **Environment** in Inspector. The **Atmosphere** switch controls cloud layers, distance haze and sky reflections. It works with live lighting and a visible sky. Turn it off for the plain gradient. Select **Sun** to adjust the light colour and direction.

In the editor, hold the right mouse button to look and use WASD to fly, E/Q for height and Shift to triple your speed. Scroll while holding the right button to change flight speed. Scroll alone to move forward or back. The default editor and Play speeds are 18 metres per second.

1. Open Library and drag a model onto the ground.
2. Select it in Scene. Use W to move, E to rotate or R to scale. Drag an axis to change just that direction. Toggle snapping for finer placement.
3. Open Inspector to enter exact values. Select Sun to change the light, Sky for colours or Camera for the view.
4. Select Ground in Scene and toggle Ground grid in the mesh Inspector to hide or show the metre marks. The darker lines mark five metres.
5. Scene edits save to scenes/main.scene.json. Undo with Ctrl+Z and redo with Ctrl+Shift+Z.
6. Choose Play to preview, Pause to freeze a frame and Stop to edit again.

Use Model and Paint to build your own assets. In Play, use WASD or the arrow keys to move and Q/E to lower or raise the camera. Stop restores the original view. The camera controls live in scripts/camera.ts.
