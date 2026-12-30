//! Parts that are made like whole vehicles, parts that are there once more,
//! and what is drawn lying down and stands on its tail.

use bhippi_vehicle::{Spec, Vehicle, make_at, read};

/// A small body with an engine pod on each side; `more` goes into the file.
fn drawn(more: &str) -> Spec {
    let text = format!(
        r#"{{"format": "bhippi-vehicle", "version": 1, "name": "Try", "category": "space",
  "masters": {{"body": {{"kind": "loft", "n": 9, "ovals": [[2, 1.5, 0.3, 0.3, 0.3], [0, 1.5, 0.5, 0.5, 0.5], [-2, 1.5, 0.4, 0.4, 0.4]]}}}},
  "air": [{{"i": "hull", "n": "f", "on": "body", "rings": [1.9, 0, -1.9], "lines": [4], "q": 0.25}}],
  "nodes": [{{"n": "pod", "local": true, "at": [1.5, 1.5, 0], "both": true, "rot": [0, 0, 90],
    "masters": {{"body": {{"kind": "loft", "n": 9, "ovals": [[1, 0, 0.2, 0.2, 0.2], [0, 0, 0.3, 0.3, 0.3], [-1, 0, 0.2, 0.2, 0.2]]}}}},
    "air": [{{"i": "hull", "n": "p", "on": "body", "rings": [0.9, 0, -0.9], "lines": [4], "q": 0.2}}],
    "parts": [{{"t": "spot", "at": [0, 0.33, 0], "dir": [0, 1, 0], "r": 0.05, "f": "spot"}}],
    "nodes": [{{"n": "arm", "local": true, "at": [0, 0.3, 0], "parts": [{{"t": "box", "at": [0, 0.5, 0], "size": [0.1, 1, 0.1], "r": 0.01}}],
      "move": {{"kind": "turn", "axis": [1, 0, 0], "range": [0, 60], "name": "Arm"}}}},
     {{"n": "rod", "local": true, "at": [0, 0.3, 0.4], "parts": [{{"t": "box", "at": [0, 0.1, 0], "size": [0.05, 0.2, 0.05], "r": 0.01}}],
      "aim": {{"node": "arm", "at": [0, 0.6, 0]}}}}]}}{more}
  }}"#
    );
    read(&text).unwrap()
}

fn made(spec: &Spec) -> Vehicle {
    make_at(spec, 256).unwrap()
}

/// Where a node stands on the whole, and the box its points fill there.
fn place(v: &Vehicle, name: &str) -> ([f32; 3], [[f32; 3]; 2]) {
    let nodes = &v.scene.nodes;
    let mut at = [0.0f32; 3];
    let first = nodes.iter().position(|n| n.name == name).unwrap_or_else(|| {
        panic!("no node {name} among {:?}", nodes.iter().map(|n| &n.name).collect::<Vec<_>>())
    });
    let mut k = Some(first);
    while let Some(i) = k {
        (0..3).for_each(|c| at[c] += nodes[i].translation[c]);
        k = nodes[i].parent;
    }
    let mut ends = [[f32::MAX; 3], [f32::MIN; 3]];
    for p in nodes[first].meshes.iter().flat_map(|m| &m.positions) {
        for c in 0..3 {
            ends[0][c] = ends[0][c].min(p[c] + at[c]);
            ends[1][c] = ends[1][c].max(p[c] + at[c]);
        }
    }
    (at, ends)
}

fn near(a: [f32; 3], b: [f32; 3]) {
    assert!((0..3).all(|c| (a[c] - b[c]).abs() < 0.011), "{a:?} is not {b:?}");
}

#[test]
fn a_node_has_a_hull_and_moving_parts_of_its_own_on_both_sides() {
    let v = made(&drawn("]"));
    assert_eq!(v.facts.quad_share, 1.0);
    // Turned by a quarter its top looks to the other side, away from +x.
    let (at, ends) = place(&v, "pod_l");
    near(at, [1.5, 1.5, 0.0]);
    // Its lamp stands out there.
    assert!(ends[0][0] < 1.2 && ends[0][0] > 1.1 && ends[1][0] < 1.82, "{ends:?}");
    let (at, arm) = place(&v, "pod_arm_l");
    near(at, [1.2, 1.5, 0.0]);
    near(arm[0], [0.2, 1.45, -0.05]);
    // The other side is its mirror image, and turns the other way round.
    let (at, arm) = place(&v, "pod_arm_r");
    near(at, [-1.2, 1.5, 0.0]);
    near(arm[1], [-0.2, 1.55, 0.05]);
    let axis = |name: &str| {
        v.scene.nodes.iter().find(|n| n.name == name).unwrap().motion.as_ref().unwrap().axis
    };
    near(axis("pod_arm_l"), [0.0, 1.0, 0.0]);
    near(axis("pod_arm_r"), [0.0, -1.0, 0.0]);
    let of = |name: &str| {
        let n = v.scene.nodes.iter().find(|n| n.name == name).unwrap();
        v.scene.nodes[n.parent.unwrap()].name.clone()
    };
    assert_eq!((of("pod_arm_l"), of("pod_arm_r")), ("pod_l".to_string(), "pod_r".to_string()));
    // What points at another part points at the one on its own side.
    let aim = |name: &str| {
        let n = v.scene.nodes.iter().find(|n| n.name == name).unwrap();
        let a = n.aim.as_ref().unwrap();
        (v.scene.nodes[a.node].name.clone(), a.at)
    };
    let (to, at) = aim("pod_rod_r");
    assert_eq!(to, "pod_arm_r");
    near(at, [0.6, 0.0, 0.0]);
    // Its lamp is there on both, turned with it.
    let mut lamps: Vec<_> = v.facts.lights.iter().map(|l| (l.p[0][0], l.dir)).collect();
    lamps.sort_by(|a, b| a.0.total_cmp(&b.0));
    // One for the lamp, one for its beam.
    assert_eq!(lamps.len(), 4);
    lamps.dedup();
    assert_eq!(lamps.len(), 2, "{lamps:?}");
    near(lamps[0].1, [1.0, 0.0, 0.0]);
    near(lamps[1].1, [-1.0, 0.0, 0.0]);
}

#[test]
fn the_same_node_once_more_lies_on_the_same_place_in_the_pictures() {
    let more =
        r#", {"n": "third", "local": true, "at": [0, 3, 0], "rot": [0, 0, 180], "like": "pod_l"}]"#;
    let v = made(&drawn(more));
    let (at, _) = place(&v, "third");
    near(at, [0.0, 3.0, 0.0]);
    // The arm that points at the body on the left one hangs down here.
    let (at, arm) = place(&v, "third_arm");
    near(at, [0.0, 2.7, 0.0]);
    near(arm[0], [-0.05, 1.7, -0.05]);
    let rod = v.scene.nodes.iter().find(|n| n.name == "third_rod").unwrap();
    assert_eq!(v.scene.nodes[rod.aim.as_ref().unwrap().node].name, "third_arm");
    let uvs = |name: &str| {
        let n = v.scene.nodes.iter().find(|n| n.name == name).unwrap();
        n.meshes.iter().map(|m| m.uvs.clone()).collect::<Vec<_>>()
    };
    assert_eq!(uvs("third"), uvs("pod_l"));
    assert_eq!(v.facts.lights.len(), 6);
    near(v.facts.lights[5].dir, [0.0, -1.0, 0.0]);
}

#[test]
fn what_is_drawn_lying_down_stands_on_its_tail() {
    let more = r#"], "upright": true, "views": [{"n": "Seat", "at": [0.1, 1.7, 0.5], "to": [0.1, 1.7, 1.5]}]"#;
    let v = made(&drawn(more));
    let [_, high, long] = v.facts.size_m;
    assert!(high > 3.7 && long < 3.4, "{:?}", v.facts.size_m);
    // What was ahead is up, what was up looks ahead.
    let (at, _) = place(&v, "pod_l");
    near(at, [-1.5, 0.0, 1.5]);
    let seat = &v.facts.views[0];
    near(seat.at.map(|c| c as f32), [-0.1, 0.5, 1.7]);
    near(seat.to.map(|c| c as f32), [-0.1, 1.5, 1.7]);
}

#[test]
fn wrong_uses_are_told() {
    let more = r#", {"n": "x", "local": true, "at": [0, 3, 0], "like": "nobody"}]"#;
    let e = make_at(&drawn(more), 256).err().unwrap();
    assert!(e.contains("nobody"), "{e}");
    let more = r#", {"n": "x", "at": [0, 3, 0], "room": [{"t": "box", "at": [0, 0, 0], "size": [1, 1, 1]}]}]"#;
    let e = make_at(&drawn(more), 256).err().unwrap();
    assert!(e.contains("local"), "{e}");
}

#[test]
fn half_a_shell_has_an_edge_and_no_open_side() {
    let v = made(&drawn(
        r#", {"n": "lid", "local": true, "at": [0, 4, 0], "parts": [{"t": "lathe", "at": [0, 0, 0], "rot": [0, 0, 0], "n": 8, "arc": [0, 180], "m": "steel",
        "p": [[0, 1], [1, 1], [2, 0.6], [2, 0.5], [1, 0.9], [0, 0.9], [0, 1]]}]}]"#,
    ));
    assert_eq!(v.facts.quad_share, 1.0);
    // Where it is cut, between its outer and its inner side, a face looks out.
    let lid = v.scene.nodes.iter().find(|n| n.name == "lid").unwrap();
    let cut = |up: f32| {
        lid.meshes
            .iter()
            .flat_map(|m| m.positions.iter().zip(&m.normals))
            .any(|(p, n)| p[2].abs() < 1e-4 && (0.89..1.01).contains(&(p[1] * up)) && n[2] < -0.99)
    };
    assert!(cut(1.0) && cut(-1.0));
    // From up over its own front to down: nothing lies behind the cut.
    let (_, ends) = place(&v, "lid");
    assert!(ends[0][2] > -1e-4 && (ends[1][2] - 1.0).abs() < 1e-3, "{ends:?}");
    assert!((ends[0][1] - 3.0).abs() < 1e-3 && (ends[1][1] - 5.0).abs() < 1e-3, "{ends:?}");
}
