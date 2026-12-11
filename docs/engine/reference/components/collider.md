# collider

The collision shape and surface of a body (or a fixed shape on its own).

```json
{
  "$defs": {
    "Shape": {
      "description": "A collision shape, in the entity's local space (before its scale).",
      "oneOf": [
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
              "const": "sphere",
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
              "const": "cylinder",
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
  "description": "The collision shape and surface of a body (or a fixed shape on its own).",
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
      "description": "0 no bounce, 1 full bounce.",
      "format": "float",
      "type": "number"
    },
    "sensor": {
      "default": false,
      "description": "Reports overlaps but never pushes (triggers).",
      "type": "boolean"
    },
    "shape": {
      "$ref": "#/$defs/Shape"
    }
  },
  "required": [
    "shape"
  ],
  "type": "object"
}
```
