//! How a finished vehicle stands. An aircraft with a tail wheel is drawn
//! level, painted and shaded so, and tipped back onto that wheel at the very
//! end.
use crate::Vehicle;

/// Turns the whole vehicle nose up by so many degrees about a line across it
/// at this height and z: the axle of its main wheels.
pub(crate) fn tip(made: &mut Vehicle, [degrees, y, z]: [f64; 3]) {
    let (s, c) = degrees.to_radians().sin_cos();
    let way = |p: [f64; 3]| [p[0], p[1] * c + p[2] * s, p[2] * c - p[1] * s];
    let at = |p: [f64; 3]| {
        let q = way([p[0], p[1] - y, p[2] - z]);
        [q[0], q[1] + y, q[2] + z]
    };
    let wide = |p: [f32; 3]| p.map(f64::from);
    let small = |p: [f64; 3]| p.map(|v| v as f32);
    let fine = |p: [f64; 3]| p.map(|v| ((v * 32768.0).round() / 32768.0) as f32);
    let plus = |a: [f64; 3], b: [f64; 3]| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
    let less = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    // Where each node stands: before, and now. What stands at the origin
    // stays there, only its shape is tipped.
    let mut places: Vec<([f64; 3], [f64; 3])> = Vec::new();
    for n in &mut made.scene.nodes {
        let from = n.parent.map_or(([0.0; 3], [0.0; 3]), |i| places[i]);
        let old = plus(from.0, wide(n.translation));
        let own = n.parent.is_none() && old == [0.0; 3];
        let new = if own { old } else { at(old) };
        n.translation = small(less(new, from.1));
        places.push((old, new));
        for m in &mut n.meshes {
            for p in &mut m.positions {
                let q = at(plus(old, wide(*p)));
                for k in 0..3 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
                *p = fine(less(q, new));
            }
            for p in &mut m.normals {
                *p = small(way(wide(*p)));
            }
        }
        if let Some(m) = &mut n.motion {
            m.axis = small(way(wide(m.axis)));
        }
        for p in n.belt.iter_mut().flat_map(|b| &mut b.path) {
            let q = way([0.0, f64::from(p[0]), f64::from(p[1])]);
            *p = [q[1] as f32, q[2] as f32, p[2] - degrees as f32];
        }
    }
    for k in 0..made.scene.nodes.len() {
        let Some(node) = made.scene.nodes[k].aim.as_ref().map(|a| a.node) else { continue };
        let (old, new) = places[node];
        if let Some(a) = &mut made.scene.nodes[k].aim {
            a.at = small(less(at(plus(old, wide(a.at))), new));
        }
    }
    for l in &mut made.facts.lights {
        for p in &mut l.p {
            *p = small(at(wide(*p)));
        }
        l.dir = small(way(wide(l.dir)));
    }
    for m in &mut made.facts.moves {
        m.axis = small(way(wide(m.axis)));
    }
    for w in &mut made.facts.views {
        w.at = at(w.at);
        w.to = at(w.to);
    }
    if lo[0] <= hi[0] {
        made.facts.size_m = small(less(hi, lo));
    }
}
