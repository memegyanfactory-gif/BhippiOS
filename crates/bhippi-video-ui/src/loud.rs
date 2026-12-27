//! How loud films and videos are, and whether they are quiet for now: the
//! same for all of them.

use std::sync::Mutex;

use crate::stage::locked;

static LOUD: Mutex<(f32, bool)> = Mutex::new((1.0, false));

/// From 0 to 1, and quiet or not: to be kept from one start of the app to
/// the next.
pub fn loudness() -> (f32, bool) {
    *locked(&LOUD)
}

pub fn set_loudness(loud: f32, quiet: bool) {
    *locked(&LOUD) = (loud.clamp(0.0, 1.0), quiet);
}

/// By hand: down to nothing is quiet as well.
pub(crate) fn turn(loud: f32) {
    let loud = loud.clamp(0.0, 1.0);
    *locked(&LOUD) = (loud, loud == 0.0);
}

/// Quiet, or as loud as before. From nothing it comes back to something.
pub(crate) fn hush() {
    let mut l = locked(&LOUD);
    l.1 = !l.1;
    l.0 = if l.0 == 0.0 { 0.5 } else { l.0 };
}

/// What the player is told: the ear hears a half where a third is.
pub(crate) fn volume() -> f32 {
    let (loud, quiet) = loudness();
    if quiet { 0.0 } else { loud.powf(1.7) }
}

/// What a slider shows.
pub(crate) fn shown() -> f32 {
    let (loud, quiet) = loudness();
    if quiet { 0.0 } else { loud }
}
