//! What a quality pass works on and what it tells the agent: the kinds of
//! work, five stages for each, and the messages built from them. Every text
//! here is sent to an agent and costs tokens on each pass, so it stays short
//! (`messages_stay_short`).

use std::ops::Range;

use bhippi_protocol::qp::{self, NOTHING_LEFT, REVIEW_TAG};
use serde::{Deserialize, Serialize};

use super::Run;

/// The kind of work a result is. The agent names it in the first pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Code,
    Ui,
    Picture,
    Object,
    Character,
    Video,
    Sound,
    Text,
    Game,
    Other,
}

/// One stage of quality: its name, and what the agent does in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stage {
    pub name: &'static str,
    pub ask: &'static str,
    /// Real references and ready materials may be looked for here.
    pub sources: bool,
}

const fn stage(name: &'static str, ask: &'static str) -> Stage {
    Stage { name, ask, sources: false }
}

const fn with_sources(name: &'static str, ask: &'static str) -> Stage {
    Stage { name, ask, sources: true }
}

/// Stages each kind has.
pub const STAGES: usize = 5;

impl Kind {
    pub const ALL: [Self; 10] = [
        Self::Code,
        Self::Ui,
        Self::Picture,
        Self::Object,
        Self::Character,
        Self::Video,
        Self::Sound,
        Self::Text,
        Self::Game,
        Self::Other,
    ];

    /// The name the agent is asked to use.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Ui => "ui",
            Self::Picture => "picture",
            Self::Object => "3d object",
            Self::Character => "character",
            Self::Video => "video",
            Self::Sound => "sound",
            Self::Text => "text",
            Self::Game => "game",
            Self::Other => "other",
        }
    }

    /// Reads the kind from the agent's words ("3D character (bust)").
    pub fn read(words: &str) -> Option<Self> {
        let words = words.to_lowercase();
        let has = |any: &[&str]| any.iter().any(|w| words.contains(w));
        // The more exact names first: a "3d character" is no plain object,
        // a "game ui" is a ui.
        let found = if has(&["character", "creature", "portrait", "bust"]) {
            Self::Character
        } else if has(&["3d", "object", "model", "mesh"]) {
            Self::Object
        } else if words.split(|c: char| !c.is_alphanumeric()).any(|w| w == "ui")
            || has(&["interface", "website", "web page", "design"])
        {
            Self::Ui
        } else if has(&["game"]) {
            Self::Game
        } else if has(&["video", "film", "animation", "clip"]) {
            Self::Video
        } else if has(&["sound", "audio", "music", "song", "voice"]) {
            Self::Sound
        } else if has(&["picture", "image", "2d", "drawing", "illustration", "logo", "icon"]) {
            Self::Picture
        } else if has(&["text", "writing", "document", "article", "story"]) {
            Self::Text
        } else if has(&["code", "app", "program", "script", "tool"]) {
            Self::Code
        } else if has(&["other"]) {
            Self::Other
        } else {
            return None;
        };
        Some(found)
    }

    /// The kind by the files a turn made and the words of the request, for
    /// an agent that did not say.
    pub fn guess(request: &str, files: &[String]) -> Self {
        let request = request.to_lowercase();
        let has = |any: &[&str]| any.iter().any(|w| request.contains(w));
        let ends = |any: &[&str]| {
            files.iter().any(|f| {
                let f = f.to_lowercase();
                any.iter().any(|e| f.rsplit('.').next() == Some(*e))
            })
        };
        if ends(&["glb", "gltf", "blend", "obj", "fbx", "stl", "ply", "usdz"]) {
            let person =
                ["character", "face", "head", "person", "human", "woman", "man ", "creature"];
            if has(&person) { Self::Character } else { Self::Object }
        } else if ends(&["mp4", "mov", "webm", "mkv"]) {
            Self::Video
        } else if ends(&["wav", "mp3", "ogg", "flac", "mid"]) {
            Self::Sound
        } else if ends(&["png", "jpg", "jpeg", "webp", "svg", "psd", "kra", "gif"]) {
            Self::Picture
        } else if ends(&["html", "css", "tsx", "jsx", "vue", "svelte", "qml", "xaml"]) {
            Self::Ui
        } else if ends(&["docx", "pdf"]) || (ends(&["md", "txt"]) && files.len() == 1) {
            Self::Text
        } else if !files.is_empty() {
            if has(&["button", "screen", "layout", "window"]) { Self::Ui } else { Self::Code }
        } else {
            Self::Other
        }
    }

    pub const fn stages(self) -> [Stage; STAGES] {
        match self {
            Self::Code => [
                stage(
                    "Works",
                    "Use it as the user would, from start to end, also with wrong, empty and very \
                     large input. Every part of the request has to work for real.",
                ),
                stage(
                    "Solid",
                    "Find what breaks it: edge cases, errors, lost data, races, security. Fix \
                     causes, not symptoms, and test what matters.",
                ),
                stage(
                    "Clear",
                    "Make it the simplest code that does the job: names, structure, no copies, no \
                     dead parts, in the project's own style.",
                ),
                stage(
                    "Fast",
                    "Measure start, response time and memory where the user waits, then fix the \
                     slowest part.",
                ),
                stage(
                    "Finish",
                    "Everything the user meets: messages, empty, loading and error states, \
                     defaults, help, docs. All checks of the project pass.",
                ),
            ],
            Self::Ui => [
                stage(
                    "Flow",
                    "Take screenshots of every screen and state. Is the main thing to do clear in \
                     three seconds? Remove steps, choices and words nobody needs.",
                ),
                stage(
                    "Layout",
                    "Alignment, one spacing scale, grouping, a clear order of importance. Check \
                     narrow, wide and long text.",
                ),
                stage(
                    "Style",
                    "Type, colour, icons and contrast as one system, in light and dark. Nothing \
                     that looks like a template.",
                ),
                stage(
                    "States",
                    "Hover, pressed, focus, loading, empty, error, keyboard; short calm motion \
                     where it helps.",
                ),
                stage(
                    "Finish",
                    "Put it beside the best app of this kind and fix every detail that looks \
                     cheaper: pixels, icon weight, wording.",
                ),
            ],
            Self::Picture => [
                stage(
                    "Composition",
                    "Does it show what was asked at first glance? Focus, silhouette, balance, \
                     empty space, crop.",
                ),
                with_sources(
                    "Form",
                    "Anatomy, perspective, proportions, hands and lettering: check at full size \
                     and correct what is wrong.",
                ),
                stage(
                    "Colour",
                    "One clear light, values that also read in grey, a limited palette, depth \
                     through edges and contrast.",
                ),
                stage(
                    "Detail",
                    "Real detail and texture where the eye goes, calm everywhere else. No mush, \
                     artefacts or cut-off parts.",
                ),
                stage(
                    "Finish",
                    "Right size, format and transparency, sharp at the size it is used. What \
                     still looks weaker than a professional's version?",
                ),
            ],
            Self::Object => [
                with_sources(
                    "Form",
                    "Compare with real references from several sides: silhouette, proportions, \
                     scale, thickness, bevels. Big shapes first; nothing floats, clips or has \
                     razor edges.",
                ),
                stage(
                    "Detail",
                    "Add the smaller shapes that make it real: seams, joints, screws, folds, \
                     wear. Large relief as geometry or displacement, medium as height, fine as \
                     normal maps. No empty flat areas.",
                ),
                with_sources(
                    "Materials",
                    "Give every material area its own maps: colour without painted shadows, \
                     roughness, normal or height, metal where it is metal. Vary the roughness, \
                     put wear and dirt where use would, check seams and sharpness up close.",
                ),
                stage(
                    "Light",
                    "Light it so the form reads: key, fill and rim or a good HDRI, contact \
                     shadows, right exposure. Render several angles and one close-up.",
                ),
                stage(
                    "Finish",
                    "Put a render beside a photo of the real thing from the same angle and fix \
                     what gives it away. Check mesh, UVs and file size, and that it opens where \
                     it will be used.",
                ),
            ],
            Self::Character => [
                with_sources(
                    "Anatomy",
                    "Skull, jaw, eye sockets, nose, lips, ears, neck and hands against real \
                     references, from the front, the side and between. Eyeballs with volume, \
                     lids that wrap them, slight asymmetry.",
                ),
                stage(
                    "Detail",
                    "Folds, lids, lip lines and knuckles as sculpt or displacement; pores and \
                     fine lines as height and normal maps, different for each area and subtle.",
                ),
                with_sources(
                    "Skin",
                    "Texture each area by itself: forehead, around the eyes, nose, cheeks, lips, \
                     ears. Build layers: deep tones, skin tone, patches, spots. Redder where \
                     blood is near the surface, lips and lids shinier, uneven roughness, light \
                     passing through thin parts, no shadows in the colour.",
                ),
                stage(
                    "Eyes and hair",
                    "Wet eyes with a cornea and highlights, lashes and brows, hair in strands or \
                     cards with colour variation, cloth with weave and folds.",
                ),
                stage(
                    "Finish",
                    "Look under soft, hard and back light, and beside a photo of a real person. \
                     Fix whatever reads as plastic, wax or doll. Check that rig and poses still \
                     work.",
                ),
            ],
            Self::Video => [
                stage(
                    "Story",
                    "Does every shot have a purpose, in the right order and length? The first \
                     three seconds must hold. Cut what drags.",
                ),
                with_sources(
                    "Picture",
                    "Look at frames of every shot: framing, continuity, light and colour that \
                     match from shot to shot.",
                ),
                stage(
                    "Motion",
                    "Timing, easing, weight, camera moves. Step through fast parts frame by \
                     frame; no jitter, flicker or morphing.",
                ),
                stage(
                    "Sound",
                    "Clear voice, music under it, effects on the right frame, even levels.",
                ),
                stage(
                    "Finish",
                    "Readable titles, grade, a proper start and end, right length, size and \
                     format. Watch it once from start to end.",
                ),
            ],
            Self::Sound => [
                with_sources(
                    "Idea",
                    "Does it fit the request: mood, style, length, instruments, voice? Is there \
                     something to remember?",
                ),
                stage(
                    "Timing",
                    "Rhythm, phrasing, pauses, entries. Nothing late, rushed or mechanical.",
                ),
                stage(
                    "Tone",
                    "Each part's own sound: noise, clicks, harshness, mud, clipping. Measure, do \
                     not guess.",
                ),
                stage("Mix", "Balance, space, left and right, loudness from start to end."),
                stage(
                    "Finish",
                    "Start, end and loop points, loudness target, format, file names. Listen once \
                     all the way, or check waveform and spectrum.",
                ),
            ],
            Self::Text => [
                with_sources(
                    "Purpose",
                    "Does it answer the request for exactly this reader? Check every fact, name \
                     and number.",
                ),
                stage(
                    "Structure",
                    "The point first, then the order the reader needs. Cut what does not serve it.",
                ),
                stage(
                    "Clarity",
                    "Short sentences, concrete words, examples instead of claims. No filler.",
                ),
                stage("Voice", "The right tone, natural when read aloud, no stock phrases."),
                stage(
                    "Finish",
                    "Spelling, links, layout, length. Read it once from start to end as the \
                     reader.",
                ),
            ],
            Self::Game => [
                stage(
                    "Play",
                    "Play it, or run it without a window and look at frames: goal, challenge, \
                     feedback, a fair fail and restart. Fix what is boring or unclear.",
                ),
                stage(
                    "Feel",
                    "Controls, camera, timing, hit and jump feedback, a sound for every action.",
                ),
                with_sources(
                    "Look",
                    "Models, materials, light, effects and HUD in one style. No grey boxes, no \
                     missing textures.",
                ),
                stage("Content", "Enough variety, a difficulty curve, progress, saving."),
                stage(
                    "Finish",
                    "Menus, pause, settings, frame rate on the target device, no crashes, the \
                     game's own checks pass.",
                ),
            ],
            Self::Other => [
                stage(
                    "Request",
                    "Go through the request word by word. Every part has to be there and right.",
                ),
                with_sources(
                    "Substance",
                    "Go deeper where it is thin: what would an expert expect that is missing?",
                ),
                stage("Craft", "Do the main part again the way a master of this field would."),
                stage(
                    "Detail",
                    "The small things people notice: consistency, precision, names, edges.",
                ),
                stage(
                    "Finish",
                    "Compare with the best example you know and close the last gap. Check that it \
                     works where it will be used.",
                ),
            ],
        }
    }
}

/// The name of the first pass.
pub const BENCHMARK: &str = "Benchmark";
/// The name of the last pass of a long run, which has no stage of its own.
pub const FINAL: &str = "Final check";

/// What pass `pass` of `total` works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    /// Its stages, as places in [`Kind::stages`]; empty: the final check.
    pub stages: Range<usize>,
    /// The stages come round a second time, a level higher.
    pub second_round: bool,
}

/// The stages of a pass after the first. Three passes put the five stages
/// into two, six take one each, twelve go through them twice and end with
/// a final check.
pub fn focus(pass: u32, total: u32) -> Focus {
    let after = (total.max(2) - 1) as usize;
    let at = (pass.max(2) - 2) as usize;
    if after > 2 * STAGES - 1 {
        let round = at / STAGES;
        return match round {
            0 | 1 => Focus { stages: at % STAGES..at % STAGES + 1, second_round: round == 1 },
            _ => Focus { stages: 0..0, second_round: true },
        };
    }
    let at = at.min(after - 1);
    Focus { stages: at * STAGES / after..(at + 1) * STAGES / after, second_round: false }
}

/// The name of pass `pass`, as the chat shows it: "Materials, light and finish".
pub fn name(kind: Kind, pass: u32, total: u32) -> String {
    if pass <= 1 {
        return BENCHMARK.into();
    }
    let names: Vec<&str> =
        kind.stages()[focus(pass, total).stages].iter().map(|s| s.name).collect();
    let mut out = String::new();
    for (i, name) in names.iter().enumerate() {
        let lower = name.to_lowercase();
        match i {
            0 => out.push_str(name),
            i if i + 1 == names.len() => out.push_str(&format!(" and {lower}")),
            _ => out.push_str(&format!(", {lower}")),
        }
    }
    if out.is_empty() { FINAL.into() } else { out }
}

const SOURCES: &str = "If you can search the web, use real references. Take textures, pictures or \
                       sounds only when their licence allows it (CC0 is safest) and name the \
                       source.";

/// The quoted request: one line, at most `max` characters.
fn quote(text: &str, max: usize) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= max {
        return words;
    }
    let cut: String = words.chars().take(max).collect();
    format!("{}…", cut.trim_end())
}

/// Most characters of the request the first pass and a reviewer get, and
/// the later passes.
const REQUEST_FULL: usize = 800;
const REQUEST_SHORT: usize = 400;

/// The next pass's message to the agent. `proof`: the folder for its proof
/// pictures, seen from the chat's folder.
pub fn pass_message(run: &Run, proof: &str) -> String {
    let pass = run.finished + 1;
    if pass == 1 { first(run, proof) } else { later(run, pass, proof) }
}

fn first(run: &Run, proof: &str) -> String {
    let kinds = Kind::ALL.map(Kind::name).join(", ");
    let mut text = format!(
        "{}\nTake the result of this request from working to really good: \"{}\"\n",
        qp::tag(1, run.total, BENCHMARK),
        quote(&run.request, REQUEST_FULL),
    );
    if !run.checks.is_empty() {
        text.push_str("The request grew: bring your benchmark up to date with it.\n");
    }
    text.push_str(&format!(
        "1. Look at the real result now: run it, render it and look at the picture, play it, read \
         it. Do not judge from memory. Keep proof pictures in `{proof}`.\n\
         2. Write the benchmark: 5 to 8 yes/no checks a demanding expert in this field would use \
         for exactly this request, hard enough that a merely working result fails some. Cover \
         what was asked, then form, detail, substance and finish. Each must be provable by \
         looking, running or measuring.\n\
         3. Fix what does not match the request, the biggest gap first. Keep what already works.\n\
         Decide yourself, do not ask. End your reply with:\n\
         **Kind:** one of {kinds}\n\n\
         **Benchmark**\n\
         - [x] check · proof you saw\n\
         - [ ] check · what is missing"
    ));
    text
}

fn later(run: &Run, pass: u32, proof: &str) -> String {
    let kind = run.kind.unwrap_or(Kind::Other);
    let focus = focus(pass, run.total);
    let last = pass >= run.total;
    let stages = &kind.stages()[focus.stages.clone()];
    let mut text = format!(
        "{}\nGoal: \"{}\"\n",
        qp::tag(pass, run.total, &name(kind, pass, run.total)),
        quote(&run.request, REQUEST_SHORT),
    );
    text.push_str(&open_checks(run));
    if !run.findings.is_empty() {
        text.push_str("A fresh reviewer, who did not make it, found:\n");
        for point in &run.findings {
            text.push_str(&format!("- {point}\n"));
        }
    }
    if focus.second_round {
        text.push_str(
            "The easy gains are done: find what still separates it from the best of its kind, and \
             close that gap.\n",
        );
    }
    for stage in stages {
        text.push_str(&format!("{}: {}\n", stage.name, stage.ask));
    }
    if stages.iter().any(|s| s.sources) {
        text.push_str(SOURCES);
        text.push('\n');
    }
    text.push_str(&format!(
        "Look at the real result first and keep a \"before\" in `{proof}`. Then take the weakest \
         points and improve them properly; rework a part that polishing cannot save. Nothing may \
         get worse: check it, and undo what did. Decide yourself, do not ask.\n",
    ));
    if last {
        text.push_str(
            "This is the last pass: look as a stranger who did not make it, finish what is open, \
             and close with a few plain lines for the user: how it was before the passes, what is \
             better now, what is still open.\n",
        );
        if run.reports {
            // The chat that started this one reads these parts (`report.rs`).
            text.push_str(crate::report::instructions());
            text.push('\n');
        }
    } else {
        text.push_str("Show before and after.\n");
    }
    text.push_str(&format!(
        "End with the whole list under \"**Benchmark**\", ticked only with proof from this pass. \
         If you would truly change nothing more, make the last line: {NOTHING_LEFT}"
    ));
    text
}

/// Most characters of open checks a pass gets.
const OPEN_MAX: usize = 700;

/// What the benchmark still lacks, in one line per check.
fn open_checks(run: &Run) -> String {
    if run.checks.is_empty() {
        return "There is no benchmark yet: first write 5 to 8 hard yes/no checks for it.\n".into();
    }
    let open: Vec<&str> = run.checks.iter().filter(|c| !c.met).map(|c| c.text.as_str()).collect();
    if open.is_empty() {
        return "Every check is met: add 2 or 3 harder ones first.\n".into();
    }
    let mut text = String::from("Still open:\n");
    for check in open {
        let line = format!("- {}\n", quote(check, 160));
        if text.len() + line.len() > OPEN_MAX {
            break;
        }
        text.push_str(&line);
    }
    text
}

/// Most files a reviewer is pointed at.
const FILES_MAX: usize = 10;

/// What a fresh reviewer is told: the request, the checks and where the
/// result is; never how or why it was made.
pub fn review_brief(run: &Run, proof: &str) -> String {
    let mut text = format!(
        "{REVIEW_TAG}\nYou did not make this, and you are not told how it was made. Judge only \
         what you see yourself.\nRequest: \"{}\"\n",
        quote(&run.request, REQUEST_FULL)
    );
    if !run.checks.is_empty() {
        text.push_str("It should meet:\n");
        for check in &run.checks {
            text.push_str(&format!("- {}\n", quote(&check.text, 160)));
        }
    }
    if run.files.is_empty() {
        text.push_str("The result is in this folder.");
    } else {
        let files: Vec<String> =
            run.files.iter().rev().take(FILES_MAX).map(|f| format!("`{f}`")).collect();
        text.push_str(&format!("The result is in this folder: {}.", files.join(", ")));
    }
    text.push_str(&format!(
        " Pictures of it may be in `{proof}`.\n\
         Look at the real thing: open the pictures, run or render it, read it. Change no file, \
         ask nothing. Be strict: working is not enough, hold it against the best of its kind. \
         Reply with only this:\n\
         Weakest points:\n\
         1. where · what is weak · what would make it clearly better\n\
         (up to 5, the worst first)\n\
         If nothing is worth changing, reply with one line: {NOTHING_LEFT}"
    ));
    text
}

#[cfg(test)]
mod tests {
    use super::super::Check;
    use super::*;

    fn run(total: u32, finished: u32) -> Run {
        Run {
            total,
            finished,
            request: "Make a realistic wooden chair".into(),
            kind: Some(Kind::Object),
            checks: vec![
                Check { text: "Looks like real wood".into(), met: false },
                Check { text: "Has four legs".into(), met: true },
            ],
            ..Run::default()
        }
    }

    #[test]
    fn every_stage_is_worked_on_in_every_length() {
        for total in qp::PASSES {
            let mut seen = [0; STAGES];
            for pass in 2..=total {
                for s in focus(pass, total).stages {
                    seen[s] += 1;
                }
            }
            let each = if total == 12 { 2 } else { 1 };
            assert_eq!(seen, [each; STAGES], "{total}x");
        }
        assert_eq!(focus(12, 12).stages, 0..0, "the final check");
        assert!(!focus(6, 12).second_round);
        assert!(focus(7, 12).second_round);
    }

    #[test]
    fn passes_are_named_after_their_stages() {
        assert_eq!(name(Kind::Object, 1, 3), "Benchmark");
        assert_eq!(name(Kind::Object, 2, 3), "Form and detail");
        assert_eq!(name(Kind::Object, 3, 3), "Materials, light and finish");
        assert_eq!(name(Kind::Character, 4, 6), "Skin");
        assert_eq!(name(Kind::Character, 5, 6), "Eyes and hair");
        assert_eq!(name(Kind::Ui, 7, 12), "Flow");
        assert_eq!(name(Kind::Ui, 12, 12), "Final check");
    }

    #[test]
    fn the_first_pass_asks_for_the_benchmark() {
        let text = pass_message(&Run { checks: Vec::new(), ..run(3, 0) }, ".bhippi/qp/venus");
        assert!(text.starts_with("[Quality pass 1 of 3 · Benchmark]\n"), "{text}");
        assert!(text.contains("\"Make a realistic wooden chair\""));
        assert!(text.contains("- [x] check"));
        assert!(text.contains(".bhippi/qp/venus"));
        assert!(!text.contains("grew"));
        // New work came in after a benchmark was written.
        assert!(pass_message(&run(3, 0), "p").contains("The request grew"));
    }

    #[test]
    fn later_passes_get_their_stage_and_only_the_open_checks() {
        let text = pass_message(&run(6, 3), "p");
        assert!(text.starts_with("[Quality pass 4 of 6 · Materials]"), "{text}");
        assert!(text.contains("Materials: Give every material area its own maps"));
        assert!(text.contains("- Looks like real wood"));
        assert!(!text.contains("Has four legs"), "met checks cost tokens for nothing");
        assert!(text.contains("CC0"));
        assert!(!text.contains("last pass"));
        assert!(pass_message(&run(6, 5), "p").contains("This is the last pass"));
        let all_met =
            Run { checks: vec![Check { text: "Has four legs".into(), met: true }], ..run(6, 3) };
        assert!(pass_message(&all_met, "p").contains("add 2 or 3 harder ones"));
        let none = Run { checks: Vec::new(), ..run(6, 3) };
        assert!(pass_message(&none, "p").contains("There is no benchmark yet"));
    }

    #[test]
    fn a_fresh_reviewer_gets_no_word_of_the_maker() {
        let run = Run {
            files: vec!["models/chair.glb".into()],
            findings: vec!["The maker's old point".into()],
            ..run(6, 3)
        };
        let text = review_brief(&run, "p");
        assert!(text.starts_with(REVIEW_TAG));
        assert!(text.contains("Make a realistic wooden chair"));
        assert!(text.contains("- Has four legs"));
        assert!(text.contains("`models/chair.glb`"));
        // Which checks the maker calls met is the maker's opinion.
        assert!(!text.contains("[x]") && !text.contains("old point"));
        // And the next pass gets what the reviewer found.
        let run = Run { findings: vec!["Legs · too thin".into()], ..run };
        assert!(pass_message(&run, "p").contains("- Legs · too thin"));
    }

    #[test]
    fn the_kind_is_read_from_the_agents_words() {
        for kind in Kind::ALL {
            assert_eq!(Kind::read(kind.name()), Some(kind));
        }
        assert_eq!(Kind::read("3D character (bust)"), Some(Kind::Character));
        assert_eq!(Kind::read("Game UI"), Some(Kind::Ui));
        assert_eq!(Kind::read("a web app"), Some(Kind::Code));
        assert_eq!(Kind::read("guitar"), None, "\"ui\" inside a word is no ui");
        assert_eq!(Kind::read("music video"), Some(Kind::Video));
    }

    #[test]
    fn an_agent_that_names_no_kind_is_guessed_by_its_files() {
        let files = |f: &[&str]| f.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let guess = |request, f: &[&str]| Kind::guess(request, &files(f));
        assert_eq!(guess("a chair", &["out/chair.glb"]), Kind::Object);
        assert_eq!(guess("a realistic human face", &["face.blend"]), Kind::Character);
        assert_eq!(guess("a page", &["index.html", "app.js"]), Kind::Ui);
        assert_eq!(guess("a logo", &["logo.SVG"]), Kind::Picture);
        assert_eq!(guess("fix the parser", &["src/parse.rs"]), Kind::Code);
        assert_eq!(guess("make the button round", &["src/button.rs"]), Kind::Ui);
        assert_eq!(guess("write a letter", &["letter.md"]), Kind::Text);
        assert_eq!(guess("what is 2 + 2", &[]), Kind::Other);
    }

    /// Bhippi keeps the tokens it adds small (docs/token-audit.md): about
    /// four characters are one token.
    #[test]
    fn messages_stay_short() {
        for kind in Kind::ALL {
            for total in qp::PASSES {
                for finished in 0..total {
                    let run = Run {
                        total,
                        finished,
                        kind: Some(kind),
                        checks: vec![Check { text: "x".into(), met: false }],
                        ..Run::default()
                    };
                    let text = pass_message(&run, ".bhippi/qp/venus");
                    let most = if total == 3 && finished > 0 { 2000 } else { 1500 };
                    assert!(text.chars().count() <= most, "{} {text}", text.chars().count());
                }
            }
        }
        assert!(review_brief(&Run::default(), ".bhippi/qp/venus").chars().count() <= 800);
        // A long request and many checks do not blow a pass up.
        let long = Run {
            request: "word ".repeat(2000),
            checks: vec![Check { text: "check ".repeat(100), met: false }; 30],
            findings: vec!["point".into(); 5],
            ..run(6, 2)
        };
        assert!(pass_message(&long, "p").chars().count() <= 2900);
    }
}
