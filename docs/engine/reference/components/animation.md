# Animated characters (3D)

A .glb with a skeleton and clips moves when its entity has an `animation` component. asset_inspect
lists the file's clips, bones and blend shapes; game_validate names a clip, shape or bone the model
does not have (unknown_clip, unknown_shape, unknown_bone).

The hero plays `idle`; what it holds hangs under an entity with a `socket`, which follows the bone:
```scene
{ "version": 1, "entities": [
  { "id": 1, "name": "hero", "components": {
    "transform": {}, "mesh": { "model": "assets/models/hero.glb" }, "animation": { "clip": "idle" } } },
  { "id": 2, "name": "right hand", "parent": 1, "components": { "socket": { "bone": "hand_r" } } },
  { "id": 3, "name": "lamp", "parent": 2, "components": {
    "transform": { "scale": [0.1, 0.1, 0.1] }, "mesh": { "primitive": "cube" } } } ] }
```
A script switches clips by setting the name; the old one fades out over `fade` seconds. Set it every
frame if that is simpler: the same name changes nothing.
```script
export function onUpdate(state, dt) {
  const hero = engine.find("hero");
  const walking = engine.input("move_x") !== 0;
  const now = engine.get(hero, "animation");
  engine.set(hero, "animation", { ...now, clip: walking ? "walk" : "idle" });
}
```
- One-off moves (jump, hit): looping false; when `finished` is true, set the next clip.
- The same clip again from its start: time 0.   Faces: shapes { "smile": 0.6 }.
- Match `speed` to how fast the character moves, or the feet slide.
- The collider does not bend with the pose: use one capsule for the whole character.

```json
{
  "$defs": {
    "Fade": {
      "additionalProperties": false,
      "description": "Where a crossfade stands.",
      "properties": {
        "cover": {
          "default": 0.0,
          "description": "How much the current clip covers them, 0 to 1.",
          "format": "float",
          "type": "number"
        },
        "current": {
          "default": null,
          "description": "The clip last played, to notice a new one.",
          "type": [
            "string",
            "null"
          ]
        },
        "from": {
          "default": [],
          "description": "The clips fading out, the oldest first.",
          "items": {
            "$ref": "#/$defs/Layer"
          },
          "type": "array"
        }
      },
      "type": "object"
    },
    "Layer": {
      "additionalProperties": false,
      "description": "A clip on its way out.",
      "properties": {
        "clip": {
          "default": "",
          "type": "string"
        },
        "cover": {
          "default": 0.0,
          "description": "How much it covered the ones before it when it was replaced.",
          "format": "float",
          "type": "number"
        },
        "looping": {
          "default": false,
          "type": "boolean"
        },
        "time": {
          "default": 0.0,
          "format": "float",
          "type": "number"
        }
      },
      "type": "object"
    }
  },
  "additionalProperties": false,
  "description": "Plays the clips of the entity's model file (its `mesh`). Set `clip` from\na script to switch: the old one fades into the new one.",
  "properties": {
    "clip": {
      "default": "",
      "description": "A clip of the model by name; empty is the pose the model was made in.",
      "type": "string"
    },
    "fade": {
      "default": 0.20000000298023224,
      "description": "Seconds to blend from the old clip to a new one.",
      "format": "float",
      "type": "number"
    },
    "fading": {
      "$ref": "#/$defs/Fade",
      "description": "The crossfade going on (kept by the engine)."
    },
    "finished": {
      "description": "A clip that does not loop has ended (kept by the engine).",
      "type": "boolean"
    },
    "looping": {
      "default": true,
      "description": "Start again at the end, or stay on the last pose.",
      "type": "boolean"
    },
    "playing": {
      "default": true,
      "type": "boolean"
    },
    "shapes": {
      "additionalProperties": {
        "format": "float",
        "type": "number"
      },
      "description": "Blend shapes by name, 0 to 1 (\"smile\": 0.5). They win over the clip.",
      "type": "object"
    },
    "speed": {
      "default": 1.0,
      "description": "1 is as made, 2 twice as fast, below 0 backwards.",
      "format": "float",
      "type": "number"
    },
    "time": {
      "default": 0.0,
      "description": "Seconds into the clip. The engine moves it; set it to 0 to start again.",
      "format": "float",
      "type": "number"
    }
  },
  "type": "object"
}
```
