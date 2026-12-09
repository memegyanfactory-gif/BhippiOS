//! Renders a 3D file to a PNG with the viewer's renderer:
//!   cargo run -p bhippi-engine --release --example render_model -- <file> <out.png> [true]
//! The optional third argument shows the file's true material (else matte).

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a 3D file");
    let out = args.next().expect("an output .png");
    let true_material = args.next().is_some_and(|a| a == "true");
    let t = std::time::Instant::now();
    let model = bhippi_formats::read(std::path::Path::new(&file)).expect("readable model");
    let read_ms = t.elapsed().as_secs_f64() * 1000.0;
    let mut viewer = bhippi_engine::Viewer::new().expect("GPU");
    viewer.set_environment(&bhippi_engine::built_in_environment("studio_small_09").expect("hdri"));
    viewer.set_model(&model);
    let bounds = model.bounds().expect("non-empty model");
    let mut view = bhippi_engine::View::framing(bounds, 960, 720);
    view.true_material = true_material;
    let t = std::time::Instant::now();
    let frame = viewer.render(&view).expect("frame");
    let first_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let _ = viewer.render(&view).expect("frame");
    let next_ms = t.elapsed().as_secs_f64() * 1000.0;
    // BGRA to RGBA for the PNG.
    let rgba: Vec<u8> =
        frame.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    image::save_buffer(&out, &rgba, frame.width, frame.height, image::ColorType::Rgba8)
        .expect("png");
    println!(
        "{} on {}: {} triangles, read {read_ms:.0} ms, first frame {first_ms:.0} ms, next {next_ms:.1} ms",
        file,
        viewer.adapter_name(),
        model.stats.triangles
    );
}
