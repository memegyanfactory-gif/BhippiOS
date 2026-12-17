# Runner

The player runs forward on its own. Left and right (A/D, arrow keys, a stick) change lane; jump
(space, up, the gamepad's south button, or tapping the right half of a touch screen) hops over
blocks. Hitting a block ends the run. The score is the distance run.

- `scripts/runner.ts`: lanes, jumping, blocks ahead, hits, the camera and the score.
- `tests/lane-change.test.ts`: pressing right reaches the right lane.
