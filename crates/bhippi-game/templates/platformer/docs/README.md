# Platformer

Run with left and right, jump with space, up or the gamepad's south button. The level is a
tilemap: tile 1 is ground, tile 2 platforms (both solid). Falling into the gap returns you to
the start. `assets/tiles/tiles.png` is made when the project is created; replace it with your own art
(4 cells in a row).

- `scripts/player.ts`: input to the character, falling back, the distance shown on the HUD.
- `tests/run-right.test.ts`: holding right moves the player.
