use super::*;
use crate::sprite::tests::{test_pet, test_pet_json};
use crate::surface::Panel;

fn layout() -> Layout {
    Layout {
        bounds: Rect::new(0., 0., 1200., 800.),
        window: Some(Rect::new(0., 0., 1200., 800.)),
        panels: vec![
            Panel {
                key: "chat:a".into(),
                rect: Rect::new(0., 100., 600., 700.),
                chat: Some("a".into()),
                focused: true,
            },
            Panel {
                key: "chat:b".into(),
                rect: Rect::new(600., 300., 600., 500.),
                chat: Some("b".into()),
                focused: false,
            },
        ],
        floors: vec![],
        areas: vec![],
    }
}

/// Just the window: a floor and four edges.
fn open_layout(panels: Vec<Panel>) -> Layout {
    Layout {
        bounds: Rect::new(0., 0., 1200., 800.),
        window: Some(Rect::new(0., 0., 1200., 800.)),
        panels,
        floors: vec![],
        areas: vec![],
    }
}

fn panel(key: &str, rect: Rect) -> Panel {
    Panel { key: key.into(), rect, ..Default::default() }
}

fn engine() -> Engine {
    let tuning = Tuning { scale: 4., personality: Personality::Calm, reacts: true };
    let mut e = Engine::new(Arc::new(test_pet()), tuning, 42);
    e.set_layout(layout());
    e
}

/// A pet with every animation the moves use (all 8×8 test strips).
fn rich_pet(moves: &str, carry: &str) -> Arc<Pet> {
    let json = format!(
        r#"{{"id":"r","name":"Rich","personality":"calm","size":[8,8],"anchor":[4,7],
      "animations":{{
        "idle":{{"file":"idle.png","frames":2,"fps":4}},
        "walk":{{"file":"walk.png","frames":4,"fps":8}},
        "run":{{"file":"walk.png","frames":4,"fps":12}},
        "jump":{{"file":"walk.png","frames":4,"fps":8,"loop":false}},
        "fall":{{"file":"walk.png","frames":4,"fps":8}},
        "land":{{"file":"walk.png","frames":2,"fps":10,"loop":false}},
        "dragged":{{"file":"walk.png","frames":4,"fps":8}},
        "climb_wall":{{"file":"walk.png","frames":4,"fps":10,"anchor":[7,4]}},
        "wall_cling":{{"file":"idle.png","frames":2,"fps":4,"anchor":[7,4]}},
        "wall_slip":{{"file":"walk.png","frames":4,"fps":10,"anchor":[7,4]}},
        "pull_up":{{"file":"walk.png","frames":4,"fps":12,"loop":false,"anchor":[6,4]}},
        "wall_jump":{{"file":"walk.png","frames":4,"fps":12,"loop":false,"anchor":[7,4]}},
        "twist":{{"file":"walk.png","frames":4,"fps":12}},
        "ceiling":{{"file":"walk.png","frames":4,"fps":10,"anchor":[4,0]}},
        "tuck":{{"file":"walk.png","frames":4,"fps":12}},
        "hero_land":{{"file":"walk.png","frames":4,"fps":10,"loop":false}},
        "swing":{{"file":"walk.png","frames":4,"fps":8,"anchor":[4,0]}},
        "web_shoot":{{"file":"walk.png","frames":4,"fps":16,"loop":false}},
        "leap_crouch":{{"file":"walk.png","frames":4,"fps":12,"loop":false}},
        "leap":{{"file":"walk.png","frames":4,"fps":10}},
        "smash_land":{{"file":"walk.png","frames":4,"fps":10,"loop":false}},
        "fly":{{"file":"walk.png","frames":4,"fps":10,"motion":"fly"}},
        "fly_dash":{{"file":"walk.png","frames":4,"fps":10}},
        "takeoff":{{"file":"walk.png","frames":4,"fps":12,"loop":false}},
        "beam":{{"file":"walk.png","frames":4,"fps":12,"loop":false}},
        "fly_fire":{{"file":"walk.png","frames":4,"fps":12,"loop":false}},
        "glide":{{"file":"walk.png","frames":4,"fps":8}},
        "grapple":{{"file":"walk.png","frames":4,"fps":12,"loop":false}},
        "zip":{{"file":"walk.png","frames":4,"fps":12}},
        "perch":{{"file":"idle.png","frames":2,"fps":4}},
        "dash_slash":{{"file":"walk.png","frames":4,"fps":12,"afterimages":true}},
        "roar":{{"file":"walk.png","frames":4,"fps":8,"loop":false}}}},
      "signature":["roar"],
      "moves":{moves},
      "carry":{carry},
      "reactions":{{"failed":"roar"}},
      "effects":{{"spark":{{"file":"fx.png","frames":2,"size":[2,2],"anim":"roar"}}}}}}"#
    );
    Arc::new(test_pet_json(&json))
}

fn on_floor(pet: Arc<Pet>, layout: Layout, x: f32, seed: u64) -> Engine {
    let tuning = Tuning { scale: 4., personality: Personality::Calm, reacts: true };
    let mut e = Engine::new(pet, tuning, seed);
    e.set_layout(layout);
    e.drop_at(Vec2::new(x, 760.));
    for _ in 0..120 {
        e.tick(1. / 60.);
        if e.body.ground.is_some() && e.state_name() != "land" {
            break;
        }
    }
    assert!(e.body.ground.is_some(), "{}", e.debug_line());
    e.plan.clear();
    e.set_state(State::Idle { until: e.time + 100. });
    e
}

fn run(e: &mut Engine, secs: f32) {
    for _ in 0..(secs * 60.) as u32 {
        e.tick(1. / 60.);
    }
}

/// The whole sprite and every effect window inside the area it is in.
fn assert_inside(e: &Engine) {
    let (l, t, w, h) = e.sprite_box();
    let b = Rect::new(l, t, w, h);
    let inside = |r: &Rect| {
        e.layout.areas().iter().any(|a| {
            r.x >= a.x - 0.01
                && r.y >= a.y - 0.01
                && r.right() <= a.right() + 0.01
                && r.bottom() <= a.bottom() + 0.01
        })
    };
    assert!(inside(&b), "sprite {b:?} outside: {}", e.debug_line());
    if let Some(fx) = e.fx_box() {
        assert!(inside(&fx), "effects {fx:?} outside: {}", e.debug_line());
    }
}

/// Runs until `done`, checking it stays inside; returns the states seen.
fn run_until(
    e: &mut Engine,
    secs: f32,
    mut done: impl FnMut(&Engine) -> bool,
) -> (bool, std::collections::BTreeSet<String>) {
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..(secs * 60.) as u32 {
        e.tick(1. / 60.);
        assert_inside(e);
        seen.insert(e.state_name().to_string());
        seen.insert(format!("anim:{}", e.anim()));
        if done(e) {
            return (true, seen);
        }
    }
    (false, seen)
}

#[test]
fn starts_standing_on_the_widest_panel() {
    let e = engine();
    assert!(e.is_placed());
    assert_eq!(e.body.ground.as_deref(), Some("chat:a"));
    assert_eq!(e.body.pos.y, 100.);
    assert_eq!(e.state_name(), "idle");
}

#[test]
fn drop_falls_to_the_edge_below_and_lands() {
    let mut e = engine();
    let feet = e.body.pos;
    e.grab(Vec2::new(feet.x, feet.y - 10.));
    assert_eq!(e.state_name(), "dragged");
    assert_eq!(e.anim(), e.pet.manifest.resolve("dragged"));
    e.drag_to(Vec2::new(900., 40.));
    assert!(e.body.pos.x > 880., "{}", e.debug_line());
    e.release();
    assert_eq!(e.state_name(), "air");
    let mut landed = false;
    for _ in 0..600 {
        e.tick(1. / 60.);
        if e.body.ground.is_some() {
            landed = true;
            break;
        }
    }
    assert!(landed);
    assert_eq!(e.body.ground.as_deref(), Some("chat:b"));
    assert_eq!(e.body.pos.y, 300.);
}

#[test]
fn a_vanished_panel_drops_it_to_the_floor() {
    let mut e = engine();
    let mut l = layout();
    l.panels.remove(0);
    e.set_layout(l);
    run(&mut e, 4.);
    assert_eq!(e.body.ground.as_deref(), Some("floor"));
    assert_eq!(e.body.pos.y, 800.);
}

#[test]
fn rides_along_when_the_window_moves() {
    let mut e = engine();
    let x = e.body.pos.x;
    let mut l = layout();
    for p in &mut l.panels {
        p.rect.x += 50.;
        p.rect.y += 30.;
    }
    l.bounds.x += 50.;
    l.bounds.y += 30.;
    e.set_layout(l);
    assert_eq!(e.body.pos.y, 130.);
    assert!((e.body.pos.x - (x + 50.)).abs() < 0.01);
}

#[test]
fn chat_events_become_reactions() {
    let mut e = engine();
    e.set_chats(&[("a".into(), ChatState::Idle), ("b".into(), ChatState::Idle)]);
    // The first snapshot is only remembered.
    assert!(e.queue.is_empty());
    e.set_chats(&[("a".into(), ChatState::Idle), ("b".into(), ChatState::Running)]);
    assert_eq!(e.queue.front(), Some(&Reaction::ChatStarted("b".into())));
    e.tick(0.01);
    assert_eq!(e.anim(), e.pet.manifest.resolve("alert"));
    // It goes to chat b's panel (a jump from panel a), then stays busy there.
    run(&mut e, 8.);
    assert_eq!(e.body.ground.as_deref(), Some("chat:b"));
    e.set_chats(&[("a".into(), ChatState::Idle), ("b".into(), ChatState::Error)]);
    assert_eq!(e.queue.back(), Some(&Reaction::Failed("b".into())));
    e.set_chats(&[("a".into(), ChatState::Waiting), ("b".into(), ChatState::Error)]);
    assert_eq!(e.queue.back(), Some(&Reaction::NeedsYou("a".into())));
    e.queue.clear();
    e.set_chats(&[("a".into(), ChatState::Running)]);
    // Waiting → running again is not a new start.
    assert!(e.queue.is_empty());
    e.set_chats(&[("a".into(), ChatState::Idle)]);
    assert_eq!(e.queue.back(), Some(&Reaction::Done("a".into())));
}

#[test]
fn ignores_work_when_reactions_are_off() {
    let mut e = engine();
    e.set_tuning(Tuning { reacts: false, ..e.tuning() });
    e.set_chats(&[("a".into(), ChatState::Idle)]);
    e.set_chats(&[("a".into(), ChatState::Running)]);
    assert!(e.queue.is_empty());
}

#[test]
fn typing_makes_it_sit_and_watch() {
    let mut e = engine();
    run(&mut e, 0.2);
    e.react(Reaction::Typing);
    run(&mut e, 0.5);
    if e.state_name() == "air" || e.state_name() == "land" {
        run(&mut e, 2.);
    }
    e.react(Reaction::Typing);
    e.tick(0.05);
    assert_eq!(e.state_name(), "sit");
    assert_eq!(e.anim(), e.pet.manifest.resolve("sit"));
}

#[test]
fn sleeps_after_five_idle_minutes_and_wakes() {
    let mut e = engine();
    e.set_user_idle(301.);
    // Whatever it was doing ends within a minute; then it sleeps.
    let mut slept = false;
    for _ in 0..60 * 60 {
        e.tick(1. / 60.);
        if e.state_name() == "sleep" {
            slept = true;
            break;
        }
    }
    assert!(slept);
    run(&mut e, 2.);
    assert!(!e.bubbles.is_empty(), "Zz");
    e.set_user_idle(0.5);
    assert_ne!(e.state_name(), "sleep");
}

#[test]
fn double_click_plays_the_signature_with_its_effect() {
    let mut e = engine();
    e.react(Reaction::DoubleClick);
    e.tick(0.01);
    assert_eq!(e.anim(), "spin");
    assert!(e.effects.iter().any(|f| f.fx == "spark"));
    assert!(e.fx_box().is_some());
    let mut c = Canvas::new(0, 0, 1200, 800);
    e.draw_fx(&mut c);
    assert!(!c.img.is_blank());
}

#[test]
fn hit_test_follows_the_sprite_pixels() {
    let e = engine();
    let (left, top, w, h) = e.sprite_box();
    assert_eq!((w, h), (32., 32.));
    // The 4×6 body sits at x 2..6, y 2..8 of the 8×8 frame (scale 4).
    assert!(e.hit(left + 3. * 4. + 1., top + 4. * 4. + 1.));
    assert!(!e.hit(left + 1., top + 1.));
    assert!(!e.hit(left - 5., top + 20.));
    // Feet on the panel edge.
    assert_eq!(top + h, e.body.pos.y);
}

#[test]
fn behaves_for_a_long_time_without_leaving_its_bounds() {
    for seed in 0..6 {
        let tuning = Tuning { scale: 3., personality: Personality::ALL[seed % 5], reacts: true };
        let mut e = Engine::new(Arc::new(test_pet()), tuning, seed as u64 + 1);
        e.set_layout(layout());
        e.set_cursor(Some(Vec2::new(300., 400.)));
        let mut states = std::collections::HashSet::new();
        for i in 0..60 * 120 {
            e.tick(1. / 60.);
            states.insert(e.state_name());
            if i % 900 == 0 {
                e.react(Reaction::DoubleClick);
            }
            assert_inside(&e);
            assert!(e.next_change() > 0.);
        }
        assert!(states.len() >= 3, "{states:?}");
    }
}

#[test]
fn still_pets_ask_for_few_frames() {
    let mut e = engine();
    e.set_state(State::Sit { until: e.time + 10. });
    e.bubbles.clear();
    e.effects.clear();
    assert!(!e.is_moving());
    // The test pet's sit falls back to idle: 2 frames at 4 fps.
    assert!(e.next_change() > 0.1);
    e.set_state(State::Walk { target: 400., run: false });
    assert!(e.is_moving());
    assert!((e.next_change() - 1. / 30.).abs() < 1e-6);
}

// ---------------------------------------------------------------- bounds

/// Two monitors of different heights, taskbars at the bottom.
fn two_monitors() -> Layout {
    let left = Rect::new(-1280., 200., 1280., 984.);
    let right = Rect::new(0., 0., 1920., 1032.);
    Layout {
        bounds: left.union(&right),
        areas: vec![left, right],
        window: Some(Rect::new(300., 200., 900., 600.)),
        panels: vec![],
        floors: vec![left, right],
    }
}

const ALL_MOVES: &str = r##"{"wall_climb":{"speed":60,"ceiling":true},"web_swing":{},
    "flight":{"kind":"jet","takeoff":"takeoff","hover":"fly","cruise":"fly_dash","beam":"beam"},
    "grapple":{"rope":"#3d4350"},"glide":{"land":"hero_land"},"smash_leap":{},
    "dash_slash":{"dash":"dash_slash"},"arc_jumps":{"anim":"leap"}}"##;
const HERO: &str = r#"{"flip":true,"hard_land":"hero_land","smash_land":"smash_land"}"#;

#[test]
fn every_move_stays_inside_each_monitors_work_area() {
    let mut states = std::collections::BTreeSet::new();
    for seed in 0..4u64 {
        let tuning = Tuning { scale: 4., personality: Personality::Hyper, reacts: true };
        let mut e = Engine::new(rich_pet(ALL_MOVES, HERO), tuning, seed + 11);
        e.set_layout(two_monitors());
        let mut moves_done = std::collections::BTreeSet::new();
        let names = e.move_names();
        let mut next = seed as usize;
        let mut wait = 0;
        for _ in 0..60 * 150 {
            e.tick(1. / 60.);
            assert_inside(&e);
            states.insert(e.state_name());
            wait -= 1;
            let calm = matches!(e.state, State::Idle { .. } | State::Sit { .. });
            if calm && wait <= 0 && e.body.ground.is_some() {
                let m = &names[next % names.len()];
                next += 1;
                if e.start_move(m) {
                    moves_done.insert(m.clone());
                    wait = 60;
                }
            }
        }
        assert!(moves_done.len() >= 6, "{moves_done:?}");
    }
    for s in ["wall", "swing", "flight", "dash", "ceiling"] {
        assert!(states.contains(s), "{s}: {states:?}");
    }
}

#[test]
fn a_pet_dropped_above_a_short_monitor_comes_down_inside_it() {
    let mut e = on_floor(rich_pet("{}", "{}"), two_monitors(), 500., 3);
    // Picked up and thrown up and left, over the shorter monitor's top.
    e.grab(e.body.pos);
    for i in 0..10 {
        e.drag_to(Vec2::new(300. - i as f32 * 60., 260. - i as f32 * 20.));
        e.tick(1. / 60.);
        assert_inside(&e);
    }
    e.release();
    let (landed, _) = run_until(&mut e, 8., |e| e.body.ground.is_some());
    assert!(landed, "{}", e.debug_line());
}

#[test]
fn fliers_turn_before_the_top_edge() {
    let moves = r#"{"flight":{"fire":"fly_fire"}}"#;
    for seed in 0..8u64 {
        let mut e = on_floor(rich_pet(moves, "{}"), open_layout(vec![]), 600., seed);
        assert!(e.start_move("flight"));
        let mut top = f32::MAX;
        let (landed, seen) = run_until(&mut e, 30., |e| {
            top = top.min(e.sprite_box().1);
            e.body.ground.is_some() && e.state_name() == "land"
        });
        assert!(landed && seen.contains("flight"), "{seen:?}");
        assert!(seen.contains("anim:fly_fire"), "breathes fire at the top: {seen:?}");
        // Up near the top edge, never past it.
        assert!((0. ..200.).contains(&top), "{top}");
    }
}

// ---------------------------------------------------------------- walls

#[test]
fn the_cat_climbs_a_panel_side_and_pulls_itself_up() {
    let moves = r#"{"wall_climb":{"speed":60,"slips":false,"look":false}}"#;
    let side = panel("chat:b", Rect::new(700., 300., 500., 500.));
    let mut e = on_floor(rich_pet(moves, "{}"), open_layout(vec![side]), 560., 5);
    assert!(e.start_move("wall_climb"));
    let mut on_wall_x = vec![];
    let (done, seen) = run_until(&mut e, 15., |e| {
        if e.state_name() == "wall" {
            on_wall_x.push(e.body.pos.x);
        }
        e.body.ground.as_deref() == Some("chat:b")
    });
    assert!(done, "{seen:?} {}", e.debug_line());
    for s in ["walk", "hop", "wall", "wall_act", "anim:climb_wall", "anim:pull_up"] {
        assert!(seen.contains(s), "{s} in {seen:?}");
    }
    // Clinging to the panel's left side the whole way up.
    assert!(on_wall_x.iter().all(|x| (x - 700.).abs() < 1.), "{on_wall_x:?}");
    assert!(e.facing_right);
}

#[test]
fn climbing_cats_slip_and_look_round() {
    let moves = r#"{"wall_climb":{"speed":20}}"#;
    let mut slipped = false;
    let mut clung = false;
    for seed in 0..6 {
        let mut e = on_floor(rich_pet(moves, "{}"), open_layout(vec![]), 1100., seed);
        assert!(e.start_move("wall_climb"));
        let (_, seen) = run_until(&mut e, 30., |e| e.state_name() == "land");
        slipped |= seen.contains("anim:wall_slip");
        clung |= seen.contains("anim:wall_cling");
    }
    assert!(slipped && clung);
}

#[test]
fn at_the_top_of_the_screen_edge_it_kicks_off() {
    let moves = r#"{"wall_climb":{"speed":80,"slips":false,"look":false}}"#;
    let mut e = on_floor(rich_pet(moves, "{}"), open_layout(vec![]), 80., 2);
    assert!(e.start_move("wall_climb"));
    let (done, seen) = run_until(&mut e, 20., |e| {
        e.body.ground.as_deref() == Some("floor") && e.state_name() == "land"
    });
    assert!(done, "{seen:?}");
    assert!(seen.contains("wall_act") && seen.contains("anim:wall_jump") && seen.contains("air"));
    assert!(seen.contains("anim:twist"), "{seen:?}");
}

#[test]
fn webline_crawls_the_ceiling_then_flips_into_a_hero_landing() {
    let moves = r#"{"wall_climb":{"speed":120,"slips":false,"look":false,"ceiling":true}}"#;
    let mut e = on_floor(rich_pet(moves, HERO), open_layout(vec![]), 1000., 4);
    assert!(e.start_move("wall_climb"));
    let mut turned = 0f32;
    let (done, seen) = run_until(&mut e, 25., |e| {
        if e.state_name() == "air" {
            turned = turned.max(e.rotation().abs());
        }
        e.anim() == "hero_land"
    });
    assert!(done, "{seen:?} {}", e.debug_line());
    assert!(seen.contains("ceiling") && seen.contains("anim:tuck"), "{seen:?}");
    assert!(turned > 2., "flips on the way down: {turned}");
    assert!(e.quake.is_some(), "a small shake");
}

// ---------------------------------------------------------------- big moves

#[test]
fn web_swings_arc_and_end_in_a_hero_landing() {
    let moves = r#"{"web_swing":{}}"#;
    let ledge = panel("ledge", Rect::new(450., 600., 300., 100.));
    let mut e = on_floor(rich_pet(moves, HERO), open_layout(vec![ledge]), 300., 1);
    e.facing_right = true;
    assert!(e.start_move("web_swing"));
    let mut swing_turn = 0f32;
    let mut rope = false;
    let (done, seen) = run_until(&mut e, 12., |e| {
        if e.state_name() == "swing" {
            swing_turn = swing_turn.max(e.rotation().abs());
            rope |= e.rope().is_some() && e.fx_box().is_some();
        }
        e.anim() == "hero_land"
    });
    assert!(done, "{seen:?} {}", e.debug_line());
    assert!(seen.contains("anim:web_shoot") && seen.contains("swing"), "{seen:?}");
    assert!(swing_turn > 0.3 && rope, "{swing_turn} {rope}");
}

#[test]
fn smash_leaps_crack_the_glass_at_most_twice() {
    let moves = r#"{"smash_leap":{}}"#;
    let mut e = on_floor(rich_pet(moves, HERO), open_layout(vec![]), 600., 7);
    let mut most = 0;
    let mut smashes = 0;
    for _ in 0..60 * 30 {
        if e.body.ground.is_some()
            && matches!(e.state, State::Idle { .. } | State::Sit { .. } | State::Walk { .. })
            && e.start_move("smash_leap")
        {
            smashes += 1;
        }
        e.tick(1. / 60.);
        assert_inside(&e);
        most = most.max(e.crack_count());
        if smashes >= 4 {
            break;
        }
    }
    assert!(smashes >= 3, "{smashes}");
    assert_eq!(most, MAX_CRACKS);
    // A crack draws and fades within four seconds.
    let mut c = Canvas::new(0, 0, 1200, 800);
    e.draw_fx(&mut c);
    assert!(!c.img.is_blank());
    run(&mut e, 0.1);
    e.plan.clear();
    e.set_state(State::Sit { until: e.time + 100. });
    run(&mut e, 4.);
    assert_eq!(e.crack_count(), 0);
}

#[test]
fn jets_take_off_loop_beam_and_land_like_a_hero() {
    let moves = r#"{"flight":{"kind":"jet","takeoff":"takeoff","hover":"fly","cruise":"fly_dash","beam":"beam"}}"#;
    let mut e = on_floor(rich_pet(moves, HERO), open_layout(vec![]), 300., 9);
    e.facing_right = true;
    assert!(e.start_move("flight"));
    let mut turned = 0f32;
    let (done, seen) = run_until(&mut e, 40., |e| {
        turned = turned.max(e.rotation().abs());
        e.anim() == "hero_land"
    });
    assert!(done, "{seen:?} {}", e.debug_line());
    for s in ["anim:takeoff", "anim:fly_dash", "anim:beam", "flight"] {
        assert!(seen.contains(s), "{s} in {seen:?}");
    }
    assert!(turned > 2.5, "loops the loop: {turned}");
}

#[test]
fn grapple_zips_up_perches_and_comes_back_down() {
    let moves = r##"{"grapple":{"rope":"#3d4350"},"glide":{"land":"hero_land"}}"##;
    let ledge = panel("ledge", Rect::new(400., 500., 400., 300.));
    let mut e = on_floor(rich_pet(moves, HERO), open_layout(vec![ledge]), 200., 3);
    assert!(e.start_move("grapple"));
    let mut perched = false;
    let (done, seen) = run_until(&mut e, 30., |e| {
        perched |= e.anim() == "perch" && e.body.ground.as_deref() == Some("ledge");
        perched && e.body.ground.as_deref() == Some("floor")
    });
    assert!(done, "{seen:?} {}", e.debug_line());
    assert!(seen.contains("zip") && seen.contains("anim:grapple"), "{seen:?}");
}

#[test]
fn dashes_leave_afterimages() {
    let moves = r#"{"dash_slash":{"dash":"dash_slash","distance":6}}"#;
    let mut e = on_floor(rich_pet(moves, "{}"), open_layout(vec![]), 300., 1);
    e.facing_right = true;
    assert!(e.start_move("dash_slash"));
    let mut ghosts = 0;
    run_until(&mut e, 3., |e| {
        ghosts = ghosts.max(e.ghosts.len());
        false
    });
    assert!(ghosts >= 3, "{ghosts}");
}

#[test]
fn its_own_reaction_to_a_failure() {
    let mut e = on_floor(rich_pet("{}", "{}"), layout(), 300., 1);
    e.set_chats(&[("a".into(), ChatState::Running)]);
    e.set_chats(&[("a".into(), ChatState::Error)]);
    e.queue.retain(|r| matches!(r, Reaction::Failed(_)));
    e.tick(0.01);
    assert_eq!(e.anim(), "roar");
}

// ---------------------------------------------------------------- carrying

#[test]
fn picked_up_by_the_ear_it_swings_to_hang_below_the_pointer() {
    let mut e = on_floor(rich_pet("{}", "{}"), open_layout(vec![]), 600., 1);
    let (l, t, _, _) = e.sprite_box();
    // Pressed near the top-left corner of the sprite.
    let at = Vec2::new(l + 9., t + 9.);
    e.grab(at);
    assert_eq!(e.state_name(), "dragged");
    // Not moved by being picked up.
    assert!((e.sprite_box().0 - l).abs() <= 6., "{:?}", e.sprite_box());
    let drag = e.drag.clone().unwrap();
    assert!(drag.pend.alpha0 > 0.3, "the body hangs off to the right");
    let mut swung_past = false;
    for _ in 0..60 * 6 {
        e.drag_to(at);
        e.tick(1. / 60.);
        let p = e.drag.as_ref().unwrap().pend;
        swung_past |= p.theta < -0.02;
    }
    let p = e.drag.as_ref().unwrap().pend;
    assert!(swung_past && p.theta.abs() < 0.05, "{p:?}");
    // Turned so the body hangs straight down from the pointer.
    assert!((e.rotation() - p.alpha0).abs() < 0.05);
    let (l2, t2, w2, h2) = e.sprite_box();
    assert!(l2 <= at.x && at.x <= l2 + w2 && t2 <= at.y && at.y <= t2 + h2);
    // Pulled right fast, it lags behind (turns further).
    let rest = e.rotation();
    let mut most = rest;
    for i in 0..12 {
        e.drag_to(Vec2::new(at.x + i as f32 * 25., at.y));
        e.tick(1. / 60.);
        most = most.max(e.rotation());
    }
    assert!(most > rest + 0.2, "{most} vs {rest}");
}

#[test]
fn thrown_pets_fly_on_and_land_by_their_kind() {
    // A plain pet lands on its feet; a hero flips and lands like one.
    for (carry, want) in [("{}", "land"), (HERO, "hero_land")] {
        let mut e = on_floor(rich_pet("{}", carry), open_layout(vec![]), 400., 2);
        let feet = e.body.pos;
        let mut at = Vec2::new(feet.x, feet.y - 20.);
        e.grab(at);
        for _ in 0..8 {
            at = Vec2::new(at.x + 14., at.y - 10.);
            e.drag_to(at);
            e.tick(1. / 60.);
        }
        e.release();
        assert!(e.thrown, "a throw");
        assert!(e.body.vel.x > 300., "{:?}", e.body.vel);
        let mut flipped = 0f32;
        let (done, seen) = run_until(&mut e, 6., |e| {
            flipped = flipped.max(e.rotation().abs());
            e.state_name() == "land"
        });
        assert!(done, "{seen:?}");
        assert_eq!(e.anim(), want, "{seen:?}");
        if want == "hero_land" {
            assert!(seen.contains("anim:tuck") && flipped > 3., "{flipped} {seen:?}");
        }
        // Upright again on the ground.
        assert_eq!(e.rotation(), 0.);
    }
}

#[test]
fn heavy_throws_make_smashers_smash() {
    let mut e = on_floor(rich_pet("{}", HERO), open_layout(vec![]), 400., 2);
    let feet = e.body.pos;
    e.grab(Vec2::new(feet.x, feet.y - 20.));
    // Lifted high and dropped hard.
    for i in 0..30 {
        e.drag_to(Vec2::new(feet.x, feet.y - 20. - i as f32 * 22.));
        e.tick(1. / 60.);
    }
    for i in 0..4 {
        e.drag_to(Vec2::new(feet.x, 120. + i as f32 * 40.));
        e.tick(1. / 60.);
    }
    e.release();
    let (done, _) = run_until(&mut e, 6., |e| e.state_name() == "land");
    assert!(done);
    assert_eq!(e.anim(), "smash_land");
    assert_eq!(e.crack_count(), 1);
}

#[test]
fn fliers_float_when_held() {
    let flier = rich_pet("{}", r#"{"hovers":true}"#);
    let plain = rich_pet("{}", "{}");
    let mut speeds = vec![];
    for pet in [flier, plain] {
        let mut e = on_floor(pet, open_layout(vec![]), 600., 1);
        let (l, t, _, _) = e.sprite_box();
        let at = Vec2::new(l + 9., t + 9.);
        e.grab(at);
        let mut fastest = 0f32;
        for _ in 0..30 {
            e.drag_to(at);
            e.tick(1. / 60.);
            fastest = fastest.max(e.drag.as_ref().unwrap().pend.omega.abs());
        }
        speeds.push(fastest);
    }
    assert!(speeds[0] < speeds[1] * 0.8, "{speeds:?}");
}

// ---------------------------------------------------------------- built-in pets

/// The shipped cat and heroes: every scripted move they list starts, plays
/// and keeps the whole sprite inside the monitors' work areas.
#[test]
fn built_in_heroes_do_their_moves_inside_the_screen() {
    let cases: [(&str, &[&str]); 5] = [
        ("tabby", &["wall_climb"]),
        ("webline", &["wall_climb", "web_swing"]),
        ("ironclad", &["flight"]),
        ("brute", &["smash_leap"]),
        ("nightcape", &["grapple", "glide"]),
    ];
    for (id, wanted) in cases {
        let pet = Arc::new(crate::library::load(id, None).unwrap_or_else(|e| panic!("{id}: {e}")));
        assert!(pet.problems.is_empty(), "{id}: {:?}", pet.problems);
        let carry = &pet.manifest.carry;
        for a in carry.hard_land.iter().chain(carry.smash_land.iter()) {
            assert!(pet.manifest.animations.contains_key(a), "{id}: {a}");
        }
        for m in wanted {
            assert!(pet.manifest.has_move(m), "{id} lists {m}");
        }
        let names: Vec<String> = wanted.iter().map(|m| m.to_string()).collect();
        let tuning = Tuning { scale: 3., personality: Personality::Hyper, reacts: true };
        let mut e = Engine::new(pet, tuning, 5);
        e.set_layout(two_monitors());
        let mut started = std::collections::BTreeSet::new();
        let mut next = 0usize;
        let mut wait = 0;
        for _ in 0..60 * 90 {
            e.tick(1. / 60.);
            assert_inside(&e);
            wait -= 1;
            let calm = matches!(e.state, State::Idle { .. } | State::Sit { .. });
            if calm && wait <= 0 && e.body.ground.is_some() {
                let m = &names[next % names.len()];
                next += 1;
                if e.start_move(m) {
                    started.insert(m.clone());
                    wait = 60;
                }
            }
        }
        // Grapple needs a ledge above; a glide may start from it.
        let need = if id == "nightcape" { 1 } else { names.len() };
        assert!(started.len() >= need, "{id}: {started:?}");
    }
}

/// Every shipped pet: sensible carry settings, and picked up, swung round,
/// thrown at the edges and left to roam (with its moves) on two monitors of
/// different heights, it never leaves the work areas.
#[test]
fn every_shipped_pet_stays_inside_the_work_areas() {
    let pets = crate::library::builtin();
    assert!(pets.len() >= 21, "{}", pets.len());
    for info in pets {
        let id = info.id.as_str();
        let pet = Arc::new(crate::library::load(id, None).unwrap_or_else(|e| panic!("{id}: {e}")));
        assert!(pet.problems.is_empty(), "{id}: {:?}", pet.problems);
        let m = &pet.manifest;
        assert!(!m.carry.style.is_empty(), "{id} has a carry style");
        assert!((0.3..=4.).contains(&m.carry.weight), "{id}: weight {}", m.carry.weight);
        assert!((0. ..=2.).contains(&m.carry.wriggle), "{id}: wriggle {}", m.carry.wriggle);
        for a in m.carry.hard_land.iter().chain(m.carry.smash_land.iter()) {
            assert!(m.animations.contains_key(a), "{id}: {a}");
        }
        for a in ["dragged", "land"] {
            assert!(m.animations.contains_key(a), "{id} has {a}");
        }
        let tuning = Tuning { scale: 3., personality: Personality::Hyper, reacts: true };
        let mut e = Engine::new(pet.clone(), tuning, 21);
        e.set_layout(two_monitors());
        run_until(&mut e, 3., |e| e.body.ground.is_some());
        // Picked up, swung in circles, dragged to each corner, thrown.
        for (k, to) in [
            Vec2::new(1880., 40.),
            Vec2::new(-1240., 240.),
            Vec2::new(40., 990.),
            Vec2::new(900., 30.),
        ]
        .into_iter()
        .enumerate()
        {
            let (_, t, w, h) = e.sprite_box();
            let at = Vec2::new(e.sprite_box().0 + w / 2., t + h * 0.3);
            e.grab(at);
            let from = at;
            for i in 0..40 {
                let f = i as f32 / 40.;
                let wob = (f * 12.).sin() * 60.;
                e.drag_to(Vec2::new(
                    from.x + (to.x - from.x) * f + wob,
                    from.y + (to.y - from.y) * f,
                ));
                e.tick(1. / 60.);
                assert_inside(&e);
            }
            assert!(e.is_dragged(), "{id}");
            e.release();
            let (landed, _) = run_until(&mut e, 10., |e| e.body.ground.is_some());
            assert!(landed, "{id} throw {k}: {}", e.debug_line());
        }
        // Left alone with its moves.
        let names = e.move_names();
        let mut next = 0usize;
        for _ in 0..60 * 40 {
            e.tick(1. / 60.);
            assert_inside(&e);
            let calm = matches!(e.state, State::Idle { .. } | State::Sit { .. });
            if calm && !names.is_empty() && e.body.ground.is_some() && e.rng.chance(0.02) {
                e.start_move(&names[next % names.len()]);
                next += 1;
            }
        }
    }
}

#[test]
fn it_says_things_in_a_bubble_inside_the_screen_then_stops() {
    let mut e = engine();
    e.say("Mars is done: fixed the login redirect and added a test.", 2.);
    let (w, h) = e.speaking().expect("a bubble");
    assert!(w > 50 && h > 15, "{w}×{h}");
    let fx = e.fx_box().expect("the bubble is in the effects box");
    assert!(fx.w >= w as f32 && fx.h >= h as f32, "{fx:?}");
    assert_inside(&e);
    // A still pet with a bubble does not redraw 30 times a second.
    // The bubble alone never makes a still pet redraw sooner.
    e.plan.clear();
    e.set_state(State::Idle { until: e.time + 100. });
    let speech = e.speech.take();
    let still = e.next_change();
    e.speech = speech;
    assert!(e.next_change() >= still.min(1.6), "{} < {still}", e.next_change());
    run(&mut e, 2.2);
    assert!(e.speaking().is_none());
    e.say("", 2.);
    assert!(e.speaking().is_none(), "empty text says nothing");
}

#[test]
fn a_finished_chat_gets_a_check_and_a_celebration() {
    let mut e = engine();
    e.set_chats(&[("a".into(), ChatState::Running)]);
    e.queue.clear();
    run(&mut e, 0.2);
    e.plan.clear();
    e.set_state(State::Idle { until: e.time + 100. });
    e.set_chats(&[("a".into(), ChatState::Idle)]);
    e.tick(0.01);
    assert!(e.bubbles.iter().any(|b| b.glyph == Glyph::Check), "a check mark first");
    let (_, seen) = run_until(&mut e, 3., |e| e.bubbles.iter().any(|b| b.glyph == Glyph::Sparkle));
    assert!(seen.contains("air"), "it hops: {seen:?}");
}

#[test]
fn idle_pets_tour_the_chat_messages() {
    let mut panels = layout().panels;
    for (i, y) in [250., 400., 550.].into_iter().enumerate() {
        panels.push(panel(&format!("ledge:a:row{i}"), Rect::new(40., y, 400., 80.)));
    }
    let mut e = engine();
    e.set_layout(Layout { panels, ..layout() });
    let mut stood = std::collections::BTreeSet::new();
    for _ in 0..(90. * 60.) as u32 {
        e.tick(1. / 60.);
        assert_inside(&e);
        if let Some(g) = &e.body.ground
            && g.starts_with(LEDGE_PREFIX)
        {
            stood.insert(g.clone());
        }
    }
    assert!(stood.len() >= 2, "it hopped between messages: {stood:?}");
}

/// Settles it: nothing planned or queued, idle for a long while.
fn settle(e: &mut Engine) {
    run(e, 3.);
    e.queue.clear();
    e.plan.clear();
    e.set_state(State::Idle { until: e.time + 1000. });
}

#[test]
fn petting_varies_and_never_repeats_itself() {
    let mut e = engine();
    let mut seen = Vec::new();
    for _ in 0..30 {
        settle(&mut e);
        e.react(Reaction::Click);
        e.tick(0.01);
        assert_inside(&e);
        seen.push(e.last_pet_move().expect("a petting reaction"));
        run(&mut e, 2.);
    }
    for pair in seen.windows(2) {
        assert_ne!(pair[0], pair[1], "{seen:?}");
    }
    let kinds: std::collections::BTreeSet<_> = seen.iter().collect();
    assert!(kinds.len() >= 8, "only {kinds:?}");
    assert_eq!(e.bond().pats, 30);
    assert!(e.take_bond().is_some());
    assert!(e.take_bond().is_none(), "only changes are sent");
}

#[test]
fn quick_pats_make_it_overjoyed_then_dizzy() {
    let mut e = engine();
    settle(&mut e);
    for _ in 0..3 {
        e.react(Reaction::Click);
        e.time += 0.3;
    }
    // One reaction waits; the streak of three makes it overjoyed.
    assert_eq!(e.queue.iter().filter(|r| **r == Reaction::Click).count(), 1);
    e.tick(0.01);
    assert!(e.bubbles.iter().any(|b| b.glyph == Glyph::Sparkle));
    let (_, seen) = run_until(&mut e, 4., |_| false);
    assert!(seen.contains("air"), "it flips: {seen:?}");
    settle(&mut e);
    for _ in 0..7 {
        e.react(Reaction::Click);
        e.time += 0.3;
    }
    e.tick(0.01);
    assert!(e.bubbles.iter().any(|b| b.glyph == Glyph::Sweat), "dizzy");
}

#[test]
fn it_learns_whether_tasks_earn_a_pat() {
    let mut e = engine();
    e.set_chats(&[("a".into(), ChatState::Running)]);
    for round in 0..4 {
        settle(&mut e);
        e.set_chats(&[("a".into(), ChatState::Idle)]);
        e.tick(0.01);
        run(&mut e, 2.);
        // The user pats it for the task: a proud check.
        e.react(Reaction::Click);
        run_until(&mut e, 3., |e| e.bubbles.iter().any(|b| b.glyph == Glyph::Check));
        assert!(e.bubbles.iter().any(|b| b.glyph == Glyph::Check), "round {round}");
        e.set_chats(&[("a".into(), ChatState::Running)]);
    }
    assert_eq!(e.bond().pats_after_done, 4);
    assert!(e.bond().expects_pat());
    // Now it waits for the pat after celebrating: it sits and looks up.
    settle(&mut e);
    e.set_chats(&[("a".into(), ChatState::Idle)]);
    let (sat, _) = run_until(&mut e, 12., |e| e.state_name() == "sit");
    assert!(sat, "it waits for a pat");

    // A user who never pats after tasks gets a short celebration.
    let mut e = engine();
    e.set_bond(crate::Bond { dones: 6, ..Default::default() });
    e.set_chats(&[("a".into(), ChatState::Running)]);
    settle(&mut e);
    e.set_chats(&[("a".into(), ChatState::Idle)]);
    let (sparkled, _) =
        run_until(&mut e, 3., |e| e.bubbles.iter().any(|b| b.glyph == Glyph::Sparkle));
    assert!(!sparkled, "short celebration");
    assert_eq!(e.bond().dones, 7);
}

#[test]
fn a_reaction_clicked_again_is_liked_more() {
    let mut e = engine();
    settle(&mut e);
    e.react(Reaction::Click);
    e.tick(0.01);
    let first = e.last_pet_move.expect("a move").0;
    e.time += 2.;
    e.react(Reaction::Click);
    assert!(e.bond().liked[first] > 1.2, "{:?}", e.bond().liked);
    // Playing counts too.
    e.grab(e.body.pos);
    e.release();
    assert_eq!(e.bond().plays, 1);
}
