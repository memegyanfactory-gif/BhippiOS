# audio-source

A sound playing from an entity.

```json
{
  "additionalProperties": false,
  "description": "A sound playing from an entity.",
  "properties": {
    "autoplay": {
      "default": true,
      "description": "Plays as soon as the entity exists.",
      "type": "boolean"
    },
    "despawn_when_done": {
      "default": false,
      "description": "Remove the entity when a non-looping sound ends (one-shot effects).",
      "type": "boolean"
    },
    "looped": {
      "default": false,
      "description": "Starts again from the beginning when it ends (music, engines, wind).",
      "type": "boolean"
    },
    "max_distance": {
      "default": 30.0,
      "description": "Silent from this distance on.",
      "format": "float",
      "type": "number"
    },
    "min_distance": {
      "default": 1.0,
      "description": "Full volume up to this distance (metres).",
      "format": "float",
      "type": "number"
    },
    "sound": {
      "default": "",
      "description": "The sound file, relative to the project (`.ogg`, `.wav`, `.mp3`, `.flac`).",
      "type": "string"
    },
    "spatial": {
      "default": false,
      "description": "Fades with distance from the listener and pans left/right.",
      "type": "boolean"
    },
    "volume": {
      "default": 1.0,
      "description": "0 is silent, 1 is as recorded.",
      "format": "float",
      "type": "number"
    }
  },
  "type": "object"
}
```
