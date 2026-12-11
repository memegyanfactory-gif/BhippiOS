// Left/right runs, jump jumps; falling into the gap puts you back at the start.
type State = { best: number };

export function onStart(state: State) {
  state.best = 0;
}

export function onUpdate(state: State, _dt: number) {
  const p = engine.find("player");
  if (p === undefined) return;
  engine.set(p, "move-intent-2d", { direction: [engine.input("move_x"), 0], jump: engine.input("jump") > 0 });
  const t = engine.get(p, "transform");
  if (!t) return;
  if (t.translation[1] < -12) {
    engine.set(p, "transform", { translation: [-2, -2, 0], rotation: [0, 0, 0, 1], scale: [1, 1, 1] });
  }
  state.best = Math.max(state.best, Math.floor(t.translation[0] + 2));
  const hud = engine.find("score-text");
  if (hud !== undefined) engine.set(hud, "ui-text", { widget: "score", text: `Distance: ${state.best}`, visible: true });
}
