// Pressing right moves the runner into the right lane.
export const frames = 120;
export const inputs = [{ frame: 10, action: "move_x", value: 1 }, { frame: 11, action: "move_x", value: 0 }];

export function check(): true | string {
  const p = engine.find("player");
  const t = p === undefined ? undefined : engine.get(p, "transform");
  if (!t) return "no player";
  return t.translation[0] > 1.5 ? true : `the player is at x ${t.translation[0].toFixed(2)}, not in the right lane`;
}
