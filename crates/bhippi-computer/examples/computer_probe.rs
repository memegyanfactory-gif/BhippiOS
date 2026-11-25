//! Exercises the controller without sending any input: computer use on
//! with an empty allow-list, so it takes a screenshot (written to the path
//! given, default `computer-probe.png`) and every input action is refused
//! by the guard rails before anything reaches `SendInput`. The red overlay
//! shows for a moment.
//!
//! `cargo run -p bhippi-computer --example computer_probe -- out.png`

use bhippi_computer::{Button, ComputerConfig, Controller};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "computer-probe.png".into());
    let controller =
        Controller::new(|| ComputerConfig { enabled: true, allow: Default::default() });
    let shot = controller.screenshot("probe").expect("screenshot");
    std::fs::write(&out, &shot.png).expect("write png");
    println!("screenshot {}x{} ({} bytes) -> {out}", shot.width, shot.height, shot.png.len());
    let click = controller.click("probe", 10., 10., Button::Left, 1);
    println!("click: {click:?}");
    assert!(click.is_err());
    let typed = controller.type_text("probe", "hello");
    println!("type: {typed:?}");
    assert!(typed.is_err());
    let card = controller.type_text("probe", "4111 1111 1111 1111");
    println!("card: {card:?}");
    assert!(card.is_err());
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(controller.stop("probe finished"));
    assert!(controller.screenshot("probe").is_err(), "a stopped run stays stopped");
    println!("stopped; the run is revoked");
}
