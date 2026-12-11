# move-intent-2d

What a 2D character wants this step: a direction (x, y; length up to 1;
platformers use only x) and a jump.

```json
{
  "additionalProperties": false,
  "description": "What a 2D character wants this step: a direction (x, y; length up to 1;\nplatformers use only x) and a jump.",
  "properties": {
    "direction": {
      "default": [
        0.0,
        0.0
      ],
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 2,
      "minItems": 2,
      "type": "array"
    },
    "jump": {
      "default": false,
      "type": "boolean"
    }
  },
  "type": "object"
}
```
