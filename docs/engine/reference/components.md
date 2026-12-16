# Components

- animation: Plays the clips of the entity's model file (its `mesh`). Set `clip` from
- audio-listener: Where the game hears from (one per scene; the first found is used).
- audio-source: A sound playing from an entity.
- camera: The 3D view, looking along the entity's −Z.
- camera-2d: The 2D view.
- character: A walking character (with a kinematic body and a collider): moved by
- character-2d: A 2D character moved by its `move-intent-2d`: a platformer runner with
- collider: The collision shape and surface of a body (or a fixed shape on its own).
- collider-2d: The 2D collision shape and surface of a body (or a fixed shape on its own).
- emitter: Emits particles from its entity.
- environment: How the scene is lit beside its lights, and what is behind it. A scene
- light: A light at the entity.
- mesh: Draws a model file or a built-in shape at the entity.
- move-intent: What a character wants to do this step (set by scripts or input): a
- move-intent-2d: What a 2D character wants this step: a direction (x, y; length up to 1;
- rigid-body: A body in the physics world.
- sky: The background and soft ambient light (a static sky, tier A).
- socket: Follows a bone of the model on its parent: a hand, the head, the back.
- sprite: An image drawn at its entity.
- sprite-animation: Plays clips on the entity's sprite.
- tilemap: A grid of square tiles.
- transform: Position, rotation (quaternion x, y, z, w) and scale relative to the parent.
- ui-text: A HUD widget's text set from a script: put it on any entity

Read one with engine_docs topic <name>.
