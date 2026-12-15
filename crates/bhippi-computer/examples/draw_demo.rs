//! Plan CU18: draws every kind of mark on the real screen for a moment
//! (an arrow, a box, a highlight, a circle, a label and a panel), captures
//! the screen so the result can be looked at, and clears it. It sends no
//! input. Marks are normally left out of every capture, so run it with
//! the debug-only switch to photograph them:
//!
//! ```text
//! $env:BHIPPI_OVERLAY_VISIBLE_IN_CAPTURE=1
//! cargo run -p bhippi-computer --example draw_demo -- out\draw.png
//! ```
//!
//! Without the switch the capture must show no marks (they stay out of the
//! agent's screenshots). It prints how many pixels round the highlight
//! changed against a capture taken just before drawing. Marks are black or
//! white to suit the screen behind them. The capture also shows the cloud
//! under the pointer and its label, wherever the pointer is.

#[cfg(windows)]
fn main() {
    use std::time::Duration;

    use bhippi_computer::{ComputerConfig, Controller, control};
    use serde_json::json;

    let out = std::env::args().nth(1).unwrap_or_else(|| "draw-demo.png".into());
    let controller = Controller::new(|| ComputerConfig { enabled: true, ..Default::default() });
    let run = "draw-demo";
    let shot = controller.screenshot(run).expect("screenshot");
    let (w, h) = (f64::from(shot.width), f64::from(shot.height));
    // A box in the middle of the screen and marks around it.
    let (l, t, r, b) = (w * 0.36, h * 0.38, w * 0.56, h * 0.56);
    let marks = json!([
        { "kind": "highlight", "region": [l, t, r, b] },
        { "kind": "box", "region": [w * 0.62, t, w * 0.78, b] },
        { "kind": "circle", "region": [w * 0.16, h * 0.42, w * 0.26, h * 0.54] },
        { "kind": "arrow", "x": w * 0.27, "y": h * 0.48, "to_x": l - 6., "to_y": h * 0.47 },
        { "kind": "label", "x": w * 0.70, "y": b, "text": "Click here next" },
        { "kind": "panel", "x": r, "y": t,
          "title": "What this is",
          "text": "Bhippi can point at things and explain them where they are. This panel \
                   wraps its words, stays on the screen and goes away by itself." },
    ]);
    let size = control::primary_size();
    let before = control::capture_primary(size).expect("capture");
    println!("{}", controller.draw(run, &marks, 8).expect("draw"));
    assert!(controller.draw(run, &json!([{ "kind": "squiggle" }]), 8).is_err());
    std::thread::sleep(Duration::from_millis(700));

    let rgba = control::capture_primary(size).expect("capture");
    let scale = f64::from(size.0) / w;
    // Pixels round the highlight that differ from the capture before drawing.
    let changed = |rgba: &[u8]| {
        let (x0, x1) = ((l * scale) as usize, (r * scale) as usize);
        let (y0, y1) = ((t * scale) as usize, (b * scale) as usize);
        let mut count = 0;
        for y in y0.saturating_sub(4)..(y1 + 4).min(size.1 as usize) {
            for x in x0.saturating_sub(4)..(x1 + 4).min(size.0 as usize) {
                let i = (y * size.0 as usize + x) * 4;
                if (0..3).any(|c| rgba[i + c].abs_diff(before[i + c]) > 12) {
                    count += 1;
                }
            }
        }
        count
    };
    println!("pixels changed round the highlight while drawn: {}", changed(&rgba));
    std::fs::write(&out, control::encode_png(rgba, size).expect("png")).expect("write png");
    println!("captured -> {out}");

    println!("{}", controller.clear_drawing(run).expect("clear"));
    std::thread::sleep(Duration::from_millis(300));
    let after = control::capture_primary(size).expect("capture");
    println!("pixels changed after clearing: {}", changed(&after));
    controller.release(run);
}

#[cfg(not(windows))]
fn main() {
    println!("computer use runs on Windows only");
}
