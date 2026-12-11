# tilemap

A grid of square tiles.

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
  "description": "A grid of square tiles.",
  "properties": {
    "grid": {
      "$ref": "#/$defs/Grid",
      "default": {
        "columns": 0,
        "rows": 0
      }
    },
    "height": {
      "default": 0,
      "format": "uint32",
      "minimum": 0,
      "type": "integer"
    },
    "solid": {
      "default": [],
      "description": "Tile numbers that block movement.",
      "items": {
        "format": "uint32",
        "minimum": 0,
        "type": "integer"
      },
      "type": "array"
    },
    "tile_size": {
      "default": 0.0,
      "description": "Tile size in world units.",
      "format": "float",
      "type": "number"
    },
    "tiles": {
      "default": [],
      "description": "`width × height` tile numbers, row by row from the top; 0 = empty.",
      "items": {
        "format": "uint32",
        "minimum": 0,
        "type": "integer"
      },
      "type": "array"
    },
    "tileset": {
      "default": "",
      "description": "The tileset image and its grid; tile n is cell n − 1 (0 = empty).",
      "type": "string"
    },
    "width": {
      "default": 0,
      "format": "uint32",
      "minimum": 0,
      "type": "integer"
    }
  },
  "type": "object"
}
```
