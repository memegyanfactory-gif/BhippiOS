# character

A walking character (with a kinematic body and a collider): moved by
its [`MoveIntent`], kept on the ground, climbing slopes up to a limit.

```json
{
  "additionalProperties": false,
  "description": "A walking character (with a kinematic body and a collider): moved by\nits [`MoveIntent`], kept on the ground, climbing slopes up to a limit.",
  "properties": {
    "jump_speed": {
      "default": 5.0,
      "description": "Upward speed of a jump, metres per second.",
      "format": "float",
      "type": "number"
    },
    "max_slope_degrees": {
      "default": 45.0,
      "description": "Steepest slope it walks up, in degrees.",
      "format": "float",
      "type": "number"
    },
    "speed": {
      "default": 4.0,
      "description": "Metres per second.",
      "format": "float",
      "type": "number"
    },
    "step_height": {
      "default": 0.30000001192092896,
      "description": "Highest step it climbs, in metres.",
      "format": "float",
      "type": "number"
    }
  },
  "type": "object"
}
```
