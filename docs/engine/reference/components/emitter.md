# emitter

Emits particles from its entity.

```json
{
  "$defs": {
    "SpawnShape": {
      "description": "Where new particles appear, around the emitter.",
      "oneOf": [
        {
          "additionalProperties": false,
          "properties": {
            "kind": {
              "const": "point",
              "type": "string"
            }
          },
          "required": [
            "kind"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "kind": {
              "const": "sphere",
              "type": "string"
            },
            "radius": {
              "format": "float",
              "type": "number"
            }
          },
          "required": [
            "kind",
            "radius"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "half_extents": {
              "items": {
                "format": "float",
                "type": "number"
              },
              "maxItems": 3,
              "minItems": 3,
              "type": "array"
            },
            "kind": {
              "const": "box",
              "type": "string"
            }
          },
          "required": [
            "kind",
            "half_extents"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "description": "A flat disc facing up (Y), e.g. a campfire base.",
          "properties": {
            "kind": {
              "const": "disc",
              "type": "string"
            },
            "radius": {
              "format": "float",
              "type": "number"
            }
          },
          "required": [
            "kind",
            "radius"
          ],
          "type": "object"
        }
      ]
    }
  },
  "additionalProperties": false,
  "description": "Emits particles from its entity.",
  "properties": {
    "additive": {
      "default": false,
      "description": "Draw additively (fire, sparks, magic) instead of blended (smoke).",
      "type": "boolean"
    },
    "burst": {
      "default": 0,
      "description": "Particles released at once when the emitter starts (explosions).",
      "format": "uint32",
      "minimum": 0,
      "type": "integer"
    },
    "color_end": {
      "default": [
        1.0,
        1.0,
        1.0,
        0.0
      ],
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 4,
      "minItems": 4,
      "type": "array"
    },
    "color_start": {
      "default": [
        1.0,
        1.0,
        1.0,
        1.0
      ],
      "description": "RGBA 0–1 at birth and at death (alpha fades with it).",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 4,
      "minItems": 4,
      "type": "array"
    },
    "direction": {
      "default": [
        0.0,
        1.0,
        0.0
      ],
      "description": "Start direction (normalised by the engine) and speed range.",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "drag": {
      "default": 0.0,
      "description": "Slowing per second (0 = none).",
      "format": "float",
      "type": "number"
    },
    "duration": {
      "default": 1.0,
      "format": "float",
      "type": "number"
    },
    "gravity": {
      "default": [
        0.0,
        0.0,
        0.0
      ],
      "description": "Acceleration in m/s² (gravity is [0, -9.81, 0]).",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "lifetime": {
      "default": [
        1.0,
        1.5
      ],
      "description": "Seconds each particle lives, as [shortest, longest].",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 2,
      "minItems": 2,
      "type": "array"
    },
    "looping": {
      "default": true,
      "description": "Keeps emitting; otherwise stops after `duration` seconds.",
      "type": "boolean"
    },
    "max_particles": {
      "default": 1000,
      "description": "Most particles alive at once from this emitter.",
      "format": "uint32",
      "minimum": 0,
      "type": "integer"
    },
    "rate": {
      "default": 20.0,
      "description": "Particles per second while playing.",
      "format": "float",
      "type": "number"
    },
    "shape": {
      "$ref": "#/$defs/SpawnShape",
      "default": {
        "kind": "point"
      }
    },
    "size": {
      "default": [
        0.20000000298023224,
        0.10000000149011612
      ],
      "description": "Size in metres at birth and at death.",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 2,
      "minItems": 2,
      "type": "array"
    },
    "speed": {
      "default": [
        1.0,
        2.0
      ],
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 2,
      "minItems": 2,
      "type": "array"
    },
    "spread": {
      "default": 15.0,
      "description": "Degrees of random spread around `direction` (180 = every way).",
      "format": "float",
      "type": "number"
    },
    "world_space": {
      "default": true,
      "description": "Particles stay where they were born when the emitter moves.",
      "type": "boolean"
    }
  },
  "type": "object"
}
```
