//! Exercises the controller without sending any input: computer use on
//! with an empty allow-list, so it looks (a screenshot written to the path
//! given, default `computer-probe.png`, a zoom beside it, the front
//! window's controls, a settle and a short wait) and every input action is
//! refused by the guard rails before anything reaches `SendInput`. The
//! overlay shows for a moment. It prints how long each look takes.
//!
//! `cargo run -p bhippi-computer --example computer_probe -- out.png`

#[cfg(windows)]
fn main() {
    use std::time::{Duration, Instant};

    use bhippi_computer::{Button, ComputerConfig, Controller};

    let out = std::env::args().nth(1).unwrap_or_else(|| "computer-probe.png".into());
    let controller = Controller::new(|| ComputerConfig { enabled: true, ..Default::default() });
    let run = "probe";

    let t = Instant::now();
    let shot = controller.screenshot(run).expect("screenshot");
    println!(
        "screenshot {}x{} ({} bytes, pointer {:?}) in {} ms -> {out}",
        shot.width,
        shot.height,
        shot.png.len(),
        shot.pointer,
        t.elapsed().as_millis()
    );
    std::fs::write(&out, &shot.png).expect("write png");

    // The top-left quarter at full resolution.
    let t = Instant::now();
    let region = [0., 0., f64::from(shot.width) / 2., f64::from(shot.height) / 2.];
    let zoom = controller.zoom(run, region).expect("zoom");
    let zoom_out = format!("{}-zoom.png", out.trim_end_matches(".png"));
    std::fs::write(&zoom_out, &zoom.png).expect("write zoom");
    println!(
        "zoom {}x{} ({} bytes) in {} ms -> {zoom_out}",
        zoom.width,
        zoom.height,
        zoom.png.len(),
        t.elapsed().as_millis()
    );
    assert!(controller.zoom(run, [0., 0., 99999., 10.]).is_err(), "outside the screenshot");

    let t = Instant::now();
    match controller.ui(run) {
        Ok(text) => {
            let lines = text.lines().count();
            println!("ui: {lines} lines in {} ms", t.elapsed().as_millis());
            for line in text.lines().take(12) {
                println!("  {line}");
            }
        }
        Err(err) => println!("ui: {err} ({} ms)", t.elapsed().as_millis()),
    }

    let t = Instant::now();
    let settled = controller.settle(run, Duration::from_millis(1500));
    println!("settle: {settled:?} in {} ms", t.elapsed().as_millis());

    let t = Instant::now();
    let waited = controller.wait(run, Duration::from_millis(200));
    println!("wait: {waited:?} in {} ms", t.elapsed().as_millis());
    assert!(waited.is_ok());

    // Input: all refused by the empty allow-list (or the user's mouse)
    // before anything is sent.
    let click = controller.click(run, 10., 10., Button::Left, 1);
    println!("click: {click:?}");
    assert!(click.is_err());
    let ctrl_click = controller.click_with(run, 10., 10., Button::Left, 1, &[0x11]);
    println!("ctrl+click: {ctrl_click:?}");
    assert!(ctrl_click.is_err());
    let drag = controller.drag(run, (10., 10.), (200., 200.), Button::Left);
    println!("drag: {drag:?}");
    assert!(drag.is_err());
    let scroll = controller.scroll_with(run, 10., 10., 0, 3, &[0x11]);
    println!("ctrl+scroll: {scroll:?}");
    assert!(scroll.is_err());
    let typed = controller.type_text(run, "hello");
    println!("type: {typed:?}");
    assert!(typed.is_err());
    let card = controller.type_text(run, "4111 1111 1111 1111");
    println!("card: {card:?}");
    assert!(card.is_err());
    let keys = controller.key_with(run, "down", 5, Duration::ZERO);
    println!("key x5: {keys:?}");
    assert!(keys.is_err());
    assert!(controller.key_with(run, "a b", 1, Duration::from_millis(100)).is_err());

    assert!(controller.stop("probe finished"));
    assert!(controller.screenshot(run).is_err(), "a stopped run stays stopped");
    assert!(controller.zoom(run, region).is_err());
    assert!(controller.ui(run).is_err());
    assert!(controller.wait(run, Duration::from_millis(50)).is_err());
    println!("stopped; the run is revoked");
}

#[cfg(not(windows))]
fn main() {
    println!("computer use runs on Windows only");
}
