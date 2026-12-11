// Holding right runs the player along the ground.
export const frames = 120;
export const inputs = [{ frame: 1, action: "move_x", value: 1 }];

export function check(): true | string {
  const p = engine.find("player");
  const t = p === undefined ? undefined : engine.get(p, "transform");
  if (!t) return "no player";
  return t.translation[0] > 3 ? true : `the player only reached x ${t.translation[0].toFixed(2)}`;
}
