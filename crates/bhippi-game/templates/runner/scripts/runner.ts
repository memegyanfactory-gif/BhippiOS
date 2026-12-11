// Runs forward on its own; left/right changes lane, jump hops over blocks.
const LANES = [-2, 0, 2];
type Block = { id: number; lane: number; z: number };
type State = { lane: number; next: number; cooldown: number; over: boolean; blocks: Block[] };

export function onStart(state: State) {
  state.lane = 1;
  state.next = 25;
  state.cooldown = 0;
  state.over = false;
  state.blocks = [];
}

export function onUpdate(state: State, dt: number) {
  const player = engine.find("player");
  const camera = engine.find("camera");
  const hud = engine.find("score-text");
  if (player === undefined) return;
  const t = engine.get(player, "transform");
  if (!t) return;
  if (state.over) {
    engine.set(player, "move-intent", { direction: [0, 0], jump: false });
    return;
  }
  state.cooldown -= dt;
  const mx = engine.input("move_x");
  if (state.cooldown <= 0 && Math.abs(mx) > 0.5) {
    state.lane = Math.max(0, Math.min(2, state.lane + Math.sign(mx)));
    state.cooldown = 0.25;
  }
  const steer = Math.max(-1, Math.min(1, (LANES[state.lane] - t.translation[0]) * 2));
  engine.set(player, "move-intent", { direction: [steer, -1], jump: engine.input("jump") > 0 });
  const z = -t.translation[2];
  // New blocks ahead, old ones behind are removed.
  while (state.next < z + 60) {
    const lane = Math.floor(Math.random() * 3);
    const id = engine.spawn("block");
    engine.set(id, "transform", { translation: [LANES[lane], 0.5, -state.next], rotation: [0, 0, 0, 1], scale: [1, 1, 1] });
    engine.set(id, "mesh", { primitive: "cube", surface: { color: [0.9, 0.3, 0.2, 1], metallic: 0, roughness: 0.6, emissive: [0, 0, 0] }, cast_shadows: true, visible: true });
    state.blocks.push({ id, lane, z: state.next });
    state.next += 10 + Math.random() * 8;
  }
  state.blocks = state.blocks.filter((b) => {
    if (b.z < z - 10) {
      engine.despawn(b.id);
      return false;
    }
    const hit = Math.abs(LANES[b.lane] - t.translation[0]) < 0.8 && Math.abs(b.z - z) < 0.8 && t.translation[1] < 1.3;
    if (hit) state.over = true;
    return true;
  });
  if (camera !== undefined) {
    engine.set(camera, "transform", { translation: [t.translation[0] * 0.5, 4, t.translation[2] + 6], rotation: [-0.1736, 0, 0, 0.9848], scale: [1, 1, 1] });
  }
  if (hud !== undefined) {
    engine.set(hud, "ui-text", { widget: "score", text: `Score: ${Math.floor(z)}`, visible: true });
  }
}
