//! Times FBX parsing alone against the full model build.
//!   cargo run -p bhippi-formats --release --example fbx_time -- <file.fbx>
fn main() {
    let path = std::env::args().nth(1).expect("file");
    let bytes = std::fs::read(&path).expect("read");
    let (d, p) = bhippi_formats::fbx::ascii_phases(&bytes);
    println!("decode {:.0} ms, parse {:.0} ms", d.as_secs_f64() * 1e3, p.as_secs_f64() * 1e3);
    let t = std::time::Instant::now();
    let c = bhippi_formats::fbx::counts(&bytes).expect("parse");
    let parse = t.elapsed();
    let t = std::time::Instant::now();
    let m = bhippi_formats::read(std::path::Path::new(&path)).expect("build");
    let full = t.elapsed();
    println!(
        "{c:?}: parse+count {:.0} ms, full read {:.0} ms, {} vertices",
        parse.as_secs_f64() * 1e3,
        full.as_secs_f64() * 1e3,
        m.stats.vertices
    );
}
