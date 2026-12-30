// Walk, fly and ride through the world. What it is made of stands in
// world/town.json; this moves only the one who looks at it.

type Vec3 = [number, number, number];
type Way = "walk" | "fly" | "ride";

interface State {
  way: Way;
  /** Where one looks: 0 is north (-z), a quarter turn is east. Radians. */
  yaw: number;
  pitch: number;
  eye: Vec3;
  speed: Vec3;
  walker?: EntityId;
  ride?: EntityId;
  /** Where the vehicle one rides with is heading, a little behind it. */
  heading: number;
  view: number;
  wet: boolean;
  help: boolean;
  held: Record<string, boolean>;
  shown: Record<string, string>;
  /** Seconds the name of a view is still shown. */
  name: number;
  /** What could be opened where one looks. */
  door: ReturnType<typeof engine.moves.at>;
  /** How many models were there at the last look, and since when. */
  models: { ready: number; since: number };
}

/** From the middle of who walks to the eyes, metres. */
const EYES = 0.76;
/** From the middle down to the soles. */
const FEET = 0.86;
const WALK = 3.2;
const RUN = 8;
const FLY = 14;
const FAST = 70;

const add = (a: Vec3, b: Vec3, by = 1): Vec3 => [a[0] + b[0] * by, a[1] + b[1] * by, a[2] + b[2] * by];
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
/** The part of the way that is left after `dt`, whatever the frame rate. */
const ease = (dt: number, by: number) => 1 - Math.exp(-dt * by);

/** Where one looks. */
const ahead = (yaw: number, pitch: number): Vec3 =>
  [Math.sin(yaw) * Math.cos(pitch), Math.sin(pitch), -Math.cos(yaw) * Math.cos(pitch)];

const turned = (yaw: number, pitch: number): [number, number, number, number] => {
  const [sy, cy] = [Math.sin(-yaw / 2), Math.cos(yaw / 2)];
  const [sp, cp] = [Math.sin(pitch / 2), Math.cos(pitch / 2)];
  return [cy * sp, sy * cp, -sy * sp, cy * cp];
};

/** Where something looks that is turned like this: along its own +z. */
const front = ([x, y, z, w]: number[]): Vec3 =>
  [2 * (x * z + w * y), 2 * (y * z - w * x), 1 - 2 * (x * x + y * y)];

/** True in the frame a key goes down. */
function pressed(s: State, action: string): boolean {
  const now = engine.input(action) > 0.5;
  const before = s.held[action] ?? false;
  s.held[action] = now;
  return now && !before;
}

/** Writes to the HUD what has changed. */
function show(s: State, id: string, text: string) {
  if (s.shown[id] === text) return;
  s.shown[id] = text;
  engine.ui.setText(id, text);
}

function visible(s: State, id: string, on: boolean) {
  const text = String(on);
  if (s.shown["on " + id] === text) return;
  s.shown["on " + id] = text;
  engine.ui.setVisible(id, on);
}

/** Not into the ground, and not under water. */
function above(at: Vec3, by: number): Vec3 {
  const ground = engine.land.height(at[0], at[2]) ?? 0;
  return [at[0], Math.max(at[1], Math.max(ground, engine.land.water() ?? ground) + by), at[2]];
}

function walk(s: State) {
  s.way = "walk";
  s.ride = undefined;
  if (s.walker !== undefined) return;
  const w = engine.spawn("Walker");
  const at = above(add(s.eye, [0, -EYES, 0]), FEET + 0.05);
  engine.set(w, "transform", { translation: at });
  engine.set(w, "rigid-body", { kind: "kinematic", lock_rotation: true });
  engine.set(w, "collider", { shape: { type: "capsule", half_height: 0.56, radius: 0.3 }, friction: 0 });
  engine.set(w, "character", { speed: WALK, step_height: 0.32, max_slope_degrees: 50, jump_speed: 4.6 });
  engine.set(w, "move-intent", { direction: [0, 0], jump: false });
  s.walker = w;
}

function leave(s: State, way: Way) {
  if (s.walker !== undefined) engine.despawn(s.walker);
  s.walker = undefined;
  s.way = way;
}

/** Opens or shuts what one looks at; false when there is nothing. */
function open(s: State): boolean {
  const d = s.door;
  if (!d) return false;
  engine.moves.set(d.id, d.part, shut(d) ? wide(d) : 0, 0.8);
  return true;
}

type Door = NonNullable<State["door"]>;
/** As far as it goes: the end that is farther from how it is built. */
const wide = (d: Door) => (Math.abs(d.ends[1]) >= Math.abs(d.ends[0]) ? d.ends[1] : d.ends[0]);
const shut = (d: Door) => Math.abs(d.now) < Math.abs(wide(d)) * 0.5;

/** Rides with the vehicle that is nearest; from one it goes to the next. */
function ride(s: State) {
  if (s.way === "ride") {
    // Out again, beside it.
    s.eye = above(add(s.eye, [0, 0, 0]), EYES + FEET);
    s.pitch = 0;
    return walk(s);
  }
  let best = Infinity;
  for (const m of engine.land.moving()) {
    const t = m.ready ? engine.get(m.id, "transform") : undefined;
    if (!t) continue;
    const d = Math.hypot(t.translation[0] - s.eye[0], t.translation[1] - s.eye[1], t.translation[2] - s.eye[2]);
    if (d < best) {
      best = d;
      s.ride = m.id;
    }
  }
  if (best === Infinity) return;
  leave(s, "ride");
  const [x, , z] = front(engine.get(s.ride!, "transform")!.rotation);
  s.heading = Math.atan2(x, -z);
  [s.yaw, s.pitch] = [0, -0.2];
}

/** To one of the places the world's file names. */
function look(s: State, n: number) {
  const views = engine.land.views();
  if (!views.length) return;
  s.view = n % views.length;
  const v = views[s.view];
  const d = add(v.to, v.at, -1);
  s.eye = [...v.at];
  s.yaw = Math.atan2(d[0], -d[2]);
  s.pitch = clamp(Math.atan2(d[1], Math.hypot(d[0], d[2])), -1.5, 1.5);
  s.speed = [0, 0, 0];
  s.wet = v.rain;
  s.name = 4;
  show(s, "place-name", v.name);
  const day = engine.find("Day");
  const now = day === undefined ? undefined : engine.get(day, "day");
  if (day !== undefined && now) engine.set(day, "day", { ...now, hour: v.hour, rain: v.rain ? 0.85 : 0 });
}

export function onStart(s: State) {
  Object.assign(s, {
    way: "fly", yaw: 0, pitch: 0, eye: [0, 12, 40], speed: [0, 0, 0], heading: 0, view: 0,
    wet: false, help: true, held: {}, shown: {}, name: 0, door: undefined, models: { ready: -1, since: 0 },
  });
  look(s, 0);
  // Where the first view is one of somebody who stands there, one stands there.
  const ground = engine.land.height(s.eye[0], s.eye[2]);
  if (ground === undefined || s.eye[1] - ground < 4) walk(s);
}

export function onUpdate(s: State, dt: number) {
  if (pressed(s, "fly")) {
    if (s.way === "fly") walk(s);
    else {
      const rode = s.way === "ride";
      leave(s, "fly");
      if (rode) s.yaw += s.heading;
      s.speed = [0, 0, 0];
    }
  }
  s.door = s.way === "walk" ? engine.moves.at(s.eye, ahead(s.yaw, s.pitch)) : undefined;
  if (pressed(s, "ride") && !open(s)) ride(s);
  if (pressed(s, "next_view")) {
    leave(s, "fly");
    look(s, s.view + 1);
  }
  if (pressed(s, "help")) s.help = !s.help;
  if (pressed(s, "rain")) s.wet = !s.wet;

  // The mouse moves by pixels, keys and sticks by time.
  s.yaw += engine.input("look_x") * 0.22 + engine.input("turn_x") * dt * 1.7;
  s.pitch += -engine.input("look_y") * 0.2 + engine.input("turn_y") * dt * 1.2;
  s.pitch = clamp(s.pitch, -1.5, 1.5);

  let speed = 0;
  let eye = s.eye;
  let [yaw, pitch] = [s.yaw, s.pitch];
  const fast = engine.input("fast") > 0.5;
  const [x, y] = [engine.input("move_x"), engine.input("move_y")];
  if (s.way === "walk" && s.walker !== undefined) {
    const [sin, cos] = [Math.sin(s.yaw), Math.cos(s.yaw)];
    const long = Math.max(1, Math.hypot(x, y));
    const direction: [number, number] = [(x * cos + y * sin) / long, (x * sin - y * cos) / long];
    const c = engine.get(s.walker, "character")!;
    engine.set(s.walker, "character", { ...c, speed: fast ? RUN : WALK });
    engine.set(s.walker, "move-intent", { direction, jump: engine.input("up") > 0.5 });
    const at = engine.get(s.walker, "transform")!.translation;
    const to = add(at, [0, EYES, 0]);
    // Steps and kerbs are not felt as jolts.
    eye = [to[0], s.eye[1] + (to[1] - s.eye[1]) * ease(dt, 14), to[2]];
    if (Math.abs(to[1] - eye[1]) > 0.6) eye = to;
    speed = Math.hypot(to[0] - s.eye[0], to[2] - s.eye[2]) / dt;
  } else if (s.way === "ride" && s.ride !== undefined && engine.get(s.ride, "transform")) {
    if (Math.hypot(x, y) > 0.5) return ride(s);
    const t = engine.get(s.ride, "transform")!;
    const of = engine.land.moving().find((m) => m.id === s.ride)!;
    const [fx, , fz] = front(t.rotation);
    const turn = Math.atan2(fx, -fz) - s.heading;
    s.heading += Math.atan2(Math.sin(turn), Math.cos(turn)) * ease(dt, 3);
    s.pitch = clamp(s.pitch, -1.2, 0.5);
    [yaw, pitch] = [s.heading + s.yaw, s.pitch];
    const [, high, long] = of.size;
    const back = 3.5 + long * 1.05 + high;
    eye = above(add(add(t.translation, [0, high * 0.75 + 0.6, 0]), ahead(yaw, pitch), -back), 0.5);
    speed = of.speed;
  } else {
    const up = engine.input("up") - engine.input("down");
    const [f, sin, cos] = [ahead(s.yaw, s.pitch), Math.sin(s.yaw), Math.cos(s.yaw)];
    let want = add(add([0, up, 0], f, y), [cos, 0, sin], x);
    const long = Math.max(1, Math.hypot(...want));
    want = want.map((v) => (v / long) * (fast ? FAST : FLY)) as Vec3;
    s.speed = add(s.speed, add(want, s.speed, -1), ease(dt, 5));
    eye = above(add(s.eye, s.speed, dt), 0.5);
    speed = Math.hypot(...s.speed);
  }
  s.eye = eye;

  const camera = engine.find("Camera");
  if (camera !== undefined) engine.set(camera, "transform", { translation: eye, rotation: turned(yaw, pitch) });

  const day = engine.find("Day");
  const now = day === undefined ? undefined : engine.get(day, "day");
  if (day !== undefined && now) {
    const rain = clamp(now.rain! + (s.wet ? dt : -dt) * 0.3, 0, s.wet ? 0.85 : 1);
    const hour = (now.hour! + (engine.input("time") > 0.5 ? dt * 1.2 : 0)) % 24;
    if (rain !== now.rain || hour !== now.hour) engine.set(day, "day", { ...now, hour, rain });
    const minutes = Math.floor(hour * 60);
    const two = (n: number) => String(n).padStart(2, "0");
    show(s, "time", `${two(Math.floor(minutes / 60))}:${two(minutes % 60)}`);
    show(s, "sky", rain > 0.35 ? "Rain" : rain > 0.05 ? "Clouds" : hour < 5.5 || hour > 20.5 ? "Stars" : "Clear");
  }
  show(s, "way", { walk: "On foot", fly: "In the air", ride: "Riding along" }[s.way]);
  show(s, "speed", `${Math.round(speed * 3.6)} km/h`);
  visible(s, "keys", s.help);
  visible(s, "door", s.door !== undefined);
  if (s.door) show(s, "door-text", `${shut(s.door) ? "Open" : "Shut"}: ${s.door.label.replace(/ \d+$/, "")}`);
  s.name -= dt;
  visible(s, "place", s.name > 0);
  models(s);
}

/** The first time the models of a world are made on this PC, while it runs. */
function models(s: State) {
  const { ready, all } = engine.land.pieces();
  if (ready !== s.models.ready) s.models = { ready, since: engine.time() };
  // One that cannot be made must not be waited for.
  const making = ready < all && engine.time() - s.models.since < 240;
  visible(s, "making", making);
  if (making) show(s, "making-text", `Making the models of this world: ${ready} of ${all}`);
}
