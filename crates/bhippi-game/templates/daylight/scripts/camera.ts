// Preview the stage in Play. Stop restores the editor's camera.
export function onUpdate(_state: object, dt: number) {
  const camera = engine.find("Camera");
  if (camera === undefined) return;
  const t = engine.get(camera, "transform");
  if (!t) return;
  const x = engine.input("move_x");
  const z = -engine.input("move_y");
  const y = engine.input("elevation");
  const length = Math.sqrt(x * x + y * y + z * z);
  if (length < 0.1) return;
  const step = dt * 18 / Math.max(1, length);
  t.translation[0] += step * x;
  t.translation[1] = Math.max(0.2, t.translation[1] + step * y);
  t.translation[2] += step * z;
  engine.set(camera, "transform", t);
}
