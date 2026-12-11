# sprite

An image drawn at its entity.

```json
{
  "$defs": {
    "Grid": {
      "additionalProperties": false,
      "description": "A grid atlas: an image cut into equal cells, numbered left to right,\ntop to bottom from 0.",
      "properties": {
        "columns": {
          "format": "uint32",
          "minimum": 0,
          "type": "integer"
        },
        "rows": {
          "format": "uint32",
          "minimum": 0,
          "type": "integer"
        }
      },
      "required": [
        "columns",
        "rows"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "description": "An image drawn at its entity.",
  "properties": {
    "cell": {
      "default": 0,
      "format": "uint32",
      "minimum": 0,
      "type": "integer"
    },
    "flip_x": {
      "default": false,
      "type": "boolean"
    },
    "flip_y": {
      "default": false,
      "type": "boolean"
    },
    "grid": {
      "anyOf": [
        {
          "$ref": "#/$defs/Grid"
        },
        {
          "type": "null"
        }
      ],
      "description": "Cut the image into a grid and show one cell."
    },
    "image": {
      "default": "",
      "description": "The image, relative to the project (`assets/...png`).",
      "type": "string"
    },
    "order": {
      "default": 0,
      "description": "Higher draws on top.",
      "format": "int32",
      "type": "integer"
    },
    "pivot": {
      "default": [
        0.5,
        0.5
      ],
      "description": "Which point of the sprite sits on the entity (0–1; [0.5, 0.5] = centre).",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 2,
      "minItems": 2,
      "type": "array"
    },
    "pixels_per_unit": {
      "default": 100.0,
      "format": "float",
      "type": "number"
    },
    "size": {
      "default": [
        0.0,
        0.0
      ],
      "description": "Size in world units; [0, 0] = the image (or cell) at `pixels_per_unit`.",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 2,
      "minItems": 2,
      "type": "array"
    },
    "tint": {
      "default": [
        1.0,
        1.0,
        1.0,
        1.0
      ],
      "description": "RGBA 0–1 multiplied with the image.",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 4,
      "minItems": 4,
      "type": "array"
    }
  },
  "type": "object"
}
```
