#![allow(non_snake_case)]
// lab: strands and soft edge of one picture: hair_lab <picture> <rough outline> <out folder/name> <zoom x0,y0,x1,y1> ...
use bhippi_draw::Pic;
use bhippi_media::{canvas, files, follow, matte, planes::{Planes, depth}, strand::{self, Lines, Zone}};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let p = files::picture(std::path::Path::new(&a[0])).unwrap();
    let k = follow::times([p.w, p.h]);
    let n: Vec<f64> = a[1].split([',', ' ']).filter(|p| !p.is_empty()).map(|p| p.parse().unwrap()).collect();
    let line: Vec<[f64; 2]> = n.chunks(2).map(|c| [c[0] / k as f64, c[1] / k as f64]).collect();
    let is = Planes::of(&p);
    let t = std::time::Instant::now();
    let small = is.smaller(k);
    let on = follow::keyed(&small, &follow::held(&line, small.w, small.h), 10.0, &[]);
    let d = depth(&on, small.w, small.h);
    let deep = follow::enlarged(&d, [small.w, small.h], k, [p.w, p.h]);
    println!("mask {} ms", t.elapsed().as_millis());
    let t = std::time::Instant::now();
    let reach = std::env::var("REACH").map_or(85.0, |v| v.parse().unwrap());
    let near = matte::Sides::of(&is, &deep, 3.0, 3.0);
    let g = strand::grain(&is, |i| deep.v[i] < -4.0);
    println!("grain {g:?}");
    // the hair against its ground, on the whole
    let edge: Vec<usize> = (0..p.w * p.h).filter(|i| deep.v[*i] < 0.0 && deep.v[*i] > -reach).step_by(7).collect();
    let mean = |s: usize| { let mut m = [0f32; 3]; for i in &edge { let c = near.colour(s, i % p.w, i / p.w); (0..3).for_each(|k| m[k] += c[k] / edge.len() as f32); } m };
    let (own, ground) = (mean(0), mean(1));
    println!("hair {own:.0?} ground {ground:.0?}");
    // BRUSH="x,y x,y ...": strands only near this line
    let brush: Option<Vec<bool>> = std::env::var("BRUSH").ok().map(|b| { let n: Vec<f64> = b.split([',', ' ']).filter(|p| !p.is_empty()).map(|p| p.parse().unwrap()).collect(); let l: Vec<[f64; 2]> = n.chunks(2).map(|c| [c[0], c[1]]).collect(); (0..p.w * p.h).map(|i| bhippi_media::geo::from_line([(i % p.w) as f64, (i / p.w) as f64], &l, false).0 < reach as f64).collect() });
    let zone = Zone { deep: &deep, reach, only: brush.as_deref() };
    let mut last = None; let mut look = None;
    let env = std::env::var("ONLY").ok(); let only = env.as_deref(); let rounds = std::env::var("ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    for m in strand::mixes(own, ground, &g) {
        let t = std::time::Instant::now();
        if only.is_some_and(|o| o != m.name) { continue; }
        let l = matte::Look::of(&is, &deep, &near, m.of, reach); let r = l.seen.part.clone();
        let s = Lines::every(&l.seen, &zone, Vec::new(), rounds, 3.0);
        println!("{:6} clear {:5.1}  weights {:5.2?}: {} strands, {:.0} px long together, {} ms", m.name, m.clear, m.of, s.len(), s.iter().map(|s| s.long()).sum::<f64>(), t.elapsed().as_millis());
        if std::env::var("SOFTS").is_ok() { for v in [0.2, 0.35, 0.5, 0.65, 0.8, 1.0] { let mut t = s.clone(); t.iter_mut().for_each(|s| s.soft = v); let on = strand::cover(&t, p.w, p.h); let (mut a, mut b) = (0f64, 0f64); for i in 0..p.w * p.h { if deep.v[i] < -13.0 && zone.has(i) { let v = r.v[i].clamp(-0.3, 1.2) as f64; a += v * v; b += (v - on[i] as f64).powi(2); } } println!("   all soft {v}: explained {:.1} %", 100.0 * (1.0 - b / a)); } }
        { let on = strand::cover(&s, p.w, p.h); let (mut a, mut b, mut c, mut d) = (0f64, 0f64, 0f64, 0f64); for i in 0..p.w * p.h { if deep.v[i] < -13.0 && zone.has(i) { let v = r.v[i].clamp(-0.3, 1.2) as f64; a += v * v; b += (v - on[i] as f64).powi(2); c += (v - on[i] as f64).max(0.0).powi(2); d += (on[i] as f64 - v).max(0.0).powi(2); } }
          println!("explained {:.1} %  left missing {:.1} %  too much {:.1} %   mean length {:.1}", 100.0 * (1.0 - b / a), 100.0 * c / a, 100.0 * d / a, s.iter().map(|s| s.long()).sum::<f64>() / s.len() as f64); }
        last = Some(s); look = Some(l);
    }
    let mut s = last.unwrap();
    matte::coloured(&mut s, &is, &near, look.as_ref().unwrap(), &deep);
    println!("all {} ms", t.elapsed().as_millis());
    if let Ok(at) = std::env::var("NEAR") { let NS = &near; let q: Vec<f64> = at.split(',').map(|v| v.parse().unwrap()).collect();
        for s in s.iter().filter(|s| bhippi_media::geo::from_line([q[0], q[1]], &s.line, false).0 < 3.0) { let l = look.as_ref().unwrap(); let (x, y) = (q[0] as usize, q[1] as usize);
            if std::env::var("ROWS").is_ok() { for q in s.line.windows(2) { let y = q[0][1].round() + 0.5; let (a, b) = (q[0], q[1]); if (a[1] - y) * (b[1] - y) <= 0.0 && a[1] != b[1] { let x = a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]); let row = |x: i64| is.px(y as usize * p.w + (x.clamp(0, p.w as i64 - 1)) as usize)[1]; let m = x as i64; let best = (m - 3..=m + 3).min_by(|a, b| row(*a).total_cmp(&row(*b))).unwrap(); let (l, c, r) = (row(best - 1), row(best), row(best + 1)); let sub = (l - r) as f64 / (2.0 * (l + r - 2.0 * c).max(1.0) as f64); println!("  y {y:.1}: line at {x:.2}, darkest at {:.2} ({c:.0}), off {:.2}", best as f64 + 0.5 + sub, x - (best as f64 + 0.5 + sub)); } } }
            println!("strand {:.0?} to {:.0?} wide {:.2?} soft {:.2} clear {:.1} colour {:.0?}; look {:.0?} ground {:.0?} hair {:.0?} here {:.0?}", s.line[0], s.line[s.line.len() - 1], s.at(0.5).2, s.soft, s.clear, s.colour, l.colour(NS, x, y), NS.colour(1, x, y), NS.colour(0, x, y), is.px(y * p.w + x)); } }
    let t = std::time::Instant::now();
    let far = matte::Sides::of(&is, &deep, 3.0, 13.0);
    let fine: Vec<f32> = brush.as_ref().map_or(vec![1.0; p.w * p.h], |b| b.iter().map(|b| f32::from(*b)).collect());
    let m = matte::matte(&is, &deep, &far, matte::Edge { at: &|i| [2.5 + 2.5 * fine[i], 2.5 + 10.5 * fine[i], 2.5], grain: 9.0 }, &s);
    println!("matte {} ms", t.elapsed().as_millis());
    let bare = matte::matte(&is, &deep, &far, matte::Edge { at: &|_| [2.5; 3], grain: 9.0 }, &[]);
    let over = |m: &matte::Matte, g: [f32; 3]| { let mut o = p.clone(); for i in 0..p.w * p.h { let c = m.colour.px(i); let a = m.on[i]; o.px[i] = [0, 1, 2].map(|k| (c[k] * a + g[k] * (1.0 - a)).round() as u8).into_iter().chain([255]).collect::<Vec<_>>().try_into().unwrap(); } o };
    let green = [70.0, 150.0, 90.0];
    let (new, old) = (over(&m, green), over(&bare, green));
    // laid back over the ground as it is near by: what is still seen in the difference was missed
    let wall = matte::Sides::of(&is, &deep, 3.0, 26.0);
    let mut back = p.clone(); let mut miss = p.clone();
    for i in 0..p.w * p.h { let (x, y) = (i % p.w, i / p.w); let (c, b, a) = (m.colour.px(i), wall.colour(1, x, y), m.on[i]); let v: [f32; 3] = std::array::from_fn(|k| c[k] * a + b[k] * (1.0 - a)); let o = is.px(i); back.px[i] = [v[0] as u8, v[1] as u8, v[2] as u8, 255]; let d = (0..3).map(|k| v[k] - o[k]).sum::<f32>() / 3.0; let g = (128.0 + d * 3.0).clamp(0.0, 255.0) as u8; miss.px[i] = [g, g, g, 255]; }
    println!("thickness {:.2?}", { let mut t: Vec<f32> = s.iter().map(|s| s.thick()).collect(); t.sort_by(f32::total_cmp); [t[0], t[t.len() / 4], t[t.len() / 2], t[t.len() * 3 / 4], t[t.len() - 1]] });
    println!("softness {:.2?}", { let mut t: Vec<f32> = s.iter().map(|s| s.soft).collect(); t.sort_by(f32::total_cmp); [t[0], t[t.len() / 4], t[t.len() / 2], t[t.len() * 3 / 4], t[t.len() - 1]] });
    let mut mask = p.clone(); for i in 0..p.w * p.h { let v = (m.on[i] * 255.0) as u8; mask.px[i] = [v, v, v, 255]; }
    for (n, area) in a[3..].iter().enumerate() {
        let b: Vec<f64> = area.split(',').map(|v| v.parse().unwrap()).collect();
        let area = [b[0], b[1], b[2] - b[0], b[3] - b[1]];
        let v = canvas::View::new([p.w, p.h], Some(area), Some(900.0));
        let mut lined = v.of(&p);
        for (i, s) in s.iter().enumerate() {
            let c = [[255, 60, 200, 255], [60, 200, 255, 255], [255, 190, 40, 255], [120, 255, 90, 255]][i % 4];
            let q: Vec<[f32; 2]> = s.line.iter().map(|q| v.put(*q)).collect();
            canvas::line(&mut lined, &q, false, 1.3, c);
            canvas::dot(&mut lined, q[0], 2.5, c);
        }
        let tiles: Vec<(String, Pic)> = vec![("picture".into(), v.of(&p)), ("each strand found".into(), lined), ("cut out with strands".into(), v.of(&new)), ("laid back over the wall".into(), v.of(&back)), ("what is missing (light) or too much (dark)".into(), v.of(&miss))]; let _ = (&mask, &old);
        std::fs::write(format!("{}{n}.png", a[2]), files::png(&canvas::sheet(&tiles[..], 3)).unwrap()).unwrap();
    }
}
