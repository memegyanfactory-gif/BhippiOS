# environment

How the scene is lit beside its lights, and what is behind it. A scene
without one is live with the sky shown.

```json
{
  "$defs": {
    "EnvironmentMode": {
      "description": "Where the soft light on things comes from.",
      "oneOf": [
        {
          "const": "live",
          "description": "The sky lights everything evenly, every frame.",
          "type": "string"
        },
        {
          "const": "baked",
          "description": "From the file in `baked` (made by `lighting_bake`): the sky shadowed\nby the scene, light bounced off surfaces, and the still lamps.",
          "type": "string"
        },
        {
          "const": "none",
          "description": "None: only the lights in the scene. What they do not reach is black.",
          "type": "string"
        }
      ]
    }
  },
  "additionalProperties": false,
  "description": "How the scene is lit beside its lights, and what is behind it. A scene\nwithout one is live with the sky shown.",
  "properties": {
    "atmosphere": {
      "default": false,
      "description": "Add cloud layers, sun haze, distance fog and sky reflections to live outdoor scenes.",
      "type": "boolean"
    },
    "background": {
      "default": [
        0.05000000074505806,
        0.05000000074505806,
        0.05999999865889549
      ],
      "description": "sRGB, 0–1.",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "baked": {
      "description": "The baked light, `assets/light/<name>.light`.",
      "type": [
        "string",
        "null"
      ]
    },
    "haze_distance": {
      "default": 66.0,
      "description": "Metres beyond the near field at which haze hides 99 percent of the scene.",
      "format": "float",
      "type": "number"
    },
    "mode": {
      "$ref": "#/$defs/EnvironmentMode",
      "default": "live"
    },
    "show_sky": {
      "default": true,
      "description": "Show the sky behind the scene; else the `background` colour.",
      "type": "boolean"
    }
  },
  "type": "object"
}
```
