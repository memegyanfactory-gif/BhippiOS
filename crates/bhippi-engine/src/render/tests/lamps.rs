//! The lamps of vehicles ("Lamps" in docs/vehicles/CONTRACT.md) in the
//! game's picture.
use bhippi_formats::glb_scene::{
    Scene as File, SceneLamp, SceneLight, SceneMaterial, SceneMesh, SceneNode, write_scene,
};
use bhippi_formats::{LampFunction, LampLight, LampShape, far};

use super::worn::{apart, block, model, picture};
use super::*;
use crate::lamps::{self, Lamps, Lights, Turn};

const DT: f32 = 1. / 60.;

/// A strip of light at x 0.2 to 1 on one side of the middle, U outwards,
/// that looks ahead or back.
fn strip(side: f32, z: f32, material: usize) -> SceneMesh {
    let mut m = SceneMesh { material, ..Default::default() };
    for [t, y] in [[0., 0.4], [1., 0.4], [1., 0.6], [0., 0.6]] {
        m.positions.push([side * (0.2 + 0.8 * t), y, z]);
        m.normals.push([0., 0., z.signum()]);
        m.uvs.push([t, y]);
    }
    m.indices = if side * z > 0. { vec![0, 1, 2, 0, 2, 3] } else { vec![0, 2, 1, 0, 3, 2] };
    m
}

/// A dark box 4 m long: in front the daytime strips that also signal, with
/// emergency lights above them, at the rear the tail lamps that also brake
/// and signal, and one to reverse.
fn car(dir: &Path) {
    let lamp = |side, plain: V3, gives: &[(&'static str, V3)]| SceneMaterial {
        name: format!("lamp {side}"),
        base_color: [0.02, 0.02, 0.02, 1.],
        emissive: plain.map(|v| v / 10.),
        emissive_strength: 10.,
        lamp: Some(SceneLamp { side, gives: gives.to_vec() }),
        ..Default::default()
    };
    let (white, red, amber) = ([6.; 3], [1.4, 0.03, 0.02], [9., 2.6, 0.12]);
    let front = |side| lamp(side, white, &[("day", white), ("turn", amber)]);
    let rear = |side| lamp(side, red, &[("tail", red), ("brake", [9., 0.2, 0.1]), ("turn", amber)]);
    let materials = vec![
        SceneMaterial { base_color: [0.02, 0.02, 0.02, 1.], ..Default::default() },
        front("left"),
        front("right"),
        rear("left"),
        rear("right"),
        lamp("both", [0.; 3], &[("reverse", white)]),
        lamp("both", [0.; 3], &[("flash", [0.3, 1.2, 14.])]),
        lamp("both", [0.; 3], &[("flash", [14., 0.2, 0.1])]),
    ];
    let mut back = block([0.2, 0.2, 0.02], 1, 5);
    for p in &mut back.positions {
        *p = [p[0], p[1] + 0.4, p[2] - 2.01];
    }
    // Blue to the left and red to the right, half a round apart.
    let flash = |side: f32, place: f32, material| {
        let mut m = strip(side, 2.01, material);
        m.positions.iter_mut().for_each(|p| p[1] += 0.3);
        m.uvs.iter_mut().for_each(|uv| uv[0] = place);
        m
    };
    let meshes = vec![
        flash(1., 0., 6),
        flash(-1., 0.5, 7),
        block([2., 1., 4.], 1, 0),
        strip(1., 2.01, 1),
        strip(-1., 2.01, 2),
        strip(1., -2.01, 3),
        strip(-1., -2.01, 4),
        back,
    ];
    let light = |kind, group, x: f32, z: f32| SceneLight {
        kind,
        group,
        p: vec![[x, 0.5, z]],
        r: 0.05,
        dir: [0., 0., z.signum()],
    };
    let mut lights = vec![light("spot", "reverse", 0., -2.)];
    for x in [0.7, -0.7] {
        lights.push(light("beam", "beam", x, 2.));
        lights.push(SceneLight { p: vec![[x, 0.8, 2.]], ..light("spot", "flash", x, 2.) });
        for (group, z) in [("turn", 2.), ("turn", -2.), ("tail", -2.), ("brake", -2.)] {
            lights.push(light("strip", group, x, z));
        }
    }
    let node = SceneNode { name: "body".into(), meshes, ..Default::default() };
    let name = "car.glb".into();
    let file = File { name, nodes: vec![node], materials, lights, ..Default::default() };
    std::fs::write(dir.join("car.glb"), write_scene(&file).unwrap()).unwrap();
}

/// No light but that of lamps.
pub(super) fn night(w: &mut World) {
    let e = put(w, "night", Transform::default());
    let black = [0.; 3];
    let env = Environment { show_sky: false, background: black, ..Default::default() };
    w.insert(e, Environment { mode: EnvironmentMode::None, ..env });
}

/// Two of them side by side, one turned away: the places in the picture of
/// something on the first (seen from ahead) and on the second (from behind).
fn front_and_rear(
    w: &mut World,
    size: (u32, u32),
) -> ([Entity; 2], impl Fn(usize, V3) -> [u32; 2] + use<>) {
    let on = level_camera(w, [0., 0.5, 7.], 50., size);
    let ahead = model(w, "car.glb", [-1.4, 0., 0.]);
    let away = model(w, "car.glb", [1.4, 0., 0.]);
    w.get_mut::<Transform>(away).unwrap().rotation = [0., 1., 0., 0.];
    let place = move |which: usize, [x, y, z]: V3| {
        let p = if which == 0 { [x - 1.4, y, z] } else { [1.4 - x, y, -z] };
        on(p).into()
    };
    ([ahead, away], place)
}

/// What somebody would call a colour of the picture.
pub(super) fn called(c: [u8; 3]) -> &'static str {
    match c.map(i32::from) {
        [r, g, b] if r.max(g).max(b) < 40 => "dark",
        [r, g, b] if r.min(g).min(b) > 200 => "white",
        [r, g, b] if r > 200 && (90..190).contains(&g) && b < g / 2 => "amber",
        [r, g, b] if r > 110 && g < 80 && b < 80 => "red",
        [r, g, b] if b > 200 && r < 140 && g < 180 => "blue",
        _ => "something else",
    }
}

/// What each lamp shows in each state, on its side and never on the other.
#[test]
fn a_lamp_shows_what_is_on_and_a_signal_keeps_to_its_side() {
    let dir = project("lamps");
    let Some(mut r) = renderer(&dir) else { return };
    car(&dir);
    let size = (240, 120);
    let mut w = World::new();
    night(&mut w);
    let (cars, on) = front_and_rear(&mut w, size);
    let mut shows = |lamps: Option<Lamps>| -> Vec<&'static str> {
        for e in cars {
            match lamps {
                Some(l) => drop(w.insert(e, Lamps { real_lights: false, glare: 0., ..l })),
                None => drop(w.remove::<Lamps>(e)),
            }
        }
        let f = picture(&mut r, &w, size);
        let seen = |which, x, z| {
            let [x, y] = on(which, [x, 0.5, z]);
            called(px(&f, x, y))
        };
        // In front left and right, at the rear left, right and in the middle.
        vec![
            seen(0, 0.6, 2.),
            seen(0, -0.6, 2.),
            seen(1, 0.6, -2.),
            seen(1, -0.6, -2.),
            seen(1, 0., -2.),
        ]
    };
    let off = Lamps { lights: Lights::Off, ..Default::default() };
    let day = Lamps::default();
    let low = Lamps { lights: Lights::Low, ..day };
    let turn = |turn| Some(Lamps { turn, ..low });
    for (state, seen) in [
        // As its file says: the lamps of the evening.
        (None, ["white", "white", "red", "red", "dark"]),
        (Some(off), ["dark", "dark", "dark", "dark", "dark"]),
        (Some(day), ["white", "white", "dark", "dark", "dark"]),
        (Some(low), ["white", "white", "red", "red", "dark"]),
        (Some(Lamps { brake: 1., ..off }), ["dark", "dark", "red", "red", "dark"]),
        (Some(Lamps { reverse: true, ..off }), ["dark", "dark", "dark", "dark", "white"]),
        (turn(Turn::Left), ["amber", "white", "amber", "red", "dark"]),
        (turn(Turn::Right), ["white", "amber", "red", "amber", "dark"]),
        (turn(Turn::Hazard), ["amber", "amber", "amber", "amber", "dark"]),
    ] {
        assert_eq!(shows(state), seen, "{state:?}");
    }
}

/// The lit part runs from the middle outwards and then goes dark, while the
/// other side stays as it is to the last bit.
#[test]
fn a_signal_runs_outwards_in_the_picture() {
    let dir = project("lamps-sweep");
    let Some(mut r) = renderer(&dir) else { return };
    car(&dir);
    let size = (240, 120);
    let mut w = World::new();
    night(&mut w);
    let (cars, on) = front_and_rear(&mut w, size);
    let lamps = Lamps { real_lights: false, glare: 0., turn: Turn::Left, ..Default::default() };
    for e in cars {
        w.insert(e, lamps);
    }
    let mut shot = |w: &World| {
        let f = picture(&mut r, w, size);
        let along = [0.1, 0.35, 0.65, 0.9].map(|t| {
            let [x, y] = on(0, [0.2 + 0.8 * t, 0.5, 2.]);
            called(px(&f, x, y))
        });
        // The first one's right half lies left of its middle.
        let [middle, _] = on(0, [0.1, 0.5, 2.]);
        let other = (0..size.1).flat_map(|y| (0..middle).map(move |x| [x, y]));
        (along, other.map(|[x, y]| px(&f, x, y)).collect::<Vec<_>>())
    };
    let (still, right) = shot(&w);
    assert_eq!(still, ["amber"; 4], "in a scene that does not run");
    let mut seen = Vec::new();
    for _ in 0..40 {
        lamps::step(&mut w, DT);
        let (along, other) = shot(&w);
        assert!(other == right, "the right side stays as it is");
        if seen.last() != Some(&along) {
            seen.push(along);
        }
    }
    let lit = |n: usize| std::array::from_fn(|i| if i < n { "amber" } else { "dark" });
    for n in 0..=4 {
        assert!(seen.contains(&lit(n)), "{n} of 4 lit: {seen:?}");
    }
    let order: Vec<usize> =
        (1..=4).map(|n| seen.iter().position(|s| *s == lit(n)).unwrap()).collect();
    assert!(order.is_sorted(), "{seen:?}");
}

/// Emergency lights flash twice each and take turns, on the car and on the
/// road before it.
#[test]
fn emergency_lights_take_turns_in_the_picture() {
    let dir = project("lamps-flash");
    let Some(mut r) = renderer(&dir) else { return };
    car(&dir);
    let size = (240, 120);
    let mut w = World::new();
    night(&mut w);
    let (cars, on) = front_and_rear(&mut w, size);
    let floor = put(&mut w, "floor", Transform { scale: [40., 1., 40.], ..Default::default() });
    let surface = Surface { color: [0.6, 0.6, 0.6, 1.], roughness: 1., ..Default::default() };
    let primitive = Some(Primitive::Plane);
    w.insert(floor, MeshRenderer { primitive, surface, ..Default::default() });
    w.insert(cars[0], Lamps { lights: Lights::Off, flash: true, ..Default::default() });
    let mut roads = Vec::new();
    let mut shot = |w: &World| {
        let f = picture(&mut r, w, size);
        let [left, right] =
            [0.6, -0.6].map(|x| on(0, [x, 0.8, 2.])).map(|[x, y]| called(px(&f, x, y)));
        // A bright light is paler in the picture than it is.
        let [x, y] = on(0, [0., 0., 3.]);
        let [red, _, blue] = px(&f, x, y).map(i32::from);
        let road = match (red > 30 && red * 2 > blue, blue > 30 && blue * 2 > red) {
            (false, false) => "dark",
            (true, false) => "red",
            (false, true) => "blue",
            _ => "both",
        };
        roads.push([red, blue]);
        [left, right, road]
    };
    assert_eq!(shot(&w), ["blue", "red", "both"], "in a scene that does not run");
    let mut seen = Vec::new();
    for _ in 0..48 {
        lamps::step(&mut w, DT);
        let now = shot(&w);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    let (dark, blue, red) = (["dark"; 3], ["blue", "dark", "blue"], ["dark", "red", "red"]);
    assert_eq!(seen, [blue, dark, blue, dark, red, dark, red, dark, blue], "road {roads:?}");
}

/// A model without `lamps` looks as its file says, which is how it looks
/// with its lamps on; and a thing that has none of them is told about once.
#[test]
fn lamps_are_left_alone_without_the_component() {
    let dir = project("lamps-plain");
    let Some(mut r) = renderer(&dir) else { return };
    car(&dir);
    let size = (120, 60);
    let mut w = World::new();
    night(&mut w);
    let (cars, _) = front_and_rear(&mut w, size);
    let plain = picture(&mut r, &w, size);
    let low = Lamps { lights: Lights::Low, real_lights: false, glare: 0., ..Default::default() };
    for e in cars {
        w.insert(e, low);
    }
    assert!(picture(&mut r, &w, size).bgra == plain.bgra);

    let file =
        SceneNode { name: "body".into(), meshes: vec![block([1.; 3], 1, 0)], ..Default::default() };
    let file = File {
        name: "box".into(),
        nodes: vec![file],
        materials: vec![SceneMaterial::default()],
        ..Default::default()
    };
    std::fs::write(dir.join("box.glb"), write_scene(&file).unwrap()).unwrap();
    let thing = model(&mut w, "box.glb", [0., 0., -4.]);
    r.render(&w, &[], &[], size.0, size.1).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    w.insert(thing, low);
    for _ in 0..2 {
        r.render(&w, &[], &[], size.0, size.1).unwrap();
    }
    assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
    assert!(r.errors[0].contains("box.glb") && r.errors[0].contains("`lamps`"), "{:?}", r.errors);
}

/// How much redder a colour is than grey.
fn red(c: [u8; 3]) -> i32 {
    let [r, g, b] = c.map(i32::from);
    r - (g + b) / 2
}

/// The lamps themselves are as red as a picture can show, both of them; what
/// tells a brake lamp from a tail lamp is the light around it.
#[test]
fn a_brake_lamp_outshines_a_tail_lamp_by_day_and_by_night() {
    let dir = project("lamps-glare");
    let Some(mut r) = renderer(&dir) else { return };
    car(&dir);
    let size = (240, 120);
    for sunlit in [true, false] {
        let mut w = World::new();
        if sunlit {
            super::worn::daylight(&mut w);
        } else {
            night(&mut w);
        }
        let ([_, away], on) = front_and_rear(&mut w, size);
        let mut around = |lamps: Lamps| {
            w.insert(away, Lamps { real_lights: false, ..lamps });
            let f = picture(&mut r, &w, size);
            // Above the lamp and below it, on the dark body.
            [0.66, 0.34].map(|y| {
                let [x, y] = on(1, [0.7, y, -2.]);
                red(px(&f, x, y))
            })
        };
        let off = Lamps { lights: Lights::Off, ..Default::default() };
        let tail = Lamps { lights: Lights::Low, ..off };
        let brake = Lamps { brake: 1., ..tail };
        let [off, tail, brake] = [off, tail, brake].map(&mut around);
        let told = format!("sunlit {sunlit}: off {off:?}, tail {tail:?}, brake {brake:?}");
        for k in 0..2 {
            assert!(off[k] <= 1 && tail[k] < 60 && brake[k] > tail[k] + 25, "{told}");
        }
        assert!(around(Lamps { glare: 0., ..Lamps { brake: 1., ..Default::default() } }) == off);
    }
}

/// In a street full of traffic nobody waits for a whole model because of its
/// lamps: they glare from the version for farther off.
#[test]
fn glare_needs_no_whole_model() {
    let dir = project("lamps-far");
    let Some(mut r) = renderer(&dir) else { return };
    car(&dir);
    let mut w = World::new();
    night(&mut w);
    let one = model(&mut w, "car.glb", [0.; 3]);
    w.insert(one, Lamps { brake: 1., auto: false, ..Default::default() });
    lamps::step(&mut w, DT);
    let behind = |r: &mut GameRenderer| r.glares(&w, [0., 1., -12.], [0., 0., 1.], 1.).len();
    let whole = behind(&mut r);
    assert!(whole >= 2, "both brake lamps: {whole}");
    let mut car = bhippi_formats::read(&dir.join("car.glb")).unwrap();
    for (glb, step) in far::versions(&mut car).unwrap().into_iter().zip(1..) {
        std::fs::write(dir.join(far::beside("car.glb", step)), glb).unwrap();
    }
    (r.models, r.versions) = Default::default();
    assert_eq!(behind(&mut r), whole);
    assert!(!r.models.contains_key("car.glb") && r.models.contains_key("car.far1.glb"));
    std::fs::remove_dir_all(&dir).ok();
}

/// Glare lies over what stands beside its lamp, as light in a lens does, and
/// goes as a whole when the lamp is hidden. The HUD lies over it.
#[test]
fn glare_goes_with_its_lamp() {
    let dir = project("lamps-hidden");
    let Some(mut r) = renderer(&dir) else { return };
    car(&dir);
    let size = (240, 120);
    let mut w = World::new();
    night(&mut w);
    let ([ahead, _], on) = front_and_rear(&mut w, size);
    let signal = Lamps { turn: Turn::Hazard, real_lights: false, ..Default::default() };
    // Of soot, so that only glare can be seen on it.
    let soot = Surface { color: [0., 0., 0., 1.], roughness: 1., ..Default::default() };
    let board = put(&mut w, "board", Transform::default());
    w.insert(board, MeshRenderer { surface: soot, ..Default::default() });
    let mut shot = |at: V3, scale: V3, glare: f32| {
        *w.get_mut::<Transform>(board).unwrap() =
            Transform { translation: at, scale, ..Default::default() };
        w.insert(ahead, Lamps { glare, ..signal });
        picture(&mut r, &w, size)
    };
    // A post one metre before the car, beside the line to its left lamp.
    let (post, thin) = ([-0.4, 0.5, 3.], [0.1, 1.4, 0.1]);
    let [x, y] = on(0, [1., 0.5, 3.05]);
    assert_eq!(px(&shot(post, thin, 0.), x, y), [0; 3], "the post itself");
    let lit = shot(post, thin, 1.);
    assert!(luma(px(&lit, x, y)) > 12., "glare over the post: {:?}", px(&lit, x, y));
    // A wall before all of the car.
    let (wall, wide) = ([-1.4, 1., 3.], [3., 3., 0.1]);
    assert!(shot(wall, wide, 1.).bgra == shot(wall, wide, 0.).bgra, "nothing of it is left");
    // More of it in fog, and never over the HUD.
    let fog = shot(post, thin, 3.);
    assert!(luma(px(&fog, x, y)) > luma(px(&lit, x, y)) + 10.);
    let panel = widget("p", UiKind::Panel, [0., 0., 240., 120.], None, [0., 1., 0., 1.]);
    let f = r.render(&w, &[], &[panel], size.0, size.1).unwrap();
    assert!(f.bgra.as_chunks::<4>().0.iter().all(|p| p[..3] == [0, 255, 0]));
}

/// The editor shows it in the lit view, over polished floors and glass and
/// under the line around what is chosen; its own shadings have none.
#[test]
fn glare_shows_in_the_editor() {
    let dir = project("lamps-editor");
    let Some(mut r) = renderer(&dir) else { return };
    car(&dir);
    let size = (240, 120);
    let mut w = World::new();
    night(&mut w);
    let ([ahead, _], _) = front_and_rear(&mut w, size);
    let floor = put(&mut w, "floor", Transform { scale: [12., 1., 12.], ..Default::default() });
    let polished = Surface { metallic: 1., roughness: 0.05, ..Default::default() };
    let primitive = Some(Primitive::Plane);
    w.insert(floor, MeshRenderer { primitive, surface: polished, ..Default::default() });
    let id = w.stable_id(ahead).unwrap();
    let mut shot = |shading, glare| {
        let lamps = Lamps { turn: Turn::Hazard, real_lights: false, ..Default::default() };
        w.insert(ahead, Lamps { glare, ..lamps });
        let mut s = Selection::default();
        s.views.set(vec![ViewState { shading, ..Default::default() }], 0);
        s.choose(Some(id), &[]);
        r.selection = Some(s);
        let f = picture(&mut r, &w, size);
        let ids = r.selection.as_ref().unwrap().has_ids();
        assert!(ids && r.screens.is_some());
        f
    };
    let mut brighter = |shading| {
        let [with, without] = [1., 0.].map(|glare| shot(shading, glare));
        let all = (0..size.1).flat_map(|y| (0..size.0).map(move |x| (x, y)));
        all.filter(|(x, y)| luma(px(&with, *x, *y)) > luma(px(&without, *x, *y)) + 8.).count()
    };
    let (lit, solid) = (brighter(Shading::Lit), brighter(Shading::Solid));
    assert!(lit > 40 && solid == 0, "{lit} brighter places, {solid} in the editor's own shading");
}

/// A lamp given by its middle and half its width: only a bar becomes one.
#[test]
fn a_wide_low_lamp_glares_as_a_bar() {
    let form = |scale: V3| {
        let mut m = block(scale, 1, 0);
        let middle = [3., 1.4 - scale[1] / 2., -2.];
        m.positions.iter_mut().for_each(|p| *p = math::add(*p, middle));
        let light = |radius| LampLight {
            shape: LampShape::Spot,
            function: LampFunction::Brake,
            points: vec![[3., 1.4, -2.]],
            radius,
            dir: [0., 0., -1.],
            node: None,
        };
        [glare::bar(&m.positions, &light(0.12)), glare::bar(&m.positions, &light(0.02))]
    };
    let [bar, small] = form([0.28, 0.02, 0.01]);
    let (mut ends, high) = bar.expect("a bar");
    ends.sort_by(|a, b| a[0].total_cmp(&b[0]));
    for (end, x) in ends.iter().zip([2.87, 3.13]) {
        let off = math::sub(*end, [x, 1.4, -2.]);
        assert!(math::dot(off, off).sqrt() < 0.006, "{ends:?}");
    }
    assert!((0.008..0.022).contains(&high), "{high}");
    assert!(small.is_none(), "one cell of many");
    assert!(form([0.14, 0.14, 0.05])[0].is_none(), "a round or square one");
}

/// One sees a position light from every side, a brake lamp only from behind;
/// headlamps dazzle who is ahead, though their glass looks outwards; and of
/// single lamps in a row that signal, each waits for its turn.
#[test]
fn position_lights_glare_all_around_and_rows_signal_in_turn() {
    let dir = project("lamps-around");
    let Some(mut r) = renderer(&dir) else { return };
    let lamp = |name: &str, side, gives: &[(&'static str, V3)]| SceneMaterial {
        name: name.into(),
        lamp: Some(SceneLamp { side, gives: gives.to_vec() }),
        ..Default::default()
    };
    let materials = vec![
        lamp("mast", "both", &[("day", [4.; 3])]),
        lamp("brake", "both", &[("brake", [9., 0.2, 0.1])]),
        lamp("turn", "left", &[("turn", [9., 2.6, 0.1])]),
        lamp("head", "both", &[("high", [14.; 3])]),
    ];
    let small = |at: V3, material, place: f32| {
        let mut m = block([0.05; 3], 1, material);
        m.positions
            .iter_mut()
            .for_each(|p| *p = [p[0] + at[0], p[1] + at[1] - 0.025, p[2] + at[2]]);
        m.uvs = vec![[place, 0.]; m.positions.len()];
        m
    };
    let row = [0.4, 0.6, 0.8].map(|x| ([x, 1., -2.], x * 2.5 - 1.));
    let mut meshes = vec![small([0., 3., 0.], 0, 0.), small([0., 1., -2.], 1, 0.)];
    meshes.extend(row.map(|(at, place)| small(at, 2, place)));
    let heads = [1., -1.].map(|side: f32| ([0.6 * side, 0.7, 2.], [0.41 * side, 0.05, 0.91]));
    meshes.extend(heads.map(|(at, _)| small(at, 3, 0.)));
    let light =
        |group, at: V3, dir: V3| SceneLight { kind: "spot", group, p: vec![at], r: 0.025, dir };
    let back = [0., 0., -1.];
    let mut lights =
        vec![light("day", [0., 3., 0.], [0., 0., 1.]), light("brake", [0., 1., -2.], back)];
    lights.extend(row.map(|(at, _)| light("turn", at, back)));
    lights.extend(heads.map(|(at, dir)| light("high", at, dir)));
    let node = SceneNode { name: "body".into(), meshes, ..Default::default() };
    let file = File {
        name: "mast.glb".into(),
        nodes: vec![node],
        materials,
        lights,
        ..Default::default()
    };
    std::fs::write(dir.join("mast.glb"), write_scene(&file).unwrap()).unwrap();

    let mut w = World::new();
    night(&mut w);
    let mast = model(&mut w, "mast.glb", [0.; 3]);
    let mut bright = |lamps: Lamps, steps: usize, from: V3| -> Vec<f32> {
        w.insert(mast, Lamps { auto: false, real_lights: false, ..lamps });
        (0..steps).for_each(|_| crate::lamps::step(&mut w, DT));
        let ahead = math::normalize(math::sub([0., 1., 0.], from));
        r.glares(&w, from, ahead, 1.).iter().map(|g| g.light[0]).collect()
    };
    // Both headlamps alike from ahead, and far less from where the glass of
    // one of them looks.
    let high = Lamps { lights: Lights::High, ..Default::default() };
    let [there, aside] =
        [[0., 0.7, 32.], [12., 0.7, 28.]].map(|from| bright(high, 1, from).split_off(1));
    assert!(there.len() == 2 && (there[0] - there[1]).abs() < 0.05 * there[0], "{there:?}");
    assert!(aside.iter().all(|a| *a < 0.1 * there[0]), "{aside:?} beside {there:?}");
    let mut seen = |lamps, steps, from| bright(lamps, steps, from).len();
    let (day, dark) = (Lamps::default(), Lamps { lights: Lights::Off, ..Default::default() });
    let (ahead, side, behind) = ([0., 2., 12.], [12., 2., 0.], [0., 2., -12.]);
    for from in [ahead, side, behind] {
        assert_eq!(seen(day, 1, from), 1, "the mast's light from {from:?}");
        assert_eq!(seen(dark, 1, from), 0);
    }
    let braking = Lamps { brake: 1., ..dark };
    assert_eq!([ahead, side, behind].map(|from| seen(braking, 1, from)), [0, 0, 1]);
    // One after the other.
    let signal = Lamps { turn: Turn::Left, sweep: 0.3, ..dark };
    let lit: Vec<usize> = (0..20).map(|_| seen(signal, 1, behind)).collect();
    assert!(lit.is_sorted() && lit[0] == 1 && lit.contains(&2) && lit[19] == 3, "{lit:?}");
}

/// At night the beams light the road ahead and signals flash on it, on
/// their side; by day, and with `real_lights` off, nothing does.
#[test]
fn lamps_light_up_the_night() {
    let dir = project("lamps-night");
    let Some(mut r) = renderer(&dir) else { return };
    car(&dir);
    let size = (160, 160);
    let scene = |lit: bool| {
        let mut w = World::new();
        // From high above: +X to the right, ahead (+Z) down in the picture.
        let c = put(
            &mut w,
            "camera",
            Transform {
                translation: [0., 40., 8.],
                rotation: rotation_x(-90.),
                ..Default::default()
            },
        );
        w.insert(c, Camera { fov: 60., ..Default::default() });
        let floor = Transform { scale: [80., 1., 80.], ..Default::default() };
        let floor = put(&mut w, "floor", floor);
        let surface = Surface { color: [0.6, 0.6, 0.6, 1.], roughness: 1., ..Default::default() };
        let primitive = Some(Primitive::Plane);
        w.insert(floor, MeshRenderer { primitive, surface, ..Default::default() });
        if lit {
            super::worn::daylight(&mut w);
        } else {
            night(&mut w);
        }
        let car = model(&mut w, "car.glb", [0.; 3]);
        (w, car)
    };
    let mut shot = |lit: bool, lamps: Lamps, step: f32| {
        let (mut w, car) = scene(lit);
        w.insert(car, lamps);
        lamps::step(&mut w, step);
        picture(&mut r, &w, size)
    };
    let half = 40. * 30f32.to_radians().tan();
    let at = |f: &Frame, x: f32, z: f32| {
        let [x, y] = [x, z - 8.].map(|v| ((v / half * 0.5 + 0.5) * 160.) as u32);
        luma(px(f, x, y))
    };
    let off = Lamps { lights: Lights::Off, ..Default::default() };
    let low = Lamps { lights: Lights::Low, ..off };
    let dark = shot(false, off, DT);
    assert!(at(&dark, 0., 8.) < 2.);
    let beams = shot(false, low, DT);
    for z in [6., 12., 20.] {
        assert!(at(&beams, 0., z) > 40., "{z} m ahead: {}", at(&beams, 0., z));
    }
    assert!(at(&beams, 0., -8.) < 25. && at(&beams, 9., 1.) < 25., "not behind or beside it");
    let full = shot(false, Lamps { lights: Lights::High, ..off }, DT);
    assert!(at(&full, 0., 28.) > at(&beams, 0., 28.) + 5., "full beams reach further");
    let own = shot(false, Lamps { real_lights: false, ..low }, DT);
    assert!(at(&own, 0., 8.) < 2., "without real lights the road stays dark");

    // The signal's glow, lit and dark, on the left only.
    let signal = |step: f32| (Lamps { turn: Turn::Left, sweep: 0., ..off }, step);
    let mut flash = |(lamps, step)| shot(false, lamps, step);
    let (lit, gone) = (flash(signal(DT)), flash(signal(0.5)));
    assert!(at(&lit, 0.7, 3.) > at(&lit, -2.5, 3.) + 15., "{}", at(&lit, 0.7, 3.));
    assert!(at(&gone, 0.7, 3.) < 2.);

    let (sun, sunlit) = (shot(true, off, DT), shot(true, low, DT));
    let road = |f: &Frame| [6., 12., 20.].map(|z| at(f, 0., z));
    assert_eq!(road(&sun), road(&sunlit), "nobody sees them by day");
    assert!(apart(&sun, &sunlit) < 0.2);
}

/// Of many vehicles the nearest throw their light, beams before glows, and
/// two of them cast shadows with it.
#[test]
fn the_nearest_vehicles_and_their_beams_go_first() {
    let dir = project("lamps-many");
    let Some(mut r) = renderer(&dir) else { return };
    car(&dir);
    let mut w = World::new();
    night(&mut w);
    let _ = level_camera(&mut w, [0., 2., 20.], 60., (64, 64));
    let lamps = Lamps { lights: Lights::Low, turn: Turn::Hazard, ..Default::default() };
    // The later ones stand nearer.
    for i in 0..12 {
        let e = model(&mut w, "car.glb", [0., 0., -60. + 6. * i as f32]);
        w.insert(e, lamps);
    }
    let behind = model(&mut w, "car.glb", [0., 0., 300.]);
    w.insert(behind, lamps);
    let (eye, ahead) = ([0., 2., 20.], [0., 0., -1.]);
    let all = r.lamp_light(&w, eye, ahead, 1.);
    let (beams, glows) = all.split_at(24);
    let bright = |s: &Source| s.light.intensity;
    assert!(beams.iter().all(|s| bright(s) > 1000.) && glows.iter().all(|s| bright(s) < 10.));
    assert_eq!(glows.len(), 12 * 5);
    for part in [beams, glows] {
        // In front and at the rear of each one: within a car's length.
        assert!(part.windows(2).all(|p| p[0].at[2] > p[1].at[2] - 4.6), "nearest first");
    }
    assert_eq!(beams.iter().map(|s| s.light.shadows).filter(|s| *s).count(), 4);
    assert!(beams[..4].iter().all(|s| s.light.shadows));
    assert!(r.lamp_light(&w, eye, ahead, 0.01).is_empty(), "by day");
    picture(&mut r, &w, (64, 64));
}
