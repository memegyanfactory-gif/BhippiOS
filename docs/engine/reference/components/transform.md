# transform

Position, rotation (quaternion x, y, z, w) and scale relative to the parent.

```json
{
  "additionalProperties": false,
  "description": "Position, rotation (quaternion x, y, z, w) and scale relative to the parent.",
  "properties": {
    "rotation": {
      "default": [
        0.0,
        0.0,
        0.0,
        1.0
      ],
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 4,
      "minItems": 4,
      "type": "array"
    },
    "scale": {
      "default": [
        1.0,
        1.0,
        1.0
      ],
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "translation": {
      "default": [
        0.0,
        0.0,
        0.0
      ],
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    }
  },
  "type": "object"
}
```
