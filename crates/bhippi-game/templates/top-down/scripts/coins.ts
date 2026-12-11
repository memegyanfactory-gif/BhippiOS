// Walk in any direction; touching a coin collects it.
type State = { got: number; gone: number[] };

export function onStart(state: State) {
  state.got = 0;
  state.gone = [];
}

export function onUpdate(state: State, _dt: number) {
  const p = engine.find("player");
  if (p === undefined) return;
  engine.set(p, "move-intent-2d", { direction: [engine.input("move_x"), engine.input("move_y")], jump: false });
  const t = engine.get(p, "transform");
  if (!t) return;
  for (let i = 1; i <= 5; i++) {
    const c = engine.find(`coin-${i}`);
    if (c === undefined) continue;
    const ct = engine.get(c, "transform");
    if (!ct) continue;
    const dx = ct.translation[0] - t.translation[0];
    const dy = ct.translation[1] - t.translation[1];
    if (dx * dx + dy * dy < 0.5) {
      engine.despawn(c);
      state.got++;
    }
  }
  const hud = engine.find("score-text");
  if (hud !== undefined) {
    engine.set(hud, "ui-text", { widget: "score", text: state.got === 5 ? "All coins found!" : `Coins: ${state.got} of 5`, visible: true });
  }
}
