# mesh

Draws a model file or a built-in shape at the entity.

```json
{
  "$defs": {
    "Primitive": {
      "description": "A built-in shape, 1 unit across before the entity's scale.",
      "oneOf": [
        {
          "enum": [
            "cube",
            "sphere",
            "cylinder",
            "capsule"
          ],
          "type": "string"
        },
        {
          "const": "plane",
          "description": "Flat, facing up (Y), 1 × 1.",
          "type": "string"
        },
        {
          "const": "cone",
          "description": "Point up, standing on a round base.",
          "type": "string"
        },
        {
          "const": "torus",
          "description": "A ring lying flat.",
          "type": "string"
        },
        {
          "const": "disc",
          "description": "Flat and round, facing up (Y).",
          "type": "string"
        },
        {
          "const": "pipe",
          "description": "An upright tube, open at both ends.",
          "type": "string"
        }
      ]
    },
    "Surface": {
      "additionalProperties": false,
      "description": "Surface look (metallic-roughness PBR).",
      "properties": {
        "color": {
          "default": [
            0.800000011920929,
            0.800000011920929,
            0.800000011920929,
            1.0
          ],
          "description": "sRGB RGBA, 0–1.",
          "items": {
            "format": "float",
            "type": "number"
          },
          "maxItems": 4,
          "minItems": 4,
          "type": "array"
        },
        "emissive": {
          "default": [
            0.0,
            0.0,
            0.0
          ],
          "description": "Glow, linear RGB (can exceed 1).",
          "items": {
            "format": "float",
            "type": "number"
          },
          "maxItems": 3,
          "minItems": 3,
          "type": "array"
        },
        "ior": {
          "description": "Index of refraction, 1–3: water 1.33, glass 1.5, diamond 2.42.",
          "format": "float",
          "type": "number"
        },
        "metallic": {
          "default": 0.0,
          "format": "float",
          "type": "number"
        },
        "roughness": {
          "default": 0.6000000238418579,
          "format": "float",
          "type": "number"
        },
        "transmission": {
          "description": "Glass: how much of the light that is not reflected goes through, 0–1.\n`color` tints it, `roughness` frosts it. A closed shape bends light as\na solid, an open sheet (plane, disc) is a thin pane. Above 0, the\nalpha of `color` is not used.",
          "format": "float",
          "type": "number"
        }
      },
      "type": "object"
    }
  },
  "additionalProperties": false,
  "description": "Draws a model file or a built-in shape at the entity.",
  "properties": {
    "cast_shadows": {
      "default": true,
      "type": "boolean"
    },
    "ground_grid": {
      "description": "One-metre world grid on a ground plane, with stronger lines every five metres.",
      "type": "boolean"
    },
    "model": {
      "description": "A model file relative to the project (`.glb`, `.gltf`, `.fbx`, `.obj`…).",
      "type": [
        "string",
        "null"
      ]
    },
    "primitive": {
      "anyOf": [
        {
          "$ref": "#/$defs/Primitive"
        },
        {
          "type": "null"
        }
      ],
      "default": "cube",
      "description": "A built-in shape, when there is no model."
    },
    "surface": {
      "$ref": "#/$defs/Surface",
      "default": {
        "color": [
          0.800000011920929,
          0.800000011920929,
          0.800000011920929,
          1.0
        ],
        "emissive": [
          0.0,
          0.0,
          0.0
        ],
        "metallic": 0.0,
        "roughness": 0.6000000238418579
      },
      "description": "For primitives; models use their own materials unless `tint` is set."
    },
    "tint": {
      "description": "Multiplies a model's own colours.",
      "items": {
        "format": "float",
        "type": "number"
      },
      "maxItems": 4,
      "minItems": 4,
      "type": [
        "array",
        "null"
      ]
    },
    "visible": {
      "default": true,
      "type": "boolean"
    }
  },
  "type": "object"
}
```
