# Ready World

A town by the sea to begin with, with its harbour, an airfield, a camp, a building site, a farm and a
launch site: every kind of vehicle, house, road, tree and stone of the library stands, drives, flies
or floats somewhere in it. Walk through it (`W A S D`), open the doors of its houses and go in (`E`),
fly (`F`), ride along with what is nearest (`E` where there is no door), go to the next view (`V`),
let the time go by (hold `T`), let it rain (`R`).

- `world/town.json`: the ground with its heights and what covers it, water, the pieces that stand on
  it (`sets`), what moves along its ways (`moving`) and the views. Change it and the world changes.
- `assets/pieces/`: a model for each kind of piece, with three versions for farther off. The first time
  somebody comes near one on a PC its model is made while the world runs, the nearest first; the HUD
  says how many are to come. A game that goes to others gets all of them before it is exported.
- `scenes/main.scene.json`: the camera, the world (`landscape`) and the time of day (`day`: the hour,
  how fast it goes by, rain). The sun, the sky, street lamps, lit windows and headlights follow it.
- `scripts/world.ts`: walking, doors, flying, riding, views and the HUD. Scripts ask the world through
  `engine.land`: heights, water, views, what moves. A house or a car one comes near to is an entity of
  its own meanwhile; `engine.moves.at` finds the door, window or drawer one looks at.
- `tests/walk.test.ts`: who presses W walks on the ground.

To add a piece, put its place into `sets`: `{ "id": "oak", "at": [[x, null, z, yaw, scale]] }`; `null`
stands it on the ground. Any id of the library works: vehicles, buildings, streets, trees, stones.
