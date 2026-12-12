//! Plan UI03: shows the real computer-use overlay and action badge by driving
//! the controller (a screenshot, then pointer moves to the centre, the edges,
//! a corner and the taskbar; no clicks, no typing). After each step it captures
//! the screen itself and counts badge-green pixels near the pointer, away from
//! the green edge glow.
//!
//! The overlay is normally kept out of every capture. Run it twice:
//!
//! ```text
//! cargo run -p bhippi-computer --example pointer_badge -- out\excluded
//! $env:BHIPPI_OVERLAY_VISIBLE_IN_CAPTURE=1   # debug builds only
//! cargo run -p bhippi-computer --example pointer_badge -- out\visible
//! ```
//!
//! The first must find no badge pixels (it stays out of screenshots); the
//! second must find them at every step (it is really on screen) and writes
//! PNGs to look at. Moving the mouse yourself stops the run (takeover).

#[cfg(windows)]
fn main() {
    use std::time::{Duration, Instant};

    use bhippi_computer::{ComputerConfig, Controller, control};

    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "badge".into()));
    std::fs::create_dir_all(&out).expect("output folder");
    let size = control::primary_size();
    let (sw, sh) = (size.0 as i32, size.1 as i32);

    // Badge pixels within 220 px of the pointer, ignoring the edge glow: the
    // pill's emerald-to-forest gradient (#14904A to #0B6634), within a margin.
    let green_near_pointer = |rgba: &[u8]| -> usize {
        let Some((px, py)) = control::cursor_pos() else { return 0 };
        let mut count = 0;
        for y in (py - 220).max(40)..(py + 220).min(sh - 40) {
            for x in (px - 220).max(40)..(px + 220).min(sw - 40) {
                let i = ((y * sw + x) * 4) as usize;
                let (r, g, b) = (rgba[i], rgba[i + 1], rgba[i + 2]);
                if r <= 0x1C && (0x60..=0x98).contains(&g) && (0x30..=0x52).contains(&b) {
                    count += 1;
                }
            }
        }
        count
    };
    let capture = |name: &str| -> usize {
        let rgba = control::capture_primary(size).expect("capture");
        let green = green_near_pointer(&rgba);
        let png = control::encode_png(rgba, size).expect("png");
        std::fs::write(out.join(format!("{name}.png")), png).expect("write png");
        green
    };

    let baseline = capture("0-before");
    println!("before: {baseline} green px near the pointer");
    let controller =
        Controller::new(|| ComputerConfig { enabled: true, any_app: true, ..Default::default() });
    let shot = controller.screenshot("badge").expect("screenshot");
    std::thread::sleep(Duration::from_millis(300));
    let read = capture("1-reading");
    println!("reading: {read} green px");
    let mut results = vec![("reading", read, 0u128)];
    let steps = [
        ("2-centre", 0.5, 0.5),
        ("3-right-edge", 0.985, 0.45),
        ("4-bottom-left", 0.02, 0.9),
        ("5-top-right", 0.97, 0.03),
        ("6-taskbar", 0.5, 0.985),
    ];
    for (name, fx, fy) in steps {
        let x = fx * f64::from(shot.width);
        let y = fy * f64::from(shot.height);
        let started = Instant::now();
        match controller.move_to("badge", x, y) {
            Ok(_) => {}
            Err(err) => {
                println!("{name}: stopped: {err:?}");
                return;
            }
        }
        let took = started.elapsed().as_millis();
        std::thread::sleep(Duration::from_millis(200));
        let green = capture(name);
        println!(
            "{name}: {green} green px, move took {took} ms, pointer {:?}",
            control::cursor_pos()
        );
        results.push((name, green, took));
    }
    std::thread::sleep(Duration::from_millis(1600));
    let waiting = capture("7-waiting");
    println!("waiting: {waiting} green px");
    results.push(("waiting", waiting, 0));
    controller.release("badge");
    std::thread::sleep(Duration::from_millis(500));
    let after = capture("8-released");
    println!("released: {after} green px");
    let shown = results.iter().filter(|(_, g, _)| *g > 0).count();
    println!(
        "SUMMARY steps={} with_badge_pixels={shown} released={after} baseline={baseline}",
        results.len()
    );
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The native overlay is Windows only.");
}
