# socket

Follows a bone of the model on its parent: a hand, the head, the back.
The engine sets this entity's transform; put the held thing under it and
move that to fit.

```json
{
  "additionalProperties": false,
  "description": "Follows a bone of the model on its parent: a hand, the head, the back.\nThe engine sets this entity's transform; put the held thing under it and\nmove that to fit.",
  "properties": {
    "bone": {
      "default": "",
      "description": "The bone's name in the model file.",
      "type": "string"
    }
  },
  "type": "object"
}
```
