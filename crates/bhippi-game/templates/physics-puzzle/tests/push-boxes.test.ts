// Holding right sweeps the pusher across and boxes fall off the table.
export const frames = 300;
export const inputs = [{ frame: 1, action: "move_x", value: 1 }];

export function check(): true | string {
  let down = 0;
  for (let id = 6; id <= 11; id++) {
    const t = engine.get(id, "transform");
    if (t && t.translation[1] < 0.5) down++;
  }
  return down >= 1 ? true : "no box fell off the table";
}
