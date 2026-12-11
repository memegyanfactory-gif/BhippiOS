// Walking right picks up the coin at x = 3.
export const frames = 90;
export const inputs = [{ frame: 1, action: "move_x", value: 1 }];

export function check(): true | string {
  return engine.find("coin-1") === undefined ? true : "the coin at x 3 is still there";
}
