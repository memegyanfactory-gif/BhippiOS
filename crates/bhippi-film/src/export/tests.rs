use std::path::Path;
use std::sync::Arc;

use bhippi_video::time::Rate;

use super::aac::{Aac, SKIP};
use super::coder::{Packer, Wish, encoders, ways, whole};
use super::mp4::{self, One};
use super::nv12::Nv12;
use super::stream::Codec;
use crate::draw::Sheet;
use crate::sound::{RATE, Stereo};

#[test]
fn trial_sound() {
    let mut r = 1u32;
    let mut low = 0.0f32;
    let noise: Vec<Stereo> = (0..48_000)
        .map(|_| {
            r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            low += ((r >> 16) as f32 / 32_768.0 - 1.0 - low) * 0.3;
            [low * 0.6, -low * 0.3]
        })
        .collect();
    let mut sound = Aac::new(192_000).unwrap();
    noise.chunks(1_000).for_each(|c| sound.give(c).unwrap());
    sound.end().unwrap();
    let packets = sound.take();
    let sizes: Vec<u32> = packets.iter().map(|p| p.len() as u32).collect();
    let about = sound.about();
    let heard = mp4::Sound { about: &about, bits: 192_000, all: &sizes, skip: 0, length: 48_000 };
    let mut file = mp4::plan(None, Some(&heard)).unwrap().head;
    packets.iter().for_each(|p| file.extend(p));
    std::fs::write("D:/BhippiBuild/export/try/noise.m4a", file).unwrap();
    let raw: Vec<u8> = noise.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write("D:/BhippiBuild/export/try/noise.f32", raw).unwrap();
    println!("{} packets", packets.len());
}

/// The first parts by themselves: pictures with their number in them.
#[test]
fn trial() {
    let all = encoders();
    println!("{all:?}");
    let out = Path::new("D:/BhippiBuild/export/try");
    let n = 95u32;
    let size = [640, 360];
    let rate = Rate::USUAL;
    let mut sound = Aac::new(160_000).unwrap();
    let length = 48_000 * 95 / 30;
    let tone: Vec<Stereo> = (0..length)
        .map(|i| {
            let on = i % 48_000 < 4_800;
            let v = if on {
                (i as f32 * std::f32::consts::TAU * 1_000.0 / 48_000.0).sin() * 0.7
            } else {
                0.0
            };
            [v; 2]
        })
        .collect();
    tone.chunks(4_800).for_each(|c| sound.give(c).unwrap());
    sound.end().unwrap();
    let packets = sound.take();
    println!("{} packets, about {:02x?}", packets.len(), sound.about());
    for codec in [Codec::H264, Codec::Hevc] {
        for way in ways(&all, codec, true, rate) {
            let wish = Wish { size, rate, bits: 3_000_000 };
            let t = std::time::Instant::now();
            let mut p = match Packer::new(&way, &wish) {
                Ok(p) => p,
                Err(e) => {
                    println!("{way:?}: {e}");
                    continue;
                }
            };
            let began = t.elapsed();
            for i in 0..n {
                let mut s = Sheet::raw(size, false);
                for (k, px) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let (x, y) = (k as u32 % 640, k as u32 / 640);
                    let v = if y < 45 {
                        if i >> (x / 80) & 1 == 1 { 235 } else { 20 }
                    } else {
                        ((x + y + i * 3) & 127) as u8 + 60
                    };
                    *px = [v, v, v, 255];
                }
                let first = [(0, 60), (60, 20), (80, 15)].iter().find(|f| f.0 == i).map(|f| f.1);
                p.give(Arc::new(Nv12::of(&s, whole(&way, size))), first).unwrap();
            }
            p.end().unwrap();
            let pieces = p.take();
            println!(
                "{way:?}: set up in {began:?}, all in {:?}, pieces of {:?} pictures and {:?} bytes",
                t.elapsed(),
                pieces.iter().map(|p| p.all.len()).collect::<Vec<_>>(),
                pieces.iter().map(|p| p.data.len()).collect::<Vec<_>>()
            );
            assert!(pieces.iter().all(|p| p.sets == pieces[0].sets));
            let mut ones: Vec<One> = Vec::new();
            for p in &pieces {
                let from = ones.len() as u32;
                ones.extend(p.all.iter().map(|o| One { shown: o.shown + from, ..*o }));
            }
            let pictures = mp4::Pictures { size, rate, codec, sets: &pieces[0].sets, all: &ones };
            let sizes: Vec<u32> = packets.iter().map(|p| p.len() as u32).collect();
            let about = sound.about();
            let heard =
                mp4::Sound { about: &about, bits: 160_000, all: &sizes, skip: SKIP, length };
            let plan = mp4::plan(Some(&pictures), Some(&heard)).unwrap();
            let data: Vec<u8> = pieces.iter().flat_map(|p| p.data.clone()).collect();
            let place: Vec<usize> = ones
                .iter()
                .scan(0, |at, o| {
                    let was = *at;
                    *at += o.bytes as usize;
                    Some(was)
                })
                .collect();
            let mut file = plan.head.clone();
            for r in &plan.runs {
                if r.sound {
                    packets[r.all.clone()].iter().for_each(|p| file.extend(p));
                } else {
                    let from = place[r.all.start];
                    let to = place.get(r.all.end).copied().unwrap_or(data.len());
                    file.extend(&data[from..to]);
                }
            }
            assert_eq!(file.len() as u64, plan.bytes);
            let to = out.join(format!("trial_{codec:?}_{}_{:?}.mp4", way.chip, way.care));
            std::fs::write(&to, file).unwrap();
            let mut film = crate::reader::Film::open(&to).unwrap();
            println!("  {:?}", film.facts);
            let mut last = -1;
            for i in 0..n {
                let (at, p) = film.at(crate::ticks::begin(i.into(), rate)).unwrap().unwrap();
                assert!(at > last);
                last = at;
                let s = p.small(size);
                let bits = (0..8)
                    .filter(|b| s.bgra[(20 * 640 + b * 80 + 40) * 4] > 128)
                    .fold(0, |v, b| v | 1 << b);
                assert_eq!(bits, i, "{way:?}");
            }
        }
    }
    let _ = RATE;
}
