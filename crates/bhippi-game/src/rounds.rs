//! Visual rounds (QA level 3, engine plan §7.6, G3.24): the picture after a
//! change stands beside the one before it and the reference, the user says
//! "Good now" or "Improve further" and what is missing, and the answer is
//! kept. A round without an answer is not over: the next call asks again.
//!
//! Rounds are in `docs/evidence/<phase>.rounds.json`, their pictures beside
//! it, so they stay true when the game changes.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_engine::world::EngineError;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::picture;

/// What the user is asked.
#[derive(Clone, Debug, PartialEq)]
pub struct RoundAsk {
    pub title: String,
    /// What changed, in the agent's words.
    pub note: String,
    /// Label and picture, left to right: reference, before, after.
    pub pictures: Vec<(String, PathBuf)>,
}

/// What the user said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundAnswer {
    pub good: bool,
    /// The user's own words (may be empty).
    #[serde(default)]
    pub words: String,
}

/// Asks the user of a chat and waits; `None`: no answer yet.
pub type AskRound = Arc<dyn Fn(&str, RoundAsk) -> Option<RoundAnswer> + Send + Sync>;

/// One round as it is kept. Pictures are relative to the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Round {
    pub round: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    pub after: String,
    #[serde(default)]
    pub note: String,
    /// `picture_compare` with the reference, where there is one (0 to 100).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_before: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_after: Option<f32>,
    /// Missing until the user answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<RoundAnswer>,
}

/// Bind approval to the exact versions of both images/meshes, not a filename.
pub(crate) fn asset_key(root: &Path, file: &str, reference: &str) -> Result<String, EngineError> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for name in [file, reference] {
        let path = crate::agent::inside(root, name)?;
        let data = std::fs::read(&path).map_err(|e| failed(&path, e))?;
        hash.update(Sha256::digest(name.as_bytes()));
        hash.update(Sha256::digest(data));
    }
    Ok(format!("asset-{:x}", hash.finalize()))
}

fn owner_score(a: &RoundAnswer) -> Option<u8> {
    let first = a.words.split_whitespace().next()?;
    first.strip_suffix("/100").unwrap_or(first).parse::<u8>().ok().filter(|n| *n <= 100)
}

pub(crate) fn accepted(
    root: &Path,
    item: &bhippi_engine::files::kinds::ContentItem,
) -> Result<(), EngineError> {
    let (Some(file), Some(min)) = (&item.file, item.review_min) else { return Ok(()) };
    let blocked = || {
        EngineError::new(
            "asset_not_accepted",
            file.as_str(),
            format!(
                "Use asset_review. The owner must approve this version and score it at least {min}/100."
            ),
        )
    };
    let reference = item.review_reference.as_deref().ok_or_else(blocked)?;
    let key = asset_key(root, file, reference)?;
    let rounds = read(root, &key);
    let answer = rounds.last().and_then(|r| r.answer.as_ref()).ok_or_else(blocked)?;
    if answer.good && owner_score(answer).is_some_and(|n| n >= min) {
        Ok(())
    } else {
        Err(blocked())
    }
}

pub(crate) fn check_scene(root: &Path, doc: &Value) -> Result<(), EngineError> {
    if !root.join(crate::plan::PLAN_JSON).exists() {
        return Ok(());
    }
    let ledger = crate::plan::Ledger::load(root)?;
    for entity in doc["entities"].as_array().into_iter().flatten() {
        if let Some(model) = entity["components"]["mesh"]["model"].as_str() {
            for item in ledger.plan.content.iter().filter(|i| i.file.as_deref() == Some(model)) {
                accepted(root, item)?;
            }
        }
    }
    Ok(())
}

fn file(root: &Path, phase: &str) -> PathBuf {
    root.join("docs/evidence").join(format!("{phase}.rounds.json"))
}

/// The rounds of a phase, oldest first.
pub fn read(root: &Path, phase: &str) -> Vec<Round> {
    std::fs::read_to_string(file(root, phase))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// What still keeps the gate closed at QA level 3.
pub fn problems(root: &Path, phase: &str) -> Vec<String> {
    let next = match read(root, phase).last() {
        None => "no visual round yet: show the user the picture with game_visual_round".to_string(),
        Some(Round { answer: None, round, .. }) => {
            format!("round {round} has no answer from the user yet: call game_visual_round again")
        }
        Some(Round { answer: Some(a), round, .. }) if !a.good => match a.words.as_str() {
            "" => format!("in round {round} the user asked to improve further"),
            w => format!("in round {round} the user asked to improve: \"{w}\""),
        },
        _ => return Vec::new(),
    };
    vec![next]
}

/// Looks for a picture inside the project or at an absolute path.
fn open(root: &Path, path: &str) -> Result<RgbaImage, EngineError> {
    let at = root.join(path);
    image::open(&at).map(|i| i.to_rgba8()).map_err(|e| {
        EngineError::new("no_picture", path, format!("The picture cannot be opened: {e}."))
            .fix("Give a PNG or JPEG: relative to the project folder, or absolute.")
    })
}

fn failed(at: &Path, e: impl std::fmt::Display) -> EngineError {
    EngineError::new("write_failed", at.display().to_string(), e.to_string())
}

/// What `game_visual_round` was called with.
pub struct Call<'a> {
    pub phase: &'a str,
    /// The new picture; missing: ask again about the open round.
    pub after: Option<&'a str>,
    pub before: Option<&'a str>,
    pub reference: Option<&'a str>,
    pub note: &'a str,
    /// Views side by side in the reference and the picture.
    pub panels: u32,
}

/// One round: pictures kept, scores taken, the user asked, the answer kept.
/// Returns the facts and the sheet.
pub fn run(
    root: &Path,
    chat: &str,
    call: &Call<'_>,
    ask: Option<&AskRound>,
) -> Result<(Value, RgbaImage), EngineError> {
    let Some(ask) = ask else {
        return Err(EngineError::new(
            "nobody_to_ask",
            "",
            "A visual round needs the user, and nobody can be asked here.",
        )
        .fix("Run it from a chat in Bhippi."));
    };
    let mut rounds = read(root, call.phase);
    let open_round = rounds.last().is_some_and(|r| r.answer.is_none());
    if let Some(after) = call.after {
        // A new picture while a round is open takes that round's place.
        if open_round {
            rounds.pop();
        }
        let number = rounds.last().map_or(1, |r| r.round + 1);
        let keep = |name: &str, img: &RgbaImage| -> Result<String, EngineError> {
            let shown = format!("docs/evidence/{}-round-{number}-{name}.png", call.phase);
            let at = root.join(&shown);
            std::fs::create_dir_all(at.parent().expect("a folder")).map_err(|e| failed(&at, e))?;
            img.save(&at).map_err(|e| failed(&at, e))?;
            Ok(shown)
        };
        let last = rounds.last().cloned();
        let after_img = open(root, after)?;
        let before = match (call.before, &last) {
            (Some(b), _) => Some(keep("before", &open(root, b)?)?),
            (None, Some(r)) => Some(r.after.clone()),
            (None, None) => None,
        };
        let reference = match call.reference {
            Some(r) => Some(keep("reference", &open(root, r)?)?),
            None => last.and_then(|r| r.reference),
        };
        let score = |img: &RgbaImage| -> Result<Option<f32>, EngineError> {
            let Some(r) = &reference else { return Ok(None) };
            Ok(Some(picture::compare(&open(root, r)?, img, call.panels).score))
        };
        rounds.push(Round {
            round: number,
            score_before: before.as_ref().map(|b| score(&open(root, b)?)).transpose()?.flatten(),
            score_after: score(&after_img)?,
            after: keep("after", &after_img)?,
            reference,
            before,
            note: call.note.trim().to_string(),
            answer: None,
        });
        write(root, call.phase, &rounds)?;
    } else if !open_round {
        return Err(EngineError::new(
            "no_open_round",
            call.phase,
            "Every round of this phase is answered.",
        )
        .fix("Give `after`: the picture as it is now."));
    }

    let round = rounds.last().cloned().expect("pushed or open");
    let labelled = |name: &str, p: &Option<String>, score: Option<f32>| {
        p.as_ref().map(|p| {
            let label = score.map_or(name.to_string(), |s| format!("{name} \u{b7} {s:.0} of 100"));
            (label, root.join(p))
        })
    };
    let pictures: Vec<(String, PathBuf)> = [
        labelled("Reference", &round.reference, None),
        labelled("Before", &round.before, round.score_before),
        labelled("After", &Some(round.after.clone()), round.score_after),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut sheet: Option<RgbaImage> = None;
    for (_, p) in &pictures {
        let img = open(root, &p.to_string_lossy())?;
        sheet = Some(match sheet {
            Some(s) => picture::side_by_side(&s, &img, 480),
            None => img,
        });
    }
    let sheet = sheet.expect("there is always an after");
    let title = format!("{}: round {}. Good now, or improve further?", call.phase, round.round);
    let answer =
        ask(chat, RoundAsk { title, note: round.note.clone(), pictures: pictures.clone() });

    // Another call may have answered or replaced it while this one waited.
    let mut rounds = read(root, call.phase);
    if let Some(r) = rounds.iter_mut().find(|r| r.round == round.round && r.after == round.after)
        && answer.is_some()
    {
        r.answer = answer.clone();
        write(root, call.phase, &rounds)?;
    }
    let shown: Vec<&str> = pictures.iter().map(|p| p.0.as_str()).collect();
    let next = match &answer {
        None => {
            "The user has not answered yet, so the round is still open. Tell them it waits, then call game_visual_round again with only `phase`."
        }
        Some(a) if a.good => "The user is content: go on to game_phase_complete.",
        Some(_) => "Do what the user asked, take a new picture, and start the next round with it.",
    };
    Ok((
        json!({
            "phase": call.phase,
            "round": round.round,
            "left_to_right": shown,
            "score_before": round.score_before,
            "score_after": round.score_after,
            "answered": answer.is_some(),
            "good": answer.as_ref().map(|a| a.good),
            "user_says": answer.as_ref().map(|a| a.words.clone()),
            "next": next,
        }),
        sheet,
    ))
}

fn write(root: &Path, phase: &str, rounds: &[Round]) -> Result<(), EngineError> {
    let at = file(root, phase);
    let text = serde_json::to_string_pretty(rounds).map_err(|e| failed(&at, e))?;
    std::fs::write(&at, text + "\n").map_err(|e| failed(&at, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dir() -> Dir {
        let d = std::env::temp_dir().join(format!("bhippi-rounds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn figure(c: [u8; 3], width: u32) -> RgbaImage {
        RgbaImage::from_fn(120, 160, |x, y| {
            let inside = x.abs_diff(60) < width / 2 && (20..140).contains(&y);
            let [r, g, b] = if inside { c } else { [240, 240, 240] };
            image::Rgba([r, g, b, 255])
        })
    }

    #[test]
    fn owner_score_requires_a_number_in_range() {
        let score = |words: &str| owner_score(&RoundAnswer { good: true, words: words.into() });
        assert_eq!(score("91/100 good pose"), Some(91));
        assert_eq!(score("yes"), None);
        assert_eq!(score("101"), None);
    }

    /// C21 (G3.36): scene work with an asset the user has not accepted is
    /// refused with the asset named; a yes with a score at or above the
    /// plan's level opens it, for this version of the file only.
    #[test]
    fn an_asset_is_refused_in_scenes_until_the_user_accepts_this_version() {
        let d = std::env::temp_dir().join(format!("bhippi-accept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let d = Dir(d);
        let model = "assets/models/hero.glb";
        std::fs::create_dir_all(d.0.join("assets/models")).unwrap();
        std::fs::write(d.0.join(model), b"first version").unwrap();
        figure([180, 60, 40], 50).save(d.0.join("ref.png")).unwrap();
        figure([180, 60, 40], 46).save(d.0.join("turn.png")).unwrap();
        let plan = serde_json::json!({
            "version": 1, "summary": "A hero.", "size": "S",
            "requirements": [ { "id": "G-R1", "text": "The hero stands in the hall." } ],
            "content": [
                { "name": "hero", "kind": "character", "source": "make", "file": model,
                  "review_reference": "ref.png", "review_min": 80 },
                { "name": "crate", "kind": "prop", "source": "make", "file": "assets/models/crate.glb" }
            ],
            "structure": [], "phases": [], "open_questions": []
        });
        std::fs::write(d.0.join(crate::plan::PLAN_JSON), plan.to_string()).unwrap();
        let scene = |file: &str| {
            serde_json::json!({ "entities": [ { "id": 1, "components": { "mesh": { "model": file } } } ] })
        };
        // An asset the plan does not ask acceptance for is free.
        check_scene(&d.0, &scene("assets/models/crate.glb")).unwrap();
        let refused = check_scene(&d.0, &scene(model)).unwrap_err();
        assert_eq!(refused.code, "asset_not_accepted");
        assert!(refused.location.contains("hero.glb"), "{refused:?}");

        let answer = |good: bool, words: &'static str| {
            let ask: AskRound = Arc::new(move |_, _| Some(RoundAnswer { good, words: words.into() }));
            let key = asset_key(&d.0, model, "ref.png").unwrap();
            let call = Call {
                phase: &key,
                after: Some("turn.png"),
                before: None,
                reference: Some("ref.png"),
                note: "Rate the hero.",
                panels: 1,
            };
            run(&d.0, "chat", &call, Some(&ask)).unwrap();
            check_scene(&d.0, &scene(model))
        };
        // A yes below the level, a score without the yes, a yes without a score.
        assert!(answer(true, "70/100 too thin").is_err());
        assert!(answer(false, "95/100 but redo the hands").is_err());
        assert!(answer(true, "looks fine").is_err());
        answer(true, "85/100 keep it").unwrap();
        // The gate's list for the phase check agrees.
        let ledger = crate::plan::Ledger::load(&d.0).unwrap();
        assert!(accepted(&d.0, &ledger.plan.content[0]).is_ok());
        // A changed file is a new version: accepted no longer.
        std::fs::write(d.0.join(model), b"second version").unwrap();
        assert_eq!(check_scene(&d.0, &scene(model)).unwrap_err().code, "asset_not_accepted");
    }

    /// C22: a round shows before and after beside the reference, asks, keeps
    /// the answer, and is not over without one.
    #[test]
    fn a_round_ends_only_with_the_users_answer() {
        let d = dir();
        figure([180, 60, 40], 50).save(d.0.join("ref.png")).unwrap();
        figure([40, 60, 180], 90).save(d.0.join("one.png")).unwrap();
        figure([175, 62, 44], 52).save(d.0.join("two.png")).unwrap();
        let answers: Arc<Mutex<Vec<Option<RoundAnswer>>>> = Arc::default();
        let asked: Arc<Mutex<Vec<RoundAsk>>> = Arc::default();
        let ask: AskRound = {
            let (answers, asked) = (answers.clone(), asked.clone());
            Arc::new(move |chat, a| {
                assert_eq!(chat, "chat");
                asked.lock().unwrap().push(a);
                answers.lock().unwrap().remove(0)
            })
        };
        let round = |after, reference| {
            let call =
                Call { phase: "P1", after, before: None, reference, note: "Warmer", panels: 1 };
            run(&d.0, "chat", &call, Some(&ask))
        };
        assert!(problems(&d.0, "P1")[0].contains("no visual round"));
        assert_eq!(round(None, None).unwrap_err().code, "no_open_round");

        // No answer: the round stays open and the gate closed.
        answers.lock().unwrap().push(None);
        let (v, _) = round(Some("one.png"), Some("ref.png")).unwrap();
        assert_eq!((v["answered"].clone(), v["round"].clone()), (json!(false), json!(1)));
        assert!(problems(&d.0, "P1")[0].contains("no answer"));

        // Asked again about the same round.
        let improve = RoundAnswer { good: false, words: "slimmer".into() };
        answers.lock().unwrap().push(Some(improve));
        let (v, _) = round(None, None).unwrap();
        assert_eq!((v["round"].clone(), v["user_says"].clone()), (json!(1), json!("slimmer")));
        assert!(problems(&d.0, "P1")[0].contains("slimmer"));

        // The next round compares with the last one, though the file moved on.
        figure([0, 0, 0], 10).save(d.0.join("one.png")).unwrap();
        answers.lock().unwrap().push(Some(RoundAnswer { good: true, words: String::new() }));
        let (v, sheet) = round(Some("two.png"), None).unwrap();
        assert_eq!(v["round"], json!(2));
        assert!(v["score_after"].as_f64() > v["score_before"].as_f64(), "{v}");
        assert!(sheet.width() > 350, "three pictures: {}", sheet.width());
        let last = asked.lock().unwrap().last().cloned().unwrap();
        let labels: Vec<&str> =
            last.pictures.iter().map(|p| p.0.split(' ').next().unwrap()).collect();
        assert_eq!(labels, ["Reference", "Before", "After"]);
        assert!(last.pictures.iter().all(|p| p.1.is_file()));
        assert_eq!(
            open(&d.0, &last.pictures[1].1.to_string_lossy()).unwrap(),
            figure([40, 60, 180], 90)
        );
        assert!(problems(&d.0, "P1").is_empty());
        assert_eq!(read(&d.0, "P1").len(), 2);

        let call =
            Call { phase: "P1", after: None, before: None, reference: None, note: "", panels: 1 };
        assert_eq!(run(&d.0, "chat", &call, None).unwrap_err().code, "nobody_to_ask");
    }
}
