//! Lists the Start menu's programs and reads a few icons and open windows.
//! Read-only: it launches nothing and sends no input.
//!
//! `cargo run -p bhippi-computer --example start_menu`

fn main() {
    let list = bhippi_computer::shortcuts::list_start_menu();
    println!("{} programs", list.len());
    for s in list.iter().take(12) {
        let icon = bhippi_computer::apps::icon_for(s.launch_path(), 96);
        println!(
            "{:<40} {:<60} icon {}",
            s.name,
            s.launch_path().display(),
            icon.map_or("none".to_string(), |i| format!("{}x{}", i.width, i.height))
        );
    }
    let windows = bhippi_computer::top_windows();
    println!("{} windows", windows.len());
    for w in windows.iter().take(8) {
        println!("  {:?} {:?}", w.title, w.exe);
    }
}
