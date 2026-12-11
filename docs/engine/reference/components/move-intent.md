# move-intent

What a character wants to do this step (set by scripts or input): a
direction on the ground plane (x, z; length up to 1) and a jump.

```json
{
  "additionalProperties": false,
  "description": "What a character wants to do this step (set by scripts or input): a\ndirection on the ground plane (x, z; length up to 1) and a jump.",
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
