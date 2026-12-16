export const frames = 60;
export const inputs = [{ frame: 1, action: "move_x", value: 1 }];
export function check(): true | string {
  for (const name of ["Camera", "Sun", "Sky", "Ground"]) {
    if (engine.find(name) === undefined) return "Missing " + name;
  }
  const camera = engine.find("Camera");
  const t = camera === undefined ? undefined : engine.get(camera, "transform");
  return t && t.translation[0] > 1 ? true : "Camera did not move right";
}
