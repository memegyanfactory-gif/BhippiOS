//! The vehicles of the library (engine plan G3.48f). The program holds only
//! what they are made from: their settings files and kits, which `build.rs`
//! packs from `crates/bhippi-vehicle/vehicles`, and a small picture of each.
//! The model is made when one is added to a project. The list,
//! `library/vehicles.json`, is written by `tools/library/vehicles.py`.

use std::ops::RangeInclusive;

use bhippi_engine::world::EngineError;

use crate::library::{Loaded, Pack};
use crate::packed::VEHICLES;

/// The ending of the settings a vehicle is made from.
pub(crate) const FILE: &str = bhippi_vehicle::FILE;
/// Sides of its largest pictures in pixels: what one may ask for. Who does
/// not ask gets the most.
pub(crate) const PICTURES: RangeInclusive<u32> = 256..=4096;

/// The settings of a vehicle, a kit (`kits/gun.kit.json`) or a picture
/// (`vehicles/jet.jpg`), by its name in the pack.
pub(crate) fn file(name: &str) -> Option<Vec<u8>> {
    VEHICLES.file(name)
}

/// The settings of a vehicle with all they build on: relatives and kits.
pub(crate) fn read(settings: &str) -> Result<bhippi_vehicle::Spec, String> {
    let text = |name: &str| VEHICLES.text(name);
    bhippi_vehicle::read_with(&text(settings)?, &text)
}

/// Makes the model, its pictures at most so many pixels a side.
pub(crate) fn glb_of(settings: &str, pictures: u32) -> Result<Vec<u8>, EngineError> {
    read(settings)
        .and_then(|spec| bhippi_vehicle::make_at(&spec, pictures)?.glb())
        .map_err(|e| EngineError::new("vehicle_failed", settings, e))
}

pub(crate) fn pack() -> Loaded {
    let pack = serde_json::from_str(include_str!("../library/vehicles.json"))
        .unwrap_or_else(|_| Pack::empty("Vehicles"));
    Loaded::built_in("vehicles", pack)
}
