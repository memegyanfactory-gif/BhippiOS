// Slide the green pusher with left/right to knock every box off the table.
type State = { x: number };

export function onStart(state: State) {
  state.x = -2.2;
}

export function onUpdate(state: State, dt: number) {
  const pusher = engine.find("pusher");
  if (pusher === undefined) return;
  state.x = Math.max(-2.2, Math.min(2.2, state.x + engine.input("move_x") * 2 * dt));
  engine.set(pusher, "transform", { translation: [state.x, 1.25, 0], rotation: [0, 0, 0, 1], scale: [0.3, 0.5, 1.5] });
  let down = 0;
  for (let id = 6; id <= 11; id++) {
    const t = engine.get(id, "transform");
    if (t && t.translation[1] < 0.5) down++;
  }
  const hud = engine.find("score-text");
  if (hud !== undefined) {
    engine.set(hud, "ui-text", { widget: "score", text: down === 6 ? "All down — well done!" : `Boxes down: ${down} of 6`, visible: true });
  }
}
