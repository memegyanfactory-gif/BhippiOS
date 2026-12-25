//! What an eye would notice, named, with the setting that mends it: an agent
//! that cannot judge a picture well still learns what is wrong.

use bhippi_formats::glb::GlbAsset;
use serde::Serialize;

use crate::math::*;
use crate::surface::Surface;
use crate::{Settings, clothes};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fault {
    pub piece: String,
    pub what: String,
    /// Which setting to change, and how.
    pub fix: String,
}

fn fault(piece: &str, what: String, fix: &str) -> Fault {
    Fault { piece: piece.into(), what, fix: fix.into() }
}

pub(crate) fn find(
    s: &Settings,
    pieces: &[&GlbAsset],
    skin: &Surface,
    eyes: [(V3, f32); 2],
    size: f32,
) -> Vec<Fault> {
    let mut out = Vec::new();
    for piece in pieces {
        let count = piece.positions.len().max(1);
        let share = |n: usize| n * 100 / count;
        // How far a point lies under the skin near it, in metres.
        let under = |p: &V3| {
            let kept = skin.outside(*p, 0.0).0;
            len(sub(kept, *p))
        };
        if piece.name == "hair" {
            let over = |p: &&V3| {
                eyes.iter().any(|(at, r)| {
                    let d = sub(**p, *at);
                    d[2] > 0.0 && d[0].abs() < r * 1.1 && d[1].abs() < r * 0.6
                })
            };
            let n = piece.positions.iter().filter(over).count();
            if n > 12 {
                out.push(fault(
                    "hair",
                    "hair hangs over the eyes".into(),
                    "Lower hair_length, or take another hair style.",
                ));
            }
            let n = piece.positions.iter().step_by(3).filter(|p| under(p) > 0.004 * size).count();
            if share(n * 3) > 6 {
                out.push(fault(
                    "hair",
                    format!("{}% of the hair lies under the skin", share(n * 3)),
                    "Bring the head-, forehead- and neck- shapes nearer to 0, or change seed.",
                ));
            }
        } else if clothes::CUTS.iter().any(|c| c.name == piece.name) {
            let n = piece.positions.iter().filter(|p| under(p) > 0.0015 * size).count();
            if share(n) > 3 {
                out.push(fault(
                    &piece.name,
                    format!("skin shows through {}% of it", share(n)),
                    "Bring the body's shapes nearer to 0, or wear something wider.",
                ));
            }
        }
    }
    let far: Vec<&str> =
        s.shapes.iter().filter(|(_, v)| v.abs() > 0.75).map(|(n, _)| n.as_str()).collect();
    if far.len() > 3 {
        out.push(fault(
            "body",
            format!("{} shapes are pushed past 0.75, which looks like a mask", far.len()),
            "Halve them: real faces differ by 0.2 to 0.5.",
        ));
    }
    let wears = |covers: &[&str]| {
        s.clothes.iter().any(|c| covers.contains(&c.split(' ').next().unwrap_or_default()))
    };
    if !wears(&["trousers", "shorts", "skirt", "leggings", "underwear"]) {
        out.push(fault(
            "clothes",
            "nothing is worn on the legs".into(),
            "Add trousers, shorts, a skirt or leggings to clothes.",
        ));
    }
    out
}
