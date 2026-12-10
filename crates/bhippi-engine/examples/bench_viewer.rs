//! The viewer's timings for engine plan §16.3 / acceptance A16: read, the
//! model hand-off from the worker (encode + decode), GPU upload, first
//! frame, then frames while orbiting (each with read-back, as the app does).
//!   cargo run -p bhippi-engine --release --example bench_viewer -- <file> [width height]

use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a 3D file");
    let w: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1280);
    let h: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(800);
    // The early look the import worker sends first for a very big model.
    let t0 = Instant::now();
    // The app starts the renderer while the worker reads.
    let gpu = std::thread::spawn(|| {
        let mut v = bhippi_engine::Viewer::new().expect("GPU");
        v.set_environment(&bhippi_engine::built_in_environment("studio_small_09").expect("light"));
        v
    });
    let parts = bhippi_formats::read_parts(std::path::Path::new(&file)).expect("read");
    if parts.stats.triangles > 1_000_000 || !parts.pending_textures.is_empty() {
        let early =
            if parts.stats.triangles > 1_000_000 { parts.preview(500_000) } else { parts.clone() };
        let bytes = bhippi_formats::wire::encode(&early);
        let early = bhippi_formats::wire::decode(&bytes).expect("decode");
        let mut v = gpu.join().expect("GPU thread");
        v.set_model(&early);
        let view = bhippi_engine::View::framing(early.bounds().expect("geometry"), w, h);
        v.render(&view).expect("frame");
        println!(
            "  early look: {} triangles, on screen after {:.0} ms",
            early.stats.triangles.min(early.meshes.iter().map(|m| m.indices.len() / 3).sum()),
            t0.elapsed().as_secs_f64() * 1e3
        );
    }
    drop(parts);
    let t0 = Instant::now();
    let model = bhippi_formats::read(std::path::Path::new(&file)).expect("read");
    let read = t0.elapsed();
    let t = Instant::now();
    let bytes = bhippi_formats::wire::encode(&model);
    let model = bhippi_formats::wire::decode(&bytes).expect("decode");
    let hand_off = t.elapsed();
    let t = Instant::now();
    let mut viewer = bhippi_engine::Viewer::new().expect("GPU");
    viewer.set_environment(&bhippi_engine::built_in_environment("studio_small_09").expect("light"));
    viewer.set_model(&model);
    let upload = t.elapsed();
    let mut view = bhippi_engine::View::framing(model.bounds().expect("geometry"), w, h);
    let t = Instant::now();
    viewer.render(&view).expect("frame");
    let first = t.elapsed();
    let total_first = t0.elapsed();
    let frames = 240;
    let t = Instant::now();
    for i in 0..frames {
        view.yaw += 0.02;
        view.pitch = 0.3 + (i as f32 * 0.05).sin() * 0.2;
        viewer.render(&view).expect("frame");
    }
    let orbit = t.elapsed();
    let fps = frames as f64 / orbit.as_secs_f64();
    println!(
        "{file}\n  {} triangles, {:.1} MB file, adapter {}\n  read {:.0} ms, hand-off {:.0} ms ({:.1} MB), upload {:.0} ms, first frame {:.0} ms; open to first frame {:.0} ms\n  orbit at {w}x{h}: {fps:.0} fps ({:.2} ms a frame incl. read-back)",
        model.stats.triangles,
        model.stats.file_bytes as f64 / 1048576.0,
        viewer.adapter_name(),
        read.as_secs_f64() * 1e3,
        hand_off.as_secs_f64() * 1e3,
        bytes.len() as f64 / 1048576.0,
        upload.as_secs_f64() * 1e3,
        first.as_secs_f64() * 1e3,
        total_first.as_secs_f64() * 1e3,
        orbit.as_secs_f64() * 1e3 / frames as f64
    );
}
