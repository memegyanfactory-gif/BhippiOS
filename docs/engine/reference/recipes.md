# Recipes

Player that walks (3D): an entity with transform, mesh (capsule), rigid-body { kind: kinematic },
  collider { shape: { type: capsule, half_height: 0.5, radius: 0.25 } } and character {};
  a script reads engine.input("move_x") / ("move_z") and sets the character's intent.
Platformer (2D): sprite + collider-2d + character-2d { mode: platformer }; a tilemap with solid tiles
  gives the level its floors (colliders are built for you).
Coin pickup: a sensor collider (sensor: true); in a script, when the player is near, despawn the coin
  and add to the score; show it with engine.ui.setText("score", `Coins: ${n}`) on a HUD text widget.
Sounds: spawn an entity with audio-source { sound: "assets/coin.ogg", despawn_when_done: true }.
Explosion: an entity with emitter (start from the explosion preset values).
Check behaviour: game_run with inputs at frames and watch the entities that should change; the same
  run with no input must not pass (that proves the test checks real behaviour).

See character-from-reference for the character workflow.
