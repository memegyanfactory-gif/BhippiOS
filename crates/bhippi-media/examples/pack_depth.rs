//! Makes `data/depth.bin`, the depth model that comes with Bhippi, out of its
//! makers' own file (Depth-Anything-V2-Small-hf, `model.safetensors`, 99 MB):
//!
//!     cargo run -p bhippi-media --example pack_depth -- <model.safetensors> <depth.bin>
//!
//! Large tables get five bits for each number and a scale for every 32 of
//! them, everything else 16 bits.

use bhippi_media::guess::{GROUP, Weights, half, halved};
use serde_json::{Map, Value, json};

fn main() {
    let mut names = std::env::args().skip(1);
    let (Some(from), Some(into)) = (names.next(), names.next()) else {
        eprintln!("pack_depth <model.safetensors> <depth.bin>");
        std::process::exit(2);
    };
    let bytes = std::fs::read(&from).unwrap_or_else(|e| panic!("{from}: {e}"));
    let all = Weights::of(bytes).unwrap_or_else(|e| panic!("{from}: {e}"));
    let mut names: Vec<&str> = all.names().collect();
    names.sort_unstable();
    let (mut table, mut data) = (Map::new(), Vec::new());
    for name in names {
        let shape = all.shape(name).unwrap_or_default();
        let v = all.get(name, &shape).unwrap_or_else(|e| panic!("{e}"));
        let start = data.len();
        let large = v.len() > 4000 && !name.contains("position");
        if large {
            v.chunks(GROUP).for_each(|g| data.extend(packed(g)));
        } else {
            v.iter().for_each(|v| data.extend(half(*v).to_le_bytes()));
        }
        let kind = if large { "Q5" } else { "F16" };
        let one = json!({ "dtype": kind, "shape": shape, "data_offsets": [start, data.len()] });
        table.insert(name.into(), one);
    }
    let head = Value::Object(table).to_string();
    let mut out = (head.len() as u64).to_le_bytes().to_vec();
    out.extend(head.bytes());
    out.extend(data);
    std::fs::write(&into, &out).unwrap_or_else(|e| panic!("{into}: {e}"));
    println!("{into}: {:.1} MB", out.len() as f64 / 1e6);
}

/// One group with the scale that loses least.
fn packed(v: &[f32]) -> Vec<u8> {
    let steps = |k: f32| v.iter().map(move |v| (v / k).round().clamp(-16.0, 15.0));
    let lost = |k: f32| -> f32 { steps(k).zip(v).map(|(q, v)| (q * k - v).powi(2)).sum() };
    // The largest may use the one step more there is below nothing.
    let most = v.iter().copied().fold(0f32, |a, b| if b.abs() > a.abs() { b } else { a });
    let mut best = (f32::MAX, 0u16);
    for n in 0..=24 {
        let k = -most / 16.0 * (0.75 + 0.0125 * n as f32);
        if k == 0.0 {
            break;
        }
        // The scale that fits these steps best.
        let (up, down) =
            steps(k).zip(v).fold((0f32, 0f32), |(a, b), (q, v)| (a + q * v, b + q * q));
        for k in [k, if down > 0.0 { up / down } else { k }].map(half) {
            if halved(k) != 0.0 && lost(halved(k)) < best.0 {
                best = (lost(halved(k)), k);
            }
        }
    }
    let k = halved(best.1);
    let mut bits = [0u8; GROUP * 5 / 8];
    for (i, v) in v.iter().enumerate() {
        let q = if k == 0.0 { 16 } else { ((v / k).round().clamp(-16.0, 15.0) + 16.0) as u16 };
        let (at, by) = (i * 5 / 8, i * 5 % 8);
        bits[at] |= (q << by) as u8;
        if by > 3 {
            bits[at + 1] |= (q >> (8 - by)) as u8;
        }
    }
    // Places a last, shorter group leaves over stand for nothing.
    for i in v.len()..GROUP {
        bits[i * 5 / 8] |= (16u16 << (i * 5 % 8)) as u8;
        if i * 5 % 8 > 3 {
            bits[i * 5 / 8 + 1] |= (16u16 >> (8 - i * 5 % 8)) as u8;
        }
    }
    [&best.1.to_le_bytes()[..], &bits[..]].concat()
}
