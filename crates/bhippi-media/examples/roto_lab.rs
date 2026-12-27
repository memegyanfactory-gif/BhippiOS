//! lab: follow one shape, print times, save overlays
use bhippi_draw::Pic;
use bhippi_media::{Place, clip::Frames, files, follow, layer::Sizes, planes::Planes, canvas};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (dir, film, from, to, points, out) = (&a[0], &a[1], a[2].parse::<usize>().unwrap(), a[3].parse::<usize>().unwrap(), &a[4], &a[5]);
    let show: Vec<usize> = a[6].split(',').map(|v| v.parse().unwrap()).collect();
    let t = std::time::Instant::now();
    let f = Frames::open(&Place::new(dir), &[film], Some(from), Some(to)).unwrap();
    println!("{} frames {:?} in {} ms", f.count, f.size, t.elapsed().as_millis());
    let k = follow::times(f.size);
    // "frame: x,y x,y | frame: ..." or just the points for the first frame
    let lines: Vec<(usize, Vec<[f64; 2]>)> = points.split('|').map(|p| {
        let (at, p) = p.split_once(':').map_or((from, p), |(a, p)| (a.trim().parse().unwrap(), p));
        let n: Vec<f64> = p.split([',', ' ']).filter(|p| !p.is_empty()).map(|p| p.parse().unwrap()).collect();
        (at, n.chunks(2).map(|c| [c[0] / k as f64, c[1] / k as f64]).collect())
    }).collect();
    let get = |i: usize| Sizes::of(Planes::of(&f.get(i - from).unwrap()).smaller(k));
    let (w, h) = { let g = get(from); (g.0[0].w, g.0[0].h) };
    let t = std::time::Instant::now();
    let keys: Vec<follow::Key> = lines.iter().map(|(at, l)| { let is = get(*at); let on = follow::keyed(&is.0[0], &follow::held(l, w, h), 10.0, &[]); follow::Key::new(*at, is, on) }).collect();
    println!("key {} ms", t.elapsed().as_millis());
    let mut tiles = Vec::new();
    let mut save = |i: usize, step: &follow::Step, drawn: Option<&[[f64; 2]]>| {
        let p = f.get(i).unwrap();
        let v = canvas::View::new(f.size, None, Some(900.0));
        let mut s = v.of(&p);
        for (j, c) in s.px.iter_mut().enumerate() {
            let (x, y) = ((j % v.size()[0]) as f64 / v.scale / k as f64, (j / v.size()[0]) as f64 / v.scale / k as f64);
            let (x, y) = ((x as usize).min(w - 1), (y as usize).min(h - 1));
            if step.on[y * w + x] {
                *c = [(c[0] as u32 * 6 / 10) as u8, (c[1] as u32 * 6 / 10 + 100) as u8, (c[2] as u32 * 6 / 10) as u8, 255];
                if x == 0 || y == 0 || x + 1 == w || y + 1 == h || !step.on[y * w + x - 1] || !step.on[y * w + x + 1] || !step.on[(y - 1) * w + x] || !step.on[(y + 1) * w + x] { *c = [255, 60, 200, 255]; }
            }
        }
        if let Some(l) = drawn { let q: Vec<[f32; 2]> = l.iter().map(|q| v.put([q[0] * k as f64, q[1] * k as f64])).collect(); canvas::line(&mut s, &q, true, 1.5, canvas::CYAN); }
        tiles.push((format!("{} sure {:.2}", from + i, step.sure), s));
    };
    let t = std::time::Instant::now();
    let never = t + std::time::Duration::from_secs(500);
    let mut steps: std::collections::BTreeMap<usize, follow::Step> = Default::default();
    for n in 0..keys.len() {
        let (a, b) = (&keys[n], keys.get(n + 1));
        let mut way = follow::Way::default();
        let end = b.map_or(to, |b| (a.frame + b.frame) / 2);
        let near = |n: usize| if n + 1 < keys.len() { n..n + 2 } else { n..n + 1 };
        way.go(&get, &keys[near(n)], 0, end, never);
        steps.extend(way.0);
        let start = if n == 0 { from } else { (keys[n - 1].frame + a.frame) / 2 + 1 };
        let part = if n == 0 { 0..1 } else { n - 1..n + 1 };
        if start < a.frame { let mut way = follow::Way::default(); let at = part.len() - 1; way.go(&get, &keys[part], at, start, never); steps.extend(way.0); }
    }
    println!("{} ms a frame", t.elapsed().as_millis() / (f.count.max(2) - 1) as u128);
    println!("{}", steps.iter().map(|(i, s)| format!("{i}:{:.2}{} ", s.sure, s.odd.map_or(String::new(), |o| format!("({:.0},{:.0} {:.1}%)", o.0[0] * k as f32, o.0[1] * k as f32, o.1 * 100.0)))).collect::<String>());
    for i in show { save(i - from, &steps[&i], lines.iter().find(|l| l.0 == i).map(|l| l.1.as_slice())); }
    let small: Vec<(String, Pic)> = tiles.into_iter().map(|(n, p)| { let k = 520.0 / p.w.max(p.h) as f64; let (w, h) = ((p.w as f64 * k) as usize, (p.h as f64 * k) as usize); (n, canvas::resized(&p, [0.0, 0.0, p.w as f64, p.h as f64], w, h)) }).collect();
    let cols = if small[0].1.w > small[0].1.h { 3 } else { 5 };
    std::fs::write(out, files::png(&canvas::sheet(&small, cols)).unwrap()).unwrap();
}
