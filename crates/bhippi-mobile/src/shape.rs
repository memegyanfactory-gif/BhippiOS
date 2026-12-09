//! A real Android device's own account of its screen: where the camera
//! cut-out is, how round the corners are, how much the status bar takes.
//! Read from the system, so what the pane draws and what an app is told
//! always agree.

use crate::{Adb, DeviceSpec};
use std::time::Duration;

/// The screen's shape as Android reports it, in real pixels, upright.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SystemShape {
    /// The camera hole: centre x, centre y, radius.
    pub hole: Option<(f32, f32, f32)>,
    /// The screen's corner radius.
    pub corner_radius: Option<u32>,
    /// What the cut-out takes from the top (the status bar's height).
    pub inset_top: u32,
}

/// The numbers after `key` up to the closing bracket: `Rect(479, 0 - 601, 132)`.
fn numbers_after(text: &str, key: &str) -> Option<Vec<f32>> {
    let rest = &text[text.find(key)? + key.len()..];
    let end = rest.find([')', '}'])?;
    Some(
        rest[..end]
            .split(|c: char| !(c.is_ascii_digit() || c == '.'))
            .filter(|part| !part.is_empty())
            .filter_map(|part| part.parse().ok())
            .collect(),
    )
}

/// Reads the shape out of `dumpsys display`. `None` when it says nothing
/// about a cut-out at all.
pub fn parse_shape(dump: &str) -> Option<SystemShape> {
    let at = dump.find("cutout DisplayCutout{")?;
    let cutout = &dump[at..];
    let insets = numbers_after(cutout, "insets=Rect(").unwrap_or_default();
    let inset_top = insets.get(1).copied().unwrap_or(0.) as u32;
    // The top cut-out's box is the second of the four (left, top, right, bottom).
    let top = cutout.find("Bounds=[").and_then(|bounds| {
        let rest = &cutout[bounds..];
        let second = rest.match_indices("Rect(").nth(1)?.0;
        numbers_after(&rest[second..], "Rect(")
    });
    let hole = match top.as_deref() {
        Some(&[left, top, right, bottom]) if right > left && bottom > top => {
            // A round hole says so itself: `m X,Y a R,R …` starts at its
            // right edge. Anything else is drawn to fill its box.
            let spec = numbers_after(cutout, "cutoutSpec={m ")
                .filter(|_| cutout.contains(" a "))
                .filter(|n| n.len() >= 4 && (n[2] - n[3]).abs() < 0.01);
            Some(match spec {
                Some(n) => (n[0] - n[2], n[1], n[2]),
                None => {
                    let radius = (right - left).min(bottom - top) / 2. * 0.6;
                    ((left + right) / 2., (top + bottom) / 2., radius)
                }
            })
        }
        _ => None,
    };
    let corner_radius = dump
        .find("RoundedCorner{position=TopLeft, radius=")
        .and_then(|at| numbers_after(&dump[at..], "radius="))
        .and_then(|n| n.first().copied())
        .map(|r| r as u32)
        .filter(|r| *r > 0);
    Some(SystemShape { hole, corner_radius, inset_top })
}

/// The system settings packages that make the emulator take a model's own
/// shape, best first. Pixels have their own; newer Pixels borrow the last
/// one with the same screen; other makers' phones with a centred camera
/// borrow the Pixel whose screen is as wide, so the hole sits in the
/// middle where theirs does.
pub fn shape_overlays(spec: &DeviceSpec) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let own = spec.id.replace('-', "_");
    if spec.id.starts_with("pixel-") {
        names.push(own.clone());
        // Pixel 10 and 11 keep the 9's screens.
        for newer in ["pixel_10", "pixel_11"] {
            if let Some(rest) = own.strip_prefix(newer) {
                names.push(format!("pixel_9{rest}"));
            }
        }
    }
    if spec.cutout == crate::Cutout::PunchHole {
        names.push(
            match spec.width {
                1080 => "pixel_8",
                1280 => "pixel_9_pro",
                1344 => "pixel_8_pro",
                _ => "",
            }
            .to_string(),
        );
    }
    names.retain(|name| !name.is_empty());
    names.dedup();
    names
}

/// Switches on the model's own shape (the first of its settings packages
/// the system has) and reads the result. Takes a few seconds the first
/// time, as Android redraws itself.
pub fn apply_shape(adb: &Adb, spec: &DeviceSpec) -> Option<SystemShape> {
    let quick = Duration::from_secs(20);
    let list = adb.run(&["shell", "cmd overlay list"], quick).unwrap_or_default();
    let chosen = shape_overlays(spec).into_iter().find(|name| {
        list.contains(&format!("com.android.internal.emulation.{name}\n"))
            || list.contains(&format!("com.android.internal.emulation.{name}\r"))
    });
    if let Some(name) = chosen {
        let mut changed = false;
        for package in [
            format!("com.android.internal.emulation.{name}"),
            format!("com.android.systemui.emulation.{name}"),
        ] {
            let on = list.lines().any(|l| l.trim() == format!("[x] {package}"));
            let known = list.lines().any(|l| l.trim().ends_with(&package));
            if known && !on {
                let command = format!("cmd overlay enable --user 0 {package}");
                changed |= adb.run(&["shell", &command], quick).is_ok();
            }
        }
        // Android redraws itself after the change; the shape is right
        // once it reports the cut-out (a few seconds, longer on a first
        // start).
        let _ = changed;
        let until = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let shape = read_shape(adb);
            if shape.is_some_and(|shape| shape.hole.is_some()) || std::time::Instant::now() > until
            {
                return shape;
            }
            std::thread::sleep(Duration::from_millis(800));
        }
    }
    read_shape(adb)
}

/// What the device says its screen's shape is, changing nothing.
pub fn read_shape(adb: &Adb) -> Option<SystemShape> {
    let dump = adb.run(&["shell", "dumpsys display"], Duration::from_secs(20)).ok()?;
    let line = dump.lines().find(|l| l.contains("cutout DisplayCutout{"))?;
    parse_shape(line)
}
