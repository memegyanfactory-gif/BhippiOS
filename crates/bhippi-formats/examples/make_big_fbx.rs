//! Writes a large ASCII FBX 7.4 file (one dense wavy grid) for the viewer's
//! performance checks:
//!   cargo run -p bhippi-formats --release --example make_big_fbx -- <out.fbx> <cells per side>

use std::io::Write as _;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("an output path");
    let n: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(700);
    let mut f = std::io::BufWriter::new(std::fs::File::create(&out).expect("create"));
    let verts = (n + 1) * (n + 1);
    writeln!(f, "; FBX 7.4.0 project file\nFBXHeaderExtension:  {{\n\tFBXVersion: 7400\n}}")
        .unwrap();
    writeln!(
        f,
        "GlobalSettings:  {{\n\tVersion: 1000\n\tProperties70:  {{\n\t\tP: \"UpAxis\", \"int\", \"Integer\", \"\",1\n\t\t\
         P: \"UnitScaleFactor\", \"double\", \"Number\", \"\",100\n\t}}\n}}"
    )
    .unwrap();
    writeln!(f, "Objects:  {{\n\tGeometry: 1000, \"Geometry::Grid\", \"Mesh\" {{").unwrap();
    write!(f, "\t\tVertices: *{} {{\n\t\t\ta: ", verts * 3).unwrap();
    for y in 0..=n {
        for x in 0..=n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let h = ((u * 25.0).sin() * (v * 19.0).cos()) * 0.05;
            let sep = if x == 0 && y == 0 { "" } else { "," };
            write!(f, "{sep}{:.5},{:.5},{:.5}", u - 0.5, h, v - 0.5).unwrap();
        }
    }
    writeln!(f, "\n\t\t}}").unwrap();
    write!(f, "\t\tPolygonVertexIndex: *{} {{\n\t\t\ta: ", n * n * 4).unwrap();
    let mut first = true;
    for y in 0..n {
        for x in 0..n {
            let i = y * (n + 1) + x;
            let (a, b, c, d) = (i, i + 1, i + n + 2, i + n + 1);
            let sep = if first { "" } else { "," };
            first = false;
            write!(f, "{sep}{a},{d},{c},{}", -(b as i64) - 1).unwrap();
        }
    }
    writeln!(f, "\n\t\t}}\n\t}}").unwrap();
    writeln!(f, "\tModel: 2000, \"Model::Grid\", \"Mesh\" {{\n\t\tVersion: 232\n\t}}\n}}").unwrap();
    writeln!(f, "Connections:  {{\n\tC: \"OO\",1000,2000\n\tC: \"OO\",2000,0\n}}").unwrap();
    f.flush().unwrap();
    let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    println!("{out}: {} quads, {:.1} MB", n * n, size as f64 / 1048576.0);
}
