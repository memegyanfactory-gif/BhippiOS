# camera-2d

The 2D view.

```json
{
  "additionalProperties": false,
  "description": "The 2D view.",
  "properties": {
    "bounds": {
      "default": [
        0.0,
        0.0,
        0.0,
        0.0
      ],
      "description": "Keep the view's centre inside [min_x, min_y, max_x, max_y] (all 0 = no limit).",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 4,
      "minItems": 4,
      "type": "array"
    },
    "clear_color": {
      "default": [
        0.10000000149011612,
        0.10000000149011612,
        0.11999999731779099,
        1.0
      ],
      "description": "Background colour, RGBA 0–1.",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 4,
      "minItems": 4,
      "type": "array"
    },
    "follow": {
      "default": "",
      "description": "The entity (by name) to follow; empty = stay put.",
      "type": "string"
    },
    "smoothing": {
      "default": 0.10000000149011612,
      "description": "0 = snap to the target, towards 1 = slower catch-up.",
      "format": "float",
      "type": "number"
    },
    "view_height": {
      "default": 10.0,
      "description": "World units visible from top to bottom.",
      "format": "float",
      "type": "number"
    }
  },
  "type": "object"
}
```
