//! Tries the finished models of the website as the program uses them:
//! `online <id> …` gets the small and the full model of each, opens both and
//! says whether they are the same thing with its hinges in the same places.

use std::path::PathBuf;
use std::time::Instant;

use bhippi_formats::Model;
use bhippi_formats::pose::bone_worlds;
use bhippi_game::pieces::online;

/// Where each moving part turns.
fn hinges(model: &Model) -> Vec<(String, [f32; 3])> {
    let worlds = bone_worlds(model, None, 0.0);
    let at = |node: usize| {
        let [x, y, z, _] = worlds[node][3];
        [x, y, z]
    };
    model.moves.iter().map(|m| (m.name.clone(), at(m.node))).collect()
}

fn open(what: &str, from: Result<PathBuf, String>) -> Result<Model, String> {
    let file = from?;
    let model = bhippi_formats::read(&file).map_err(|e| e.to_string())?;
    let (lo, hi) = model.bounds().ok_or("nothing in it")?;
    let long = file.metadata().map_or(0, |m| m.len()) as f64 / 1e6;
    let size: Vec<String> = (0..3).map(|k| format!("{:.2}", hi[k] - lo[k])).collect();
    println!(
        "  {what}: {long:.2} MB, {} triangles, {} m, {} moving parts, {} warnings",
        model.stats.triangles,
        size.join(" x "),
        model.moves.len(),
        model.warnings.len()
    );
    Ok(model)
}

fn main() -> Result<(), String> {
    let mut wrong = 0;
    for id in std::env::args().skip(1) {
        let begun = Instant::now();
        let small = open("small", online::quick(&id))?;
        println!("{id}: turns after {:.1} s", begun.elapsed().as_secs_f32());
        let begun = Instant::now();
        let full = open("full", online::fetch(&id, &|_, _| {}))?;
        println!("  downloaded and opened in {:.1} s", begun.elapsed().as_secs_f32());
        let (here, there) = (hinges(&small), hinges(&full));
        let near = |a: &[f32; 3], b: &[f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01);
        let same = |(name, at): &(String, [f32; 3])| {
            here.iter().any(|(other, place)| other == name && near(at, place))
        };
        let lost: Vec<_> = there.iter().filter(|h| !same(h)).map(|h| h.0.as_str()).collect();
        println!("  hinges elsewhere: {} {lost:?}", lost.len());
        wrong += lost.len();
    }
    if wrong > 0 { Err(format!("{wrong} parts turn about another place")) } else { Ok(()) }
}
