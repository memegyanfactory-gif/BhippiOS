use bhippi_video::table::{EFFECTS, effect};

use super::*;

fn fx(id: &str, nums: &[f64]) -> Fx {
    let info = effect(id).unwrap();
    let all = info.knobs.iter().enumerate();
    Fx::Known { info, nums: all.map(|(i, k)| nums.get(i).copied().unwrap_or(k.usual)).collect() }
}

/// Every place has a colour of its own: more blue to the right, more green
/// further down.
fn field(size: [u32; 2]) -> Sheet {
    let mut s = Sheet::new(size, Some([90, 0, 0]));
    let w = size[0] as usize;
    for (i, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        p[0] = ((i % w) * 255 / w) as u8;
        p[1] = ((i / w) * 255 / size[1] as usize) as u8;
    }
    s
}

fn plain(size: [u32; 2], v: u8) -> Sheet {
    Sheet::new(size, Some([v; 3]))
}

fn after(mut s: Sheet, id: &str, nums: &[f64], now: f64) -> Sheet {
    apply(&mut s, &[fx(id, nums)], now);
    s
}

fn at(s: &Sheet, x: f64, y: f64) -> [u8; 4] {
    let [w, h] = s.size.map(f64::from);
    let i = (y * h).min(h - 1.0) as usize * s.size[0] as usize + (x * w).min(w - 1.0) as usize;
    s.bgra.as_chunks::<4>().0[i]
}

fn off(a: &Sheet, b: &Sheet) -> f64 {
    let all: u64 = a.bgra.iter().zip(&b.bgra).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    all as f64 / a.bgra.len() as f64
}

/// Whatever the size and the numbers are: a solid picture stays solid, and
/// nothing is where nothing was.
#[test]
fn every_effect_works_everywhere() {
    for size in [[160, 90], [61, 110], [3, 2], [1, 1]] {
        for e in EFFECTS {
            for pick in [0, 1, 2] {
                let nums: Vec<f64> =
                    e.knobs.iter().map(|k| [k.min, k.usual, k.max][pick]).collect();
                for now in [0.0, 1.234, 900.0] {
                    let s = after(field(size), e.id, &nums, now);
                    assert_eq!(s.size, size);
                    if e.id != "green_screen" {
                        let solid = s.bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
                        assert!(solid && !s.clear, "{} {nums:?} {size:?}", e.id);
                    }
                    let nothing = after(Sheet::new(size, None), e.id, &nums, now);
                    let empty = nothing.bgra.as_chunks::<4>().0.iter().all(|p| p[..3] == [0; 3]);
                    assert!(empty, "{} {nums:?} {size:?}", e.id);
                    if e.id != "bars" {
                        assert!(nothing.bgra.iter().all(|v| *v == 0), "{}", e.id);
                    }
                }
            }
        }
    }
}

#[test]
fn at_zero_nothing_happens() {
    let own = ["mirror", "flip", "bars", "posterise"];
    for e in EFFECTS.iter().filter(|e| !own.contains(&e.id)) {
        assert_eq!(after(field([40, 30]), e.id, &[0.0], 1.0), field([40, 30]), "{}", e.id);
    }
}

/// Small in the preview, large in the finished video: the same picture.
#[test]
fn effects_do_not_depend_on_the_size() {
    let half = |s: &Sheet| stretched(s, [0.0, 0.0, 1.0, 1.0], [160, 90]);
    for e in EFFECTS.iter().filter(|e| e.id != "grain") {
        let (large, small) = (field([320, 180]), half(&field([320, 180])));
        let large = after(large, e.id, &[], 1.3);
        let off = off(&half(&large), &after(small, e.id, &[], 1.3));
        assert!(off < 1.5, "{}: {off}", e.id);
    }
}

/// Letters with light around them keep it, whatever comes after.
#[test]
fn light_that_covers_nothing_stays() {
    let mut word = Sheet::new([160, 90], None);
    for y in 30..60 {
        word.bgra[(y * 160 + 50) * 4..(y * 160 + 110) * 4].fill(255);
    }
    let lit = after(word, "glow", &[1.0], 0.0);
    // A halo: close to it strong, further away less.
    let [b, _, _, a] = at(&lit, 0.5, 0.25);
    assert!(b > 15 && a == 0, "{b} {a}");
    assert!(at(&lit, 0.5, 0.31)[0] > b && at(&lit, 0.5, 0.15)[0] < b);
    for id in ["sharpen", "grain", "vignette", "leak", "spot"] {
        let [now, _, _, a] = at(&after(lit.clone(), id, &[0.2], 0.0), 0.5, 0.25);
        assert!(a == 0 && now.abs_diff(b) < 12, "{id}: {b}, then {now}");
    }
}

#[test]
fn dark_corners_and_a_bright_spot() {
    let s = after(plain([160, 90], 200), "vignette", &[0.5], 0.0);
    assert_eq!(at(&s, 0.5, 0.5)[..3], [200; 3]);
    assert_eq!(at(&s, 0.4, 0.4)[..3], [200; 3]);
    let corner = at(&s, 0.0, 0.0)[0];
    assert!((105..115).contains(&corner), "{corner}");
    assert_eq!(at(&s, 0.999, 0.999)[0], corner);
    // Twice as bright for each 1/1.7, only where it is asked for.
    let s = after(plain([160, 90], 60), "spot", &[0.5, 0.25, 0.75, 0.2], 0.0);
    let light = at(&s, 0.25, 0.75)[0];
    assert!((107..=109).contains(&light), "{light}");
    assert_eq!(at(&s, 0.8, 0.2)[0], 60);
    let s = after(plain([160, 90], 60), "spot", &[-1.0, 0.25, 0.75, 0.2], 0.0);
    let dark = at(&s, 0.25, 0.75)[0];
    assert!((17..=20).contains(&dark), "{dark}");
}

#[test]
fn grain_is_new_in_every_picture_of_film() {
    let see = |now| after(plain([320, 180], 128), "grain", &[0.5], now);
    // The same moment is the same noise, on every PC and at every pace.
    assert_eq!(see(1.0), see(1.0));
    assert_eq!(see(1.0), see(1.0 + 0.03));
    assert!(off(&see(1.0), &see(1.0 + 1.0 / 24.0)) > 2.0);
    // As light as before, all in all.
    let s = see(0.4);
    let all: u64 = s.bgra.as_chunks::<4>().0.iter().map(|p| u64::from(p[1])).sum();
    let mean = all as f64 / (320.0 * 180.0);
    assert!((mean - 128.0).abs() < 0.6, "{mean}");
    // Black film and white film have some too, but it never goes beyond.
    assert!(off(&after(plain([320, 180], 0), "grain", &[1.0], 0.0), &plain([320, 180], 0)) > 2.0);
}

#[test]
fn shapes_change_places() {
    let (w, h) = (81, 45);
    let from = field([w, h]);
    let place = |x: usize, y: usize| [x as f64 + 0.5, y as f64 + 0.5];
    let see = |s: &Sheet, [x, y]: [f64; 2]| at(s, x / f64::from(w), y / f64::from(h));
    for (x, y) in [(0, 0), (3, 40), (40, 22), (80, 44), (79, 1)] {
        let (own, back, down) = (place(x, y), place(80 - x, y), place(x, 44 - y));
        let flip = |way| see(&after(field([w, h]), "flip", &[way], 0.0), own);
        assert_eq!(flip(0.0), see(&from, back));
        assert_eq!(flip(1.0), see(&from, down));
        assert_eq!(flip(2.0), see(&from, place(80 - x, 44 - y)));
        let mirror = |side| see(&after(field([w, h]), "mirror", &[side], 0.0), own);
        assert_eq!(mirror(0.0), see(&from, if x > 40 { back } else { own }));
        assert_eq!(mirror(1.0), see(&from, if x < 40 { back } else { own }));
        assert_eq!(mirror(2.0), see(&from, if y > 22 { down } else { own }));
        assert_eq!(mirror(3.0), see(&from, if y < 22 { down } else { own }));
    }
}

#[test]
fn bars_leave_the_shape_that_was_asked_for() {
    let s = after(plain([192, 108], 200), "bars", &[2.0], 0.0);
    let seen = (0..108).filter(|y| at(&s, 0.5, (f64::from(*y) + 0.5) / 108.0)[0] > 100).count();
    assert_eq!((seen, at(&s, 0.5, 0.0)), (96, [0, 0, 0, 255]));
    let s = after(plain([192, 108], 200), "bars", &[1.0], 0.0);
    let seen = (0..192).filter(|x| at(&s, (f64::from(*x) + 0.5) / 192.0, 0.5)[0] > 100).count();
    assert_eq!((seen, at(&s, 0.0, 0.5)), (108, [0, 0, 0, 255]));
}

#[test]
fn few_steps_and_large_squares() {
    let s = after(field([256, 64]), "posterise", &[4.0], 0.0);
    let mut found: Vec<u8> = s.bgra.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
    found.sort_unstable();
    found.dedup();
    assert_eq!(found, [0, 85, 170, 255]);
    let s = after(field([320, 180]), "pixelate", &[1.0], 0.0);
    let row: Vec<u8> = s.row(5).as_chunks::<4>().0.iter().map(|p| p[0]).collect();
    let jumps = row.windows(2).filter(|p| p[0] != p[1]).count();
    // Sixteen over the height, so 28.4 to the side.
    assert_eq!(jumps, 28);
}

#[test]
fn a_green_screen_goes_and_the_rest_stays() {
    let one = |rgb: [u8; 3], nums: &[f64]| {
        at(&after(Sheet::new([8, 8], Some(rgb)), "green_screen", nums, 0.0), 0.5, 0.5)
    };
    // Greens as they come out of cameras, well lit and not so well.
    for green in [[0, 255, 0], [40, 180, 70], [20, 95, 35], [90, 200, 110]] {
        assert_eq!(one(green, &[0.5]), [0; 4], "{green:?}");
    }
    // Skin, white, grey, black, red, blue, yellow and brown hair stay.
    for rgb in [
        [224, 172, 140],
        [120, 78, 60],
        [255, 255, 255],
        [128, 128, 128],
        [4, 4, 4],
        [200, 30, 30],
        [30, 60, 200],
        [230, 200, 40],
        [70, 50, 35],
    ] {
        let got = one(rgb, &[0.4]);
        assert_eq!(got[3], 255, "{rgb:?}");
        // At most the green shine in it goes.
        assert!(got[2].abs_diff(rgb[0]) < 26 && got[0].abs_diff(rgb[2]) < 26, "{rgb:?}: {got:?}");
    }
    // The green shine on something white is gone.
    let edge = one([190, 215, 190], &[0.4, 0.2, 1.0]);
    assert!(edge[1] <= edge[2] + 3 && edge[3] > 250, "{edge:?}");
    // A blue one, and the green in front of it stays.
    assert_eq!(one([10, 40, 220], &[0.5, 0.2, 0.6, 240.0])[3], 0);
    assert_eq!(one([40, 180, 70], &[0.5, 0.2, 0.6, 240.0])[3], 255);
}

/// It takes a little more of the picture, so that nothing empty comes in.
#[test]
fn a_shake_never_shows_an_edge() {
    for size in [[160, 90], [90, 160]] {
        let mut s = plain(size, 90);
        // A line around it.
        let [w, h] = size.map(|n| n as usize);
        for (i, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                *p = [255; 4];
            }
        }
        for i in 0..200 {
            let now = f64::from(i) * 0.037;
            let s = after(s.clone(), "shake", &[1.0], now);
            // At most the line itself, never more of it than one pixel.
            let inside = s.bgra.as_chunks::<4>().0.iter().enumerate().all(|(i, p)| {
                let (x, y) = (i % w, i / w);
                p[0] == 90 || x < 1 || y < 1 || x >= w - 1 || y >= h - 1
            });
            assert!(inside, "{size:?} {now}");
        }
    }
}

#[test]
fn waves_go_on_and_come_back() {
    let from = field([160, 90]);
    let see = |now| after(field([160, 90]), "wave", &[1.0, 0.2, 1.0], now);
    assert!(off(&see(0.0), &from) > 0.8);
    assert!(off(&see(0.0), &see(0.25)) > 0.8);
    // Rows are where they were after a whole wave; columns take longer.
    assert!(off(&see(0.0), &see(100.0)) < 0.2);
}
