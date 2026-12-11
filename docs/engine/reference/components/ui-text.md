# ui-text

A HUD widget's text set from a script: put it on any entity
(`engine.set(id, "ui-text", { widget: "score", text: "Score: 3" })`);
the player shows it on the HUD after the step.

```json
{
  "additionalProperties": false,
  "description": "A HUD widget's text set from a script: put it on any entity\n(`engine.set(id, \"ui-text\", { widget: \"score\", text: \"Score: 3\" })`);\nthe player shows it on the HUD after the step.",
  "properties": {
    "text": {
      "default": "",
      "type": "string"
    },
    "visible": {
      "default": true,
      "description": "Hide the widget (and what is inside it) when false.",
      "type": "boolean"
    },
    "widget": {
      "default": "",
      "description": "The widget's id in `ui/hud.ui.json`.",
      "type": "string"
    }
  },
  "type": "object"
}
```
