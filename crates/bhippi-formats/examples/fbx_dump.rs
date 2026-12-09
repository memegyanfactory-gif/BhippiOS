//! Prints an FBX file's node tree (names and value kinds), for debugging
//! the reader: `cargo run -p bhippi-formats --example fbx_dump -- <file> [depth]`.

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("an .fbx file");
    let depth: usize = args.next().and_then(|d| d.parse().ok()).unwrap_or(3);
    let data = std::fs::read(&path).expect("readable file");
    match bhippi_formats::fbx::dump(&data, depth) {
        Ok(text) => print!("{text}"),
        Err(e) => println!("error: {e}"),
    }
}
