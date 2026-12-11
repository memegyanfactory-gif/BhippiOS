# collider-2d

The 2D collision shape and surface of a body (or a fixed shape on its own).

```json
{
  "$defs": {
    "Shape2d": {
      "description": "A 2D collision shape, in the entity's local space (before its scale).",
      "oneOf": [
        {
          "additionalProperties": false,
          "properties": {
            "half_extents": {
              "items": {
                "format": "float",
                "type": "number"
              },
              "maxItems": 2,
              "minItems": 2,
              "type": "array"
            },
            "type": {
              "const": "box",
              "type": "string"
            }
          },
          "required": [
            "type",
            "half_extents"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "radius": {
              "format": "float",
              "type": "number"
            },
            "type": {
              "const": "circle",
              "type": "string"
            }
          },
          "required": [
            "type",
            "radius"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "description": "Along the Y axis.",
          "properties": {
            "half_height": {
              "format": "float",
              "type": "number"
            },
            "radius": {
              "format": "float",
              "type": "number"
            },
            "type": {
              "const": "capsule",
              "type": "string"
            }
          },
          "required": [
            "type",
            "half_height",
            "radius"
          ],
          "type": "object"
        }
      ]
    }
  },
  "additionalProperties": false,
  "description": "The 2D collision shape and surface of a body (or a fixed shape on its own).",
  "properties": {
    "density": {
      "default": 1.0,
      "format": "float",
      "type": "number"
    },
    "friction": {
      "default": 0.5,
      "format": "float",
      "type": "number"
    },
    "restitution": {
      "default": 0.0,
      "format": "float",
      "type": "number"
    },
    "sensor": {
      "default": false,
      "type": "boolean"
    },
    "shape": {
      "$ref": "#/$defs/Shape2d"
    }
  },
  "required": [
    "shape"
  ],
  "type": "object"
}
```
