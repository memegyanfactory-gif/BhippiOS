//! G4.23: seams marked on the mesh itself (`mark_seam`) cut the unwrap's
//! charts, the same as seams given in the options, and survive the mesh's
//! text form.

mod common;

use bhippi_geom::{Command, EdgeId, Mesh};
use bhippi_texture::uv::{self, UnwrapOptions};
use common::*;

#[test]
fn seams_marked_on_the_mesh_cut_the_charts() {
    // A flat 4×4 grid is one chart; mark the middle column line on it.
    let mut mesh = grid(4, 1.0, |_, _| 0.0);
    let seams: Vec<EdgeId> = mesh
        .edges()
        .filter(|&e| {
            let (a, b) = mesh.edge_vertices(e);
            let (pa, pb) = (mesh.position(a).unwrap(), mesh.position(b).unwrap());
            pa[0].abs() < 1e-6 && pb[0].abs() < 1e-6
        })
        .collect();
    assert_eq!(seams.len(), 4);
    assert_eq!(uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap().chart_count, 1);
    let list: Vec<String> = seams.iter().map(|e| e.0.to_string()).collect();
    let line = format!("mark_seam edges=[{}]", list.join(", "));
    Command::parse(&line).unwrap().apply(&mut mesh).unwrap();
    let marked = uv::unwrap(&mesh, &UnwrapOptions::default()).unwrap();
    assert_eq!(marked.chart_count, 2);
    let given = uv::unwrap(&mesh, &UnwrapOptions { seams, ..Default::default() }).unwrap();
    assert_eq!(marked.corners, given.corners, "marked and given seams unwrap the same");
    // Saved and read back, the marks still cut.
    let back = Mesh::from_text(&mesh.to_text()).unwrap();
    assert_eq!(uv::unwrap(&back, &UnwrapOptions::default()).unwrap().chart_count, 2);
}
