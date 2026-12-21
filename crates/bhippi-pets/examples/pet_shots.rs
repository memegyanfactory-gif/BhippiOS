//! Renders the pet's frames to PNGs (the live overlay keeps itself out of
//! screenshots): a chat panel with three message rows it can stand on, a
//! finished chat and two speech lines.
//! `cargo run -p bhippi-pets --example pet_shots -- dragon D:/out`.

use std::sync::Arc;

use bhippi_pets::render::Canvas;
use bhippi_pets::{
    ChatState, Engine, LEDGE_PREFIX, Layout, Panel, Personality, Rect, Tuning, library,
};

const W: u32 = 900;
const H: u32 = 640;

fn main() {
    let mut args = std::env::args().skip(1);
    let id = args.next().unwrap_or_else(|| "dragon".into());
    let out = std::path::PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    let pet = Arc::new(library::load(&id, None).expect("pet"));
    let tuning = Tuning { scale: 3., personality: Personality::Playful, reacts: true };
    let mut e = Engine::new(pet, tuning, 7);
    let chat = Panel {
        key: "chat:a".into(),
        rect: Rect::new(20., 60., 860., 560.),
        chat: Some("a".into()),
        focused: true,
    };
    let rows: Vec<Panel> = (0..3)
        .map(|i| Panel {
            key: format!("{LEDGE_PREFIX}a:row{i}"),
            rect: Rect::new(60. + 120. * (i % 2) as f32, 200. + 140. * i as f32, 560., 90.),
            ..Default::default()
        })
        .collect();
    let mut panels = vec![chat.clone()];
    panels.extend(rows.iter().cloned());
    let bounds = Rect::new(0., 0., W as f32, H as f32);
    e.set_layout(Layout { bounds, window: Some(bounds), panels, floors: vec![], areas: vec![] });
    e.set_chats(&[("a".into(), ChatState::Running)]);

    let mut shots = 0;
    let mut on_ledge_shot = false;
    let mut said_done = false;
    for frame in 0..(60 * 90) {
        e.tick(1. / 60.);
        let t = frame as f32 / 60.;
        if frame == 30 {
            e.say("Hi BOSS! Mars and Venus are working.", 4.);
        }
        if frame == 60 {
            shot(&e, &chat, &rows, &out.join("pet-say.png"));
            shots += 1;
        }
        if t > 8. && !said_done {
            said_done = true;
            e.set_chats(&[("a".into(), ChatState::Idle)]);
            e.say("Mars is done: fixed the login redirect and added a test.", 6.);
        }
        if said_done && frame % 20 == 0 && t < 9.5 {
            shot(&e, &chat, &rows, &out.join(format!("pet-done-{shots}.png")));
            shots += 1;
        }
        let ground = e.ground().unwrap_or_default().to_string();
        if !on_ledge_shot && t > 16. && ground.starts_with(LEDGE_PREFIX) && e.state_name() == "idle"
        {
            on_ledge_shot = true;
            shot(&e, &chat, &rows, &out.join("pet-ledge.png"));
            println!("on {ground} at {t:.1}s");
            shots += 1;
        }
    }
    println!("{shots} shots in {}", out.display());
    petting_sheet(&mut e, &chat, &rows, &out.join("pet-petting.png"));
}

/// Ten pats a few seconds apart: a sheet of each reaction mid-way.
fn petting_sheet(e: &mut Engine, chat: &Panel, rows: &[Panel], path: &std::path::Path) {
    const CELL: u32 = 220;
    let mut sheet = image::RgbaImage::new(CELL * 5, CELL * 2);
    let mut names = Vec::new();
    for i in 0..10u32 {
        for _ in 0..(60 * 4) {
            e.tick(1. / 60.);
        }
        let before = e.last_pet_move();
        e.react(bhippi_pets::Reaction::Click);
        // A pat waits while it is in the air; a reaction never repeats.
        for _ in 0..(60 * 5) {
            e.tick(1. / 60.);
            if e.last_pet_move() != before {
                break;
            }
        }
        for _ in 0..24 {
            e.tick(1. / 60.);
        }
        names.push(e.last_pet_move().unwrap_or("?"));
        let tmp = std::env::temp_dir().join("pet-cell.png");
        shot(e, chat, rows, &tmp);
        let full = image::open(&tmp).expect("cell").to_rgba8();
        let (bx, by, bw, bh) = e.sprite_box();
        let (cx, cy) = (bx + bw / 2., by + bh / 2. - 30.);
        let x0 = (cx - CELL as f32 / 2.).clamp(0., (W - CELL) as f32) as u32;
        let y0 = (cy - CELL as f32 / 2.).clamp(0., (H - CELL) as f32) as u32;
        let cell = image::imageops::crop_imm(&full, x0, y0, CELL, CELL).to_image();
        image::imageops::overlay(
            &mut sheet,
            &cell,
            ((i % 5) * CELL) as i64,
            ((i / 5) * CELL) as i64,
        );
    }
    sheet.save(path).expect("sheet");
    println!("petting: {names:?}");
}

/// The panel, its rows and the pet over them, as a PNG.
fn shot(e: &Engine, chat: &Panel, rows: &[Panel], path: &std::path::Path) {
    let mut c = Canvas::new(0, 0, W, H);
    fill(&mut c, Rect::new(0., 0., W as f32, H as f32), 0xff15_1618);
    fill(&mut c, chat.rect, 0xff1e_2024);
    for r in rows {
        fill(&mut c, r.rect, 0xff2c_3038);
    }
    e.draw_fx(&mut c);
    e.draw_pet(&mut c);
    image::save_buffer(path, &c.img.to_rgba(), W, H, image::ColorType::Rgba8).expect("png");
}

fn fill(c: &mut Canvas, r: Rect, argb: u32) {
    for y in r.y as u32..(r.y + r.h) as u32 {
        for x in r.x as u32..(r.x + r.w) as u32 {
            c.img.set(x, y, argb);
        }
    }
}
