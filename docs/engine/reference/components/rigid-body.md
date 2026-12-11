# rigid-body

A body in the physics world.

```json
{
  "$defs": {
    "BodyKind": {
      "description": "How a body moves.",
      "oneOf": [
        {
          "const": "dynamic",
          "description": "Moved by forces and collisions.",
          "type": "string"
        },
        {
          "const": "fixed",
          "description": "Never moves (floors, walls).",
          "type": "string"
        },
        {
          "const": "kinematic",
          "description": "Moved by the game (platforms, characters); pushes dynamic bodies.",
          "type": "string"
        }
      ]
    }
  },
  "additionalProperties": false,
  "description": "A body in the physics world.",
  "properties": {
    "angular_damping": {
      "default": 0.05000000074505806,
      "format": "float",
      "type": "number"
    },
    "can_sleep": {
      "default": true,
      "description": "May rest (stop simulating) when still.",
      "type": "boolean"
    },
    "ccd": {
      "default": false,
      "description": "Continuous collision detection, for fast small bodies.",
      "type": "boolean"
    },
    "gravity_scale": {
      "default": 1.0,
      "description": "1 is normal gravity, 0 floats.",
      "format": "float",
      "type": "number"
    },
    "kind": {
      "$ref": "#/$defs/BodyKind",
      "default": "dynamic"
    },
    "linear_damping": {
      "default": 0.0,
      "format": "float",
      "type": "number"
    },
    "lock_rotation": {
      "default": false,
      "description": "Never rotates (upright characters, crates that slide).",
      "type": "boolean"
    }
  },
  "type": "object"
}
```
