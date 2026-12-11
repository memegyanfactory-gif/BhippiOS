# sprite-animation

Plays clips on the entity's sprite.

```json
{
  "$defs": {
    "Clip": {
      "additionalProperties": false,
      "description": "One named run of atlas cells.",
      "properties": {
        "cells": {
          "items": {
            "format": "uint32",
            "minimum": 0,
            "type": "integer"
          },
          "type": "array"
        },
        "fps": {
          "description": "Cells per second.",
          "format": "float",
          "type": "number"
        },
        "looping": {
          "default": true,
          "type": "boolean"
        }
      },
      "required": [
        "cells",
        "fps"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "description": "Plays clips on the entity's sprite.",
  "properties": {
    "clip": {
      "default": "",
      "description": "The clip playing (scripts switch it: \"idle\", \"run\", \"jump\").",
      "type": "string"
    },
    "clips": {
      "additionalProperties": {
        "$ref": "#/$defs/Clip"
      },
      "default": {},
      "type": "object"
    },
    "playing": {
      "default": false,
      "type": "boolean"
    },
    "time": {
      "default": 0.0,
      "description": "Seconds into the clip (kept by the engine).",
      "format": "float",
      "type": "number"
    }
  },
  "type": "object"
}
```
