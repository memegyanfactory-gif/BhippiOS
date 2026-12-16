# light

A light at the entity.

```json
{
  "$defs": {
    "LightKind": {
      "oneOf": [
        {
          "const": "directional",
          "description": "The sun: parallel rays along the entity's −Z.",
          "type": "string"
        },
        {
          "const": "point",
          "description": "A bulb: every way from the entity, fading to nothing at `range`.",
          "type": "string"
        },
        {
          "const": "spot",
          "description": "A cone along the entity's −Z.",
          "type": "string"
        }
      ]
    }
  },
  "additionalProperties": false,
  "description": "A light at the entity.",
  "properties": {
    "color": {
      "default": [
        1.0,
        1.0,
        1.0
      ],
      "description": "Linear RGB, 0–1.",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "inner_angle": {
      "default": 20.0,
      "description": "Spot: full brightness inside `inner_angle`, none past `outer_angle` (degrees, half-angles).",
      "format": "float",
      "type": "number"
    },
    "intensity": {
      "default": 5.0,
      "description": "Directional: lux-like scale (3 is bright daylight). Point and spot:\nbrightness at 1 m.",
      "format": "float",
      "type": "number"
    },
    "kind": {
      "$ref": "#/$defs/LightKind",
      "default": "point"
    },
    "live": {
      "default": false,
      "description": "Point and spot: keep it out of baked light, for one that moves,\nflickers or is switched by a script. Without baked light every light\nis live anyway.",
      "type": "boolean"
    },
    "outer_angle": {
      "default": 30.0,
      "format": "float",
      "type": "number"
    },
    "range": {
      "default": 10.0,
      "description": "Point and spot: metres to fade out.",
      "format": "float",
      "type": "number"
    },
    "shadows": {
      "default": true,
      "description": "Directional only in G2 (cascaded shadow maps).",
      "type": "boolean"
    }
  },
  "type": "object"
}
```
