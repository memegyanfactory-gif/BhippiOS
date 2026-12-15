//! What is in a `.blend` file: its data-blocks, or every field of the
//! blocks of one kind and those they own.
//! `cargo run -p bhippi-formats --example blend_dump -- file.blend [OB]`

use bhippi_formats::blend::file::BlendFile;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a .blend file");
    let file = BlendFile::open(std::fs::read(path).expect("readable")).expect("a .blend file");
    println!("version {}, {} blocks", file.version, file.blocks.len());
    let Some(code) = args.next() else {
        for b in file.blocks.iter().filter(|b| b.code[2] == 0) {
            let code = [b.code[0], b.code[1]];
            let name = file.ids(&code).find(|i| i.address() == b.address).map(|i| i.id_name());
            println!("{} {}", String::from_utf8_lossy(&code), name.unwrap_or_default());
        }
        return;
    };
    let code = code.as_bytes();
    for (i, item) in file.ids(&[code[0], code[1]]).enumerate() {
        println!("=== {i} {} {}", item.type_name(), item.id_name());
        for part in file.owned(item) {
            println!("  --- {:x} {} ×{}", part.address(), part.type_name(), part.count());
            for (name, value) in part.fields() {
                println!("    {name}: {}", value.chars().take(160).collect::<String>());
            }
        }
    }
}
