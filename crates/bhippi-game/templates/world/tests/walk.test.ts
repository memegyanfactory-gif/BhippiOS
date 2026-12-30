// Who presses W walks from where the first view stands, on the ground.
export const frames = 150;
export const inputs = [{ frame: 20, action: "move_y", value: 1 }];
export function check(): true | string {
  const [view] = engine.land.views();
  const walker = engine.find("Walker");
  const camera = engine.find("Camera");
  if (!view || walker === undefined || camera === undefined) return "Nobody walks";
  const at = engine.get(walker, "transform")!.translation;
  const ground = engine.land.height(at[0], at[2]) ?? 0;
  if (Math.abs(at[1] - 0.86 - ground) > 0.6) return `Not on the ground: ${at[1] - 0.86 - ground} m above it`;
  const far = Math.hypot(at[0] - view.at[0], at[2] - view.at[2]);
  if (far < 2) return `Only ${far.toFixed(2)} m from where it began`;
  if (engine.ui.text("way") !== "On foot") return "The HUD does not say so";
  return true;
}
