# sky

The background and soft ambient light (a static sky, tier A).

```json
{
  "additionalProperties": false,
  "description": "The background and soft ambient light (a static sky, tier A).",
  "properties": {
    "ambient": {
      "default": 0.3499999940395355,
      "description": "How much the sky lights the scene (0 = black shadows).",
      "format": "float",
      "type": "number"
    },
    "ground": {
      "default": [
        0.30000001192092896,
        0.2800000011920929,
        0.25999999046325684
      ],
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "horizon": {
      "default": [
        0.75,
        0.8199999928474426,
        0.8999999761581421
      ],
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "sun_disc": {
      "default": true,
      "description": "Draw the sun's disc in the direction of the directional light.",
      "type": "boolean"
    },
    "top": {
      "default": [
        0.30000001192092896,
        0.5,
        0.8500000238418579
      ],
      "description": "sRGB colours overhead, at the horizon and below it.",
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
