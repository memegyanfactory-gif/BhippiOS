//! Asks the vendors what setup would install, and installs the named
//! items into a folder, the way the pane's setup does.
//!
//!   cargo run -p bhippi-mobile --example setup_probe -- <home> [item-key …]
//!
//! With no items it only reports. Item keys: platform-tools, emulator,
//! system-image, java.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bhippi_mobile::toolchain::{
    Item, Phase, Setup, acceleration, default_home, fetch_offer, missing, size_text,
};

fn main() {
    let mut args = std::env::args().skip(1);
    let home = PathBuf::from(args.next().expect("a home folder"));
    let items: Vec<Item> = args.filter_map(|key| Item::from_key(&key)).collect();
    println!("default home on this PC: {}", default_home().display());
    println!("missing in {}: {:?}", home.display(), missing(&home));
    println!("acceleration: {:?}", acceleration(&home));
    let asked = Instant::now();
    let offer = fetch_offer(&Item::ALL).expect("the vendors answer");
    println!(
        "offer fetched in {:.1} s; licence text: {} characters",
        asked.elapsed().as_secs_f32(),
        offer.license.len()
    );
    for package in &offer.packages {
        println!(
            "  {:<30} {:<28} {:>8}  {}",
            package.item.label(),
            package.version,
            size_text(package.size),
            package.url
        );
    }
    println!("everything together: {}", size_text(offer.size_of(&Item::ALL)));
    if items.is_empty() {
        return;
    }
    let packages = items.iter().filter_map(|item| offer.package(*item).cloned()).collect();
    let setup = Setup::start(home.clone(), packages);
    let started = Instant::now();
    let mut last = String::new();
    loop {
        let state = setup.state();
        let now = match &state.current {
            Some((item, Phase::Downloading { done, total })) => {
                format!("{}: downloading {}%", item.key(), done * 100 / (*total).max(1) / 10 * 10)
            }
            Some((item, phase)) => format!("{}: {phase:?}", item.key()),
            None => String::new(),
        };
        if now != last && !now.is_empty() {
            println!("{:>6.1} s  {now}", started.elapsed().as_secs_f32());
            last = now;
        }
        if state.finished {
            println!(
                "{:>6.1} s  done: {:?}, failed: {:?}",
                started.elapsed().as_secs_f32(),
                state.done,
                state.failed
            );
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("missing now: {:?}", missing(&home));
}
