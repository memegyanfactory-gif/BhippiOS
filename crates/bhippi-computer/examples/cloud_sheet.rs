//! Plan CU19: paints the pointer's cloud in its states on a dark and a
//! light ground and writes one picture to look at. Nothing is shown on the
//! screen and no input is sent.
//!
//! ```text
//! cargo run -p bhippi-computer --example cloud_sheet -- out\cloud.png
//! ```

#[cfg(windows)]
fn main() {
    use bhippi_computer::cloud::{self, Frame, Mood, Motion};
    use bhippi_computer::control;
    use bhippi_computer::draw::Tone;

    let out = std::env::args().nth(1).unwrap_or_else(|| "cloud-sheet.png".into());
    let scale = 2.;
    let cell = (cloud::SIZE * scale) as u32;
    // A cloud that has just glided right and clicked, for the moving frames.
    let mut motion = Motion::default();
    motion.step(0.033, (100., 100.), Mood::Plain);
    for i in 0..6 {
        motion.step(0.033, (100. + 26. * i as f32, 100.), Mood::Plain);
    }
    let moving = |tone| motion.frame(tone, Mood::Plain, None);
    let mut clicked = motion.clone();
    clicked.click();
    clicked.step(0.05, (230., 100.), Mood::Plain);
    let frames: Vec<Box<dyn Fn(Tone) -> Frame>> = vec![
        Box::new(|tone| Frame { tone, t: 0.3, ..Frame::default() }),
        Box::new(|tone| Frame { tone, t: 0.75, mood: Mood::Read, ..Frame::default() }),
        Box::new(moving),
        Box::new(move |tone| clicked.frame(tone, Mood::Plain, None)),
        Box::new(|tone| Frame {
            tone,
            t: 0.2,
            mood: Mood::Busy,
            scroll: Some(false),
            ..Frame::default()
        }),
        Box::new(|tone| Frame { tone, t: 0.2, mood: Mood::Busy, bump: 1., ..Frame::default() }),
        Box::new(|tone| Frame { tone, t: 0.3, mood: Mood::Wait, ..Frame::default() }),
        Box::new(|tone| Frame { tone, t: 0.5, mood: Mood::Ask, ..Frame::default() }),
    ];
    let (w, h) = (cell * frames.len() as u32, cell * 2);
    let mut sheet = vec![0u8; (w * h * 4) as usize];
    let mut pixels = vec![0u8; (cell * cell * 4) as usize];
    for (row, (tone, ground)) in
        [(Tone::Dark, [0x1Eu8, 0x1F, 0x24]), (Tone::Light, [0xFA, 0xFA, 0xFA])]
            .into_iter()
            .enumerate()
    {
        for (col, frame) in frames.iter().enumerate() {
            cloud::paint(&mut pixels, cell, scale, &frame(tone));
            for y in 0..cell {
                for x in 0..cell {
                    let p = &pixels[((y * cell + x) * 4) as usize..][..4];
                    let i = (((row as u32 * cell + y) * w + col as u32 * cell + x) * 4) as usize;
                    // Premultiplied BGRA over the ground, as RGBA.
                    let keep = 1. - f32::from(p[3]) / 255.;
                    for c in 0..3 {
                        sheet[i + c] = (f32::from(p[2 - c]) + f32::from(ground[c]) * keep) as u8;
                    }
                    sheet[i + 3] = 255;
                }
            }
        }
    }
    std::fs::write(&out, control::encode_png(sheet, (w, h)).expect("png")).expect("write png");
    println!("{} states x 2 grounds -> {out}", frames.len());
}

#[cfg(not(windows))]
fn main() {
    println!("computer use runs on Windows only");
}
