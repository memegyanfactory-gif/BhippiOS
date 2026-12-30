//! `media_guide`: what the tools are for and how to check one's own work, in
//! few words. The same text for every provider. Everything in it is a
//! suggestion; nothing asks for an order or for a tool to be used.
//!
//! Lines that begin with a tool's name and hold its arguments are examples;
//! a test sends every one of them through the tool's own check.

use crate::args::{Args, Kind, Tool, may};
use crate::{Answer, Place, Problem};

pub const TOOL: Tool = Tool {
    name: "media_guide",
    family: "",
    about: "What the picture, drawing, pose, film, cut-out, tracking and sound tools are for, in a few lines each; with a topic, how to work with them and how to check the result. All of it is optional.",
    params: &[may(
        "topic",
        Kind::Word(TOPICS),
        "More about one thing; without it, every tool in a line",
    )],
    run: guide,
};

const TOPICS: &[&str] = &[
    "pictures", "drawing", "poses", "motion", "depth", "fonts", "cut_out", "tracking", "camera",
    "sound",
];

fn guide(args: &Args, _: &Place) -> Result<Answer, Problem> {
    let words = args
        .text("topic")
        .and_then(|t| TEXTS.iter().find(|(n, _)| *n == t))
        .map_or(START, |(_, words)| words);
    Ok(Answer { words: words.trim().into(), ..Answer::default() })
}

const START: &str = r#"
Ready-made tools for pictures, film and sound. All of them are a choice: one, several or none, in any
order; your own way or your own script is as good when it does the job better. They run on this PC and
send nothing out. Call them through more_tools {"name": ..., "arguments": {...}}; with only `name` it
returns the parameters. Places are pixels of the file itself, from its top left corner.

See and check
- picture_look: a picture, or a part of it enlarged, with rulers; gray, black and white, edges, colour
  strength; heat maps of light, sharpness and grain; beside, over or as the difference with a second one.
- picture_measure: colours, lengths, angles, edges along a line, the exact circle, how far a second
  picture is moved or scaled, where a small one lies in a large one.
- motion_look: a film or a row of frames on one numbered sheet; jumps, cuts, held frames, drift, a loop's
  seam; one thing followed; what flickers, as a heat map of the whole clip.
- depth_map: how near each place of a picture or film is; lens blur, haze, layers and small camera moves
  made with it.
- picture_choose: your version against a proposed one, with numbers; yours is kept when it is as good.
Draw
- draw_run: exact circles, curves, words, layers, parts with joints, faces that speak, hair that swings,
  frames or a film with its sound (engine_docs topics drawing and drawing_commands).
- picture_trace: a rough line laid exactly onto the edge it runs along; or how far off a line is.
- pose_guide: a jointed figure in any perspective, frame by frame, as the pose for a picture maker.
- font_find: the font library, about 1,950 free families: found by what they are like, shown writing your
  words, put into the project with their licence.
Cut out and follow
- roto: a thing cut out of a film: one rough outline, followed through the frames, with single hairs.
- motion_track: a point, a flat surface or hundreds of points followed to a part of a pixel; hidden tips,
  handwriting, pictures laid onto what moves.
- camera_track: the camera's path and lens from the film alone; things pinned in the room; steadying;
  files for Blender and Nuke.
Hear
- sound_look: a sound or a film's sound as graphs and numbers: wave, frequencies, loudness, tones, a voice's
  pitch and syllables, faults; many takes on one sheet; words against the mix; a song's beats, bars, chords,
  tune and parts.

What helps with every one of them
1. Look before you say it is done: at the parts, enlarged, not only at the whole.
2. When a place matters, read it off the rulers, do it, then measure how far off it is.
3. After a correction make the same check again. The number has to get better, not only the picture.

Topics with examples: pictures, drawing, poses, motion, depth, fonts, cut_out, tracking, camera, sound.
"#;

const TEXTS: &[(&str, &str)] = &[
    (
        "pictures",
        r#"
# Checking pictures

A whole picture hides faults smaller than a hundredth of it. Look at the parts that people look at:
hands (five fingers, the thumb on the right side), eyes (level, same size), letters and logos, what is held,
where things touch, the rim of the picture. Compare sizes: a person against the door, one thing against the
same thing in the picture before.

A part enlarged, with rulers and lines every 8 pixels:
picture_look {"file": "shot.png", "area": [820, 340, 160, 120], "grid": 8}
Faults that hide in colour: `saturation` shows leftovers of another picture, `contrast` faint marks and
seams, `lines` broken outlines, `thin_lines` hairs, wires and scratches (and in which colour they show
best), `mirror` a face that is not even:
picture_look {"file": "shot.png", "view": "saturation"}
In heat colours: `grain` shows a patch that was pasted, painted over or smoothed, `sharpness` how soft each
place is in pixels, `light` what is lost in black and white:
picture_look {"file": "shot.png", "view": "grain"}
A logo or sign that must be exact: find where it lies, then lay its outline over it. When it is off, put
the true one in at that place and size instead of having it painted again:
picture_measure {"file": "shot.png", "find": "logo.png"}
picture_look {"file": "shot.png", "with": "logo.png", "mode": "outline"}
Is it the same room as before? In heat, with the places that changed most enlarged; and has all of it moved?
picture_look {"file": "shot-2.png", "with": "shot-1.png", "mode": "heat"}
picture_measure {"file": "shot-2.png", "with": "shot-1.png"}
Is a wheel round, and where is its middle?
picture_measure {"file": "bike.png", "circle": [412, 530]}
"#,
    ),
    (
        "drawing",
        r#"
# Drawing that sits where it should

draw_run takes exact numbers; the trouble is knowing them. Read them off the picture, do not guess:
1. picture_look with `area` on the thing: the rulers give its places in the picture's own pixels.
2. A few of these points as a rough line, laid onto the real edge; the answer holds a finished `path`:
picture_trace {"file": "lamp.png", "points": [210, 96, 340, 92, 372, 210, 330, 420, 218, 424, 180, 214]}
3. Is a line you have already drawn on the edge? This says by how many pixels it is off, and where:
picture_trace {"file": "lamp.png", "points": [210, 96, 340, 92, 372, 210, 330, 420, 218, 424, 180, 214], "check": true}
Circles: picture_measure with `circle` gives the exact middle and radius.

A figure that moves: give each arm and leg its own part that hangs on another one and turns about its joint,
then only angles change from frame to frame and nothing comes off. engine_docs topic `drawing` has examples of
this and of a face that speaks, `drawing_commands` every setting.

A face out of your head, seen from the front: the eyes lie half way between crown and chin, in a cartoon a
little lower and larger, one eye's width apart; the nose half way from the brows to the chin; the mouth a third
of the way from there to the chin; ears from brow to nose. The neck is half as wide as the head and shows for a
quarter of its height. Hair stands off the skull; draw it as a few large locks with sharp ends, of unequal
length, that grow from one point. One darker skin colour under the hair and the chin gives depth. Look at one
large frame (`frame`, `area`) and mend it before anything moves.

A mouth that goes with a voice: how far it is open in every frame, then a film with that voice.
sound_look {"file": "voice.wav", "fps": 24}
Its numbers go into draw_run: morph layer=mouth to=mouth_open amounts=[…] step=1. Eyes shut, brows go up and the
head jerks on the loudest syllables, a frame or two before the sound; hair follows by itself with `swing`.
You cannot hear the finished film, but measure it: does the mouth open on every syllable, and when?
motion_look {"files": ["mine.mp4"], "view": "lips", "area": [560, 340, 160, 110]}
"#,
    ),
    (
        "fonts",
        r#"
# A font that fits

The default font makes a game or a title look unfinished; one that fits costs two calls. Say what it is like and
see it write the very words you need, with figures when there are any:
font_find {"words": "bold racing", "show": "318 KM/H  LAP 2/3"}
Words that lead somewhere: racing, futuristic, techno, horror, distressed, medieval, western, stencil, pixel,
comic, playful, brush, handwriting, elegant, vintage, art deco, rounded, condensed, wide, serif, monospace; also
bold, thin, italic, and scripts such as greek, cyrillic, arabic, devanagari, japanese.
Then put it into the project. Its licence comes along: keep the two together.
font_find {"names": ["Orbitron"], "save": "assets/fonts"}

Two families are enough: one with character for titles and large numbers, a plain one for small text. Numbers
that change (speed, time) stand still in a font whose figures are equally wide. Read it at the size it will have
on screen before you decide: thin and ornate fonts vanish below 20 pixels.
"#,
    ),
    (
        "poses",
        r#"
# Poses for picture makers

Picture makers guess poses badly and follow pictures well. pose_guide draws the pose for every frame:
a walk of 24 frames, seen from the front and a little above:
pose_guide {"action": "walk", "frames": 24, "view": "three_quarter", "above": 12, "folder": "walk"}
Own poses at some frames; what lies between is filled in. All joint names: `action` stand, no folder.
pose_guide {"poses": ["frame=1 right_arm=20", "frame=12 right_arm=150 right_elbow=30 lean=10"], "frames": 12}
Into a picture you have, at the right size and in its perspective:
pose_guide {"action": "stand", "behind": "room.png", "stand": [640, 900, 520], "horizon": 410}

Handing it on: the frames are ordinary PNG files, for whatever makes pictures here: ComfyUI, a connected MCP
server, your own image tool. style `openpose` or `depth` is for ControlNet, `mannequin` for makers that
edit pictures by words. Words that work with those: "Replace the mannequin by the character of the second
picture. Keep the place, the size and the angle of every arm and leg exactly, and the ground."
Give the character's sheet each time; ask for one frame at a time.

Then see whether it kept the pose. Your own way of doing it, against ours, the pose as the reference:
picture_choose {"own": ["mine"], "ours": "with_guide", "reference": "walk"}
"#,
    ),
    (
        "motion",
        r#"
# Looking at film

A film is judged by its moments, not by one still. All of it on one sheet, then the place that looks odd:
motion_look {"files": ["clip.mp4"], "frames": 24}
motion_look {"files": ["clip.mp4"], "from": 2.0, "to": 2.8, "area": [500, 120, 260, 260]}
The answer names jumps, cuts, held frames and drift. `motion` shows where anything moves at all: a room
that should stand still is black there. `onion` lays frames over each other for a movement's path:
motion_look {"files": ["clip.mp4"], "view": "motion"}
Does something boil, flicker or change its shape though nothing moves there? All of the clip as one heat
map, the worst places enlarged, and a number that has to get smaller:
motion_look {"files": ["clip.mp4"], "view": "flicker"}
A loop: does the last frame go over into the first? It is measured as `seam`.
Beside the reference, moment by moment:
motion_look {"files": ["mine.mp4"], "with": ["reference.mp4"]}
The same thing over many frames: its size and place should change evenly:
motion_look {"files": ["clip.mp4"], "track": [610, 200, 80, 80]}
Someone speaks or laughs, drawn or filmed: `lips` lays the mouth beside the voice, frame by frame, and says how
many milliseconds it comes before or after each syllable:
motion_look {"files": ["clip.mp4"], "view": "lips", "area": [560, 340, 160, 110]}
If the head moves far, `track` something on the face that keeps its look (the nose): the area goes along with it.
Frames of your own made into a film with FFmpeg: say which colours they are, or HD players show them a little
wrong. Our own tools do it by themselves:
ffmpeg -framerate 24 -i f%04d.png -vf "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709" -c:v libx264 -crf 14 film.mp4
"#,
    ),
    (
        "depth",
        r#"
# How near things are

A map of distances, seen from the picture alone: white is near. It is a very good guess, no measurement;
look whether it is right before you build on it:
depth_map {"files": ["room.png"], "places": [640, 900, 1200, 400], "save": "room-depth.png"}
With two or more known distances, near and far, all others come out in metres:
depth_map {"files": ["room.png"], "known": [640, 900, 1.5, 1200, 400, 6], "places": [900, 500]}
What it is good for:
- one thing sharp, the rest soft, as a lens does it; in a film the focus may go from one place to another:
depth_map {"files": ["shot.png"], "make": "blur", "focus": [820, 340], "out": "shot-lens.png"}
- haze that grows with distance, so that what stands in front comes forward:
depth_map {"files": ["clip.mp4"], "make": "haze", "strength": 60, "out": "clip-haze.mp4"}
- a still picture that moves: `layers` to slide against each other, or a small camera move. 1 to 5 % look
right; beyond that one sees what was never painted:
depth_map {"files": ["shot.png"], "make": "move", "focus": [820, 340], "go": [3, 0, 2], "out": "shot-move.mp4"}
- a map for a picture maker that takes one, such as a depth ControlNet: `save`, for a film a folder.
A map of your own, from Blender or another program, goes in as `depth`. A film has one scale within a shot.
Edges are right to a few pixels. Single hairs, and a cut-out that has to be exact, are work for roto.
"#,
    ),
    (
        "cut_out",
        r#"
# Cutting something out of a film

One rough outline is enough to begin; the line is laid onto the thing and followed.
roto {"list": "hair.roto.txt", "commands": "film clip.mp4\nkey 1: 410,120 520,90 610,150 640,300 560,420 430,400 380,260", "out": "hair"}
Look at the frames it names. Correct where it went wrong, not everywhere:
- the thing turned or something new came in: a second `key` on that frame
- a small part is missing or too much: a stroke, `in 60: x,y x,y` or `out 60: x,y`
roto {"list": "hair.roto.txt", "commands": "key 48: 420,130 530,95 620,160 650,310 565,430 440,410 390,265", "out": "hair"}
Parts that move differently (head, hand, sleeve) get shapes of their own: `shape hand`, then its keys.
Loose hair: `fine 1: x,y x,y ...`, a line along where single hairs stand off.
`go_on` in the answer means there is more to do: the same call again goes on.
Out: mask/0001.png (white is the thing) and cut/0001.png for each frame. The masks also fit `behind=` of
motion_track and camera_track. Judge it over a plain ground, in motion: flicker shows only there.
"#,
    ),
    (
        "tracking",
        r#"
# Following things

Say once where it is, on the frame that shows it best; picture_look with `area` gives the place.
motion_track {"video": "clip.mp4", "things": "point tip 1: 412.5,280", "save": "tip.json"}
Outline after `by` only the stiff thing itself, without the fingers that hold it, with marks on it that
are there once. It may reach beyond the picture: what comes in later is learned. A tip that is hidden is
worked out from the rest, so choose a frame for the outline where the tip can be seen:
motion_track {"video": "pen.mp4", "things": "point tip 1: 412.5,280 by 414,279 432,262 560,70 572,78 446,272\nflat paper 1: 80,60 900,75 880,640 70,610 real=21x29.7cm\ndraw tip on paper", "out": "pen-marks.mp4"}
A picture that has to stick to a sign, behind whoever walks past (the masks come from roto):
motion_track {"video": "street.mp4", "things": "flat sign 1: 300,200 520,190 525,330 305,345\nput logo.png on sign behind=person/mask", "out": "street-logo.mp4"}
Many points, for how a whole thing moves:
motion_track {"video": "clip.mp4", "things": "many dots 1", "save": "dots.csv"}
Read `found_in`, `may_be_off_px` and `careful`, and look at the frames shown: they are the least sure ones.
Where it went wrong, add `key tip 90: x,y`; where it is hidden, `hidden tip 40-52`. Places are those at the
middle of the exposure; what is guessed is marked.
"#,
    ),
    (
        "camera",
        r#"
# The camera of a shot

One shot without a cut, with things that stand still in it:
camera_track {"video": "walk.mp4", "scene": "real 1: 220,610 480,600 = 2.0\npin lamp 1: 640,180", "save": "camera.py"}
`how_sure` says whether it can be trusted and which frames cannot. Look at the boxes laid into the film:
they have to stand still on the ground. When a large thing moves by itself, name it in `leave_out`.
A picture on a wall, seen from every place:
camera_track {"video": "walk.mp4", "scene": "put sign.png 1: 700,120 900,130 895,260 698,250", "out": "with-sign.mp4"}
A shaking film made still, or only calmer:
camera_track {"video": "shaky.mp4", "steady": "smooth", "out": "calm.mp4"}
.py opens in Blender (Scripting, Run), .chan and .gltf in others, .json holds every number.
"#,
    ),
    (
        "sound",
        r#"
# Hearing by graphs and numbers

Long parts show the shape, short ones the faults: look at one to five seconds when something is wrong.
sound_look {"file": "door.wav"}
sound_look {"file": "voice.wav", "view": "frequencies", "hz": [0, 8000], "from": 1.0, "to": 3.5}
`faults` names clicks, gaps, clipping, hum, and sounds that are cut off at their beginning or end.
A sound to be made like another one: see first what that is made of (its tones, how each fades, how fast it
begins), then lay your own beside it:
sound_look {"file": "bell.wav", "view": "made_of"}
sound_look {"file": "mine.wav", "with": "bell.wav"}
A whole scene in rows: does each sound begin on its picture, is anything silent, does a level jump?
sound_look {"file": "scene.mp4", "view": "loudness", "row": 26, "marks": ["cuts", "12.4 the door"]}
Can the words be understood? The voice alone, all of it or one line, against the finished mix; the answer also
says where the line lies. Under 9 dB: make the rest quieter there, not the voice louder:
sound_look {"file": "mix.wav", "voice": "line-3.wav"}
Which take? All of them on one sheet with the same seconds, and for each its syllables (the ha's of a
laugh), their rhythm, pitch and loudness, and whether something is heard before or after:
sound_look {"file": "takes/laugh-*.wav"}
How a voice moves: its usual pitch, and the line it draws. `syllables` says when each one is loudest, begins
and ends. With `fps` also how far a mouth is open in every frame of a film (0 shut, 1 wide), as numbers that
can go into the `morph` of draw_run or any other program:
sound_look {"file": "take-1.wav", "view": "pitch", "fps": 24}
A song: tempo, bars, key, chords, bass, tune and parts, with times to cut on. .json for scripts, .mid for music
programs. When the beats are counted twice too fast or too slow, say so with `bpm`:
sound_look {"file": "song.mp3", "view": "music", "notes": "song.json"}
Usual levels: -14 LUFS for films and music on the web, -23 for television, peaks not over -1 dBFS.
"#,
    ),
];

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{START, TEXTS, TOPICS};
    use crate::args::Args;
    use crate::{Place, TOOLS, call};

    /// Every example, ready to be sent: the tool's name and its arguments.
    fn examples() -> Vec<(&'static str, Value)> {
        let mut out = Vec::new();
        for line in TEXTS.iter().flat_map(|(_, t)| t.lines()) {
            let Some((name, rest)) = line.split_once(" {") else { continue };
            if let Some(tool) = TOOLS.iter().find(|t| t.name == name) {
                let sent = serde_json::from_str(&format!("{{{rest}"))
                    .unwrap_or_else(|e| panic!("{line}: {e}"));
                out.push((tool.name, sent));
            }
        }
        out
    }

    #[test]
    fn every_example_in_the_guide_is_a_call_the_tool_takes() {
        let all = examples();
        assert!(all.len() >= 20, "{} examples", all.len());
        for (name, sent) in &all {
            let tool = TOOLS.iter().find(|t| t.name == *name).unwrap();
            Args::read(tool, sent).unwrap_or_else(|e| panic!("{name} {sent}: {e}"));
        }
        // Each tool that needs arguments is shown at work at least once.
        for t in TOOLS.iter().filter(|t| t.params.iter().any(|p| p.must)) {
            assert!(all.iter().any(|(n, _)| *n == t.name), "{} has no example", t.name);
        }
    }

    #[test]
    fn the_guide_names_every_tool_and_stays_short() {
        for t in TOOLS.iter().filter(|t| t.name != "media_guide") {
            assert!(START.contains(&format!("- {}:", t.name)), "{} is missing", t.name);
        }
        for t in TOPICS {
            assert!(START.contains(t) && TEXTS.iter().any(|(n, _)| n == t), "{t}");
        }
        assert!(START.len() < 3200, "{} characters", START.len());
        assert!(TEXTS.iter().all(|(_, t)| t.len() < 2600), "a topic is too long");
        let place = Place::new(".");
        let words = |v: Value| call("media_guide", &v, &place).unwrap().unwrap().words;
        assert_eq!(words(serde_json::json!({})), START.trim());
        assert!(words(serde_json::json!({ "topic": "poses" })).starts_with("# Poses"));
        assert!(
            call("media_guide", &serde_json::json!({ "topic": "cakes" }), &place).unwrap().is_err()
        );
    }
}
