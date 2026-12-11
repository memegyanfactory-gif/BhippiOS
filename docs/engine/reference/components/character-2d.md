# character-2d

A 2D character moved by its `move-intent-2d`: a platformer runner with
gravity and jumps, or a top-down walker.

```json
{
  "$defs": {
    "CharacterMode": {
      "description": "How a 2D character moves.",
      "oneOf": [
        {
          "const": "platformer",
          "description": "Side view: gravity, running left and right, jumping.",
          "type": "string"
        },
        {
          "const": "top_down",
          "description": "Seen from above: free movement in any direction, no gravity.",
          "type": "string"
        }
      ]
    }
  },
  "additionalProperties": false,
  "description": "A 2D character moved by its `move-intent-2d`: a platformer runner with\ngravity and jumps, or a top-down walker.",
  "properties": {
    "jump_speed": {
      "default": 8.0,
      "description": "Platformer: upward speed of a jump.",
      "format": "float",
      "type": "number"
    },
    "max_slope_degrees": {
      "default": 45.0,
      "description": "Platformer: steepest slope it walks up, in degrees.",
      "format": "float",
      "type": "number"
    },
    "mode": {
      "$ref": "#/$defs/CharacterMode",
      "default": "platformer"
    },
    "speed": {
      "default": 5.0,
      "description": "Units per second.",
      "format": "float",
      "type": "number"
    }
  },
  "type": "object"
}
```
