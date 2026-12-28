//! Every command, for the mouse and for agents (video plan §6). A list of
//! commands is done as a whole or not at all, and is one step in the history.
//!
//! Each command stands once in [`COMMANDS`], with what it takes. The docs for
//! agents, the messages for a wrong setting and the checks come from there.

mod clips;
mod motion;
mod parts;
mod words;

pub use clips::sound_layer;

use std::collections::HashSet;
use std::sync::Arc;

use bhippi_geom::CommandError;

use crate::args::{Also, Args, Param, Spec, Takes, error, read_lines};
use crate::doc::{
    Clip, DEEPEST, Ease, Facts, Id, Kind, Num, Place, Tie, Track, TrackId, Video, What,
};
use crate::edit::{Ids, word_at};
use crate::find::{Layer, Look, Miss};
use crate::merge::Shift;
use crate::sum::{Here, Sum, Unit};
use crate::table::{self, EffectInfo, Knob, Prop, Say, on};
use crate::time::Rate;

/// What commands ask about the world around the video.
pub trait World {
    /// Where the playhead stands, in pictures of the open timeline.
    fn playhead(&self) -> i64 {
        0
    }
    /// The clips chosen by hand.
    fn selection(&self) -> Vec<Id> {
        Vec::new()
    }
    /// The comp that is open. Commands without `in=` work there.
    fn open(&self) -> Option<Id> {
        None
    }
    /// Looks at a file of the project: how it is written in the video's file,
    /// and what is known about it. The error says why it cannot be used.
    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        Ok((path.to_string(), Facts::default()))
    }
    /// A text file of the project, such as subtitles.
    fn text(&self, path: &str) -> Result<String, String> {
        Err(format!("{path} cannot be read here"))
    }
}

/// Nobody is watching: for tests and for lists that need nothing else.
pub struct NoWorld;
impl World for NoWorld {}

/// What one command did.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub command: &'static str,
    /// The line it was on, from 1.
    pub line: usize,
    /// The comp it worked in.
    pub place: Option<Id>,
    /// The clips it made or changed.
    pub clips: Vec<Id>,
    /// The clips it took away.
    pub gone: Vec<Id>,
    pub count: usize,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Done {
    pub video: Arc<Video>,
    /// Is anything different now?
    pub changed: bool,
    pub said: Vec<Said>,
    /// What the history calls it.
    pub label: String,
    /// The comp that should be open now, when a command says so.
    pub open: Option<Option<Id>>,
    /// The time that was put in or taken out on the way.
    pub shifts: Vec<Shift>,
}

/// What a command gives back. Without a text the clips are described.
#[derive(Debug, Default)]
pub(crate) struct Told {
    pub clips: Vec<Id>,
    pub gone: Vec<Id>,
    pub count: usize,
    pub text: Option<String>,
    /// What the history calls it, when there is a better word than that of
    /// the command: `Opacity` and not `Changed`.
    pub did: Option<&'static str>,
    /// What it is about, when that is no clip: the name of a marker.
    pub name: Option<String>,
}

impl Told {
    fn clips(clips: Vec<Id>) -> Out {
        Ok(Told { count: clips.len(), clips, ..Told::default() })
    }
    fn say(count: usize, text: impl Into<String>) -> Out {
        Ok(Told { count, text: Some(text.into()), ..Told::default() })
    }
    fn both(clips: Vec<Id>, text: impl Into<String>) -> Out {
        Ok(Told { count: clips.len(), clips, text: Some(text.into()), ..Told::default() })
    }
    /// Something that is no clip, by its name.
    fn named(name: impl Into<String>, text: impl Into<String>) -> Out {
        Ok(Told { name: Some(name.into()), ..Told::say(1, text)? })
    }
    fn gone(gone: Vec<Id>, text: impl Into<String>) -> Out {
        Ok(Told { count: gone.len(), gone, text: Some(text.into()), ..Told::default() })
    }
}

pub(crate) type Out = Result<Told, CommandError>;
type Res<T> = Result<T, CommandError>;

/// A command: what it takes, and what it does.
pub struct Command {
    pub spec: Spec,
    run: fn(&mut Work<'_>, &Args) -> Out,
}

const fn p(name: &'static str, takes: Takes, about: &'static str) -> Param {
    Param { name, takes, about }
}

const CLIP: Param = p("clip", Takes::Clips, "Which clips; `selected` for the chosen ones");
const WHERE: Param = p("where", Takes::Where, "Which clips, by a choice");
const AT: Param = p(
    "at",
    Takes::Time,
    "When: a time, start, end, playhead, after:lake, before:lake, with:lake, on:word(\"fire\"), marker:\"Drop\"; add +12f to any",
);

macro_rules! command {
    ($run:path, $name:literal, $group:literal, $did:literal, $also:ident, $about:literal, [$($p:expr),* $(,)?]) => {
        Command {
            spec: Spec { name: $name, group: $group, about: $about, params: &[$($p),*], also: Also::$also, did: $did },
            run: $run,
        }
    };
}

/// All of them, in the order of the docs.
pub static COMMANDS: &[Command] = &[
    command!(
        parts::video_set,
        "video_set",
        "Video",
        "Video",
        Nothing,
        "Name, size, pictures a second, background, loudness of the whole video.",
        [
            p("name", Takes::Text, "Its name"),
            p("size", Takes::Name, "1920x1080, 9:16, phone, square, cinema"),
            p("fps", Takes::Number, "Pictures a second; clips keep their times"),
            p("background", Takes::Name, "A colour, where nothing else is"),
            p("loudness", Takes::Number, "Target in LUFS, such as -14"),
        ]
    ),
    command!(
        parts::frame_to,
        "frame_to",
        "Video",
        "Shape",
        Nothing,
        "Another shape for the video: 9:16, 1:1, 1080x1350. Pictures fill it round their focus point (focus_x, focus_y).",
        [p("shape", Takes::Name, "9:16, 16:9, 1:1, 4:5, 21:9, 19:6, 1080x1350"),]
    ),
    command!(
        parts::source_add,
        "source_add",
        "Sources",
        "Added",
        Nothing,
        "Makes a file known to the video. clip_add does it by itself when it gets a file's path.",
        [
            p("file", Takes::File, "A video, picture or sound of the project"),
            p("scene", Takes::File, "Or a 3D scene"),
            p("drawing", Takes::File, "Or a drawing"),
            p("id", Takes::Name, "Its short name for commands"),
            p("name", Takes::Text, "What people read"),
            p("notes", Takes::Text, "What is in it and which part is good"),
        ]
    ),
    command!(
        parts::source_note,
        "source_note",
        "Sources",
        "Noted",
        Nothing,
        "Writes down what is in a source and which part is good. Search looks there.",
        [
            p("source", Takes::Name, "Which one"),
            p("notes", Takes::Text, "Such as \"Dusk, slow push in. 0:02 to 0:09 is best\""),
            p("name", Takes::Text, "A better name for it"),
        ]
    ),
    command!(
        parts::source_relink,
        "source_relink",
        "Sources",
        "New file",
        Nothing,
        "The same source from another file. All its clips show the new one.",
        [p("source", Takes::Name, "Which one"), p("file", Takes::File, "The new file"),]
    ),
    command!(
        parts::source_remove,
        "source_remove",
        "Sources",
        "Removed",
        Nothing,
        "Forgets a source. One that is in use needs clips=true.",
        [p("source", Takes::Name, "Which one"), p("clips", Takes::Switch, "Its clips go too"),]
    ),
    command!(
        parts::track_add,
        "track_add",
        "Layers",
        "New layer",
        Nothing,
        "One more layer that stays when it is empty. Clips make their own layers when they need them.",
        [
            p("kind", Takes::Layer, "titles, subtitles, overlay, voice, music or effects"),
            p("count", Takes::Count, "How many"),
            p("name", Takes::Text, "Its name"),
        ]
    ),
    command!(
        parts::track_set,
        "track_set",
        "Layers",
        "Layer",
        Nothing,
        "Hides, mutes, locks or names a layer, or all of a kind.",
        [
            p("track", Takes::Layer, "Which one"),
            p("name", Takes::Text, "Its name; it can be used in track= too"),
            p("hidden", Takes::Switch, "Not seen"),
            p("muted", Takes::Switch, "Not heard"),
            p("solo", Takes::Switch, "Only this one is heard"),
            p("locked", Takes::Switch, "Nothing on it can be changed"),
            p("volume", Takes::Number, "For everything on it, 1 as recorded"),
        ]
    ),
    command!(
        parts::track_move,
        "track_move",
        "Layers",
        "Layer moved",
        Nothing,
        "Puts a layer above or below another. Sound stays below the main picture, everything else above it.",
        [
            p("track", Takes::Layer, "Which one"),
            p("above", Takes::Layer, "Above this one"),
            p("below", Takes::Layer, "Or below this one"),
        ]
    ),
    command!(
        parts::track_remove,
        "track_remove",
        "Layers",
        "Layer removed",
        Nothing,
        "Removes a layer with everything on it.",
        [p("track", Takes::Layer, "Which one; without a number all of the kind"),]
    ),
    command!(
        clips::add,
        "clip_add",
        "Clips",
        "Added",
        Settings,
        "Adds one clip or thousands. Nothing is ever covered: what finds no room gets a layer of its own. Several go one after the other, or in a rhythm (every=), or as a wall (grid=). Pictures go after the last picture when at= is left out.",
        [
            p("source", Takes::Name, "A source, a comp or a file; several: lake,canoe,camp"),
            p("text", Takes::Text, "Or a title; several: \"one|two|three\"; {n} is its number"),
            p("code", Takes::File, "Or a clip drawn by code"),
            AT,
            p(
                "length",
                Takes::Time,
                "How long; also to:next, to:end or to:0:20. Left out: as long as its file, 3 s for words, 4 s for stills"
            ),
            p("from", Takes::Time, "Where it starts inside its source"),
            p("track", Takes::Layer, "titles: any free one; \"titles 2\": just that one"),
            p("count", Takes::Count, "How many in all; sources and texts repeat"),
            p("every", Takes::Time, "From one start to the next; without count until the end"),
            p("until", Takes::Time, "All of them end here"),
            p("grid", Takes::Name, "10x6: columns by rows, over the whole picture"),
            p("order", Takes::Name, "rows, center or random: whose turn it is"),
            p("lead", Takes::Time, "Starts this much earlier"),
            p("fade_in", Takes::Time, "Appears softly"),
            p("fade_out", Takes::Time, "Goes softly"),
            p("reverse", Takes::Switch, "Plays backwards"),
            p("over", Takes::Switch, "Cuts away what is there on its layer"),
            p("insert", Takes::Switch, "Pushes everything after it"),
            p("id", Takes::Name, "Its name for later commands"),
        ]
    ),
    command!(
        clips::title_add,
        "title_add",
        "Clips",
        "Title",
        Settings,
        "Adds a title. The same as clip_add text=.",
        [
            p("text", Takes::Text, "The words; \\n starts a new line"),
            AT,
            p("length", Takes::Time, "How long, 3 s when left out"),
            p("track", Takes::Layer, "titles or \"titles 2\""),
            p("fade_in", Takes::Time, "Appears softly"),
            p("fade_out", Takes::Time, "Goes softly"),
            p("id", Takes::Name, "Its name for later commands"),
        ]
    ),
    command!(
        clips::set,
        "clip_set",
        "Clips",
        "Changed",
        Settings,
        "Sets anything on one clip or many: place, size, colour, effects, volume, words. Sums know n, count and was: volume=was*0.5. A list moves: scale=[1, 1.2] from start to end, or scale=[[0, 1], [2s, 1.2, snap]].",
        [
            CLIP,
            WHERE,
            p("text", Takes::Text, "New words for titles and subtitles; {n} is its number"),
            p("fade_in", Takes::Time, "Appears softly"),
            p("fade_out", Takes::Time, "Goes softly"),
        ]
    ),
    command!(
        clips::shift,
        "clip_move",
        "Clips",
        "Moved",
        Nothing,
        "Moves clips to a time, by a time, or to another layer. Linked clips come along. before= and after= change the order of the main pictures, and what lies over a shot goes with it.",
        [
            CLIP,
            WHERE,
            p("to", Takes::Time, "Where the first of them starts; everything at= knows works"),
            p("by", Takes::Time, "Or this much later; -12f is earlier"),
            p("track", Takes::Layer, "Or to this layer"),
            p("before", Takes::Clips, "In front of this shot"),
            p("after", Takes::Clips, "Behind this shot"),
            p("alone", Takes::Switch, "Linked clips stay"),
            p("over", Takes::Switch, "Cuts away what is there"),
        ]
    ),
    command!(
        clips::trim,
        "clip_trim",
        "Clips",
        "Trimmed",
        Nothing,
        "Makes clips shorter or longer at either end. ripple=true moves what follows.",
        [
            CLIP,
            WHERE,
            p("length", Takes::Time, "This long, or to:next, to:end, to:0:20"),
            p("start", Takes::Time, "6f takes 6 pictures off the start, -6f gives them back"),
            p("end", Takes::Time, "-12f takes 12 pictures off the end, 12f gives them back"),
            p("ripple", Takes::Switch, "What follows moves along, on all layers"),
        ]
    ),
    command!(
        clips::split,
        "clip_split",
        "Clips",
        "Split",
        Nothing,
        "Cuts through every clip at a time, or only through some.",
        [p("at", Takes::Time, "When; several: 0:04,0:08"), CLIP, WHERE,]
    ),
    command!(
        clips::slip,
        "clip_slip",
        "Clips",
        "Slipped",
        Nothing,
        "Shows another part of the source; the clip stays where it is.",
        [
            CLIP,
            WHERE,
            p("by", Takes::Time, "1s shows a part one second later"),
            p("from", Takes::Time, "Or the part that starts here in the source"),
        ]
    ),
    command!(
        clips::slide,
        "clip_slide",
        "Clips",
        "Slid",
        Nothing,
        "Moves a clip between its neighbours; they get longer and shorter so that no gap opens.",
        [CLIP, p("by", Takes::Time, "Later; -12f is earlier"),]
    ),
    command!(
        clips::roll,
        "clip_roll",
        "Clips",
        "Cut moved",
        Nothing,
        "Moves the cut between two clips. Everything else stays.",
        [
            p("at", Takes::Time, "The cut near this time"),
            p("between", Takes::List, "Or the cut between these two: [lake, canoe]"),
            p("after", Takes::Clips, "Or the cut after this clip"),
            p("by", Takes::Time, "Later; -12f is earlier"),
            p("to", Takes::Time, "Or to this time"),
        ]
    ),
    command!(
        clips::remove,
        "clip_remove",
        "Clips",
        "Removed",
        Nothing,
        "Removes clips. close=true takes their time out of every layer.",
        [CLIP, WHERE, p("close", Takes::Switch, "Closes the gap"),]
    ),
    command!(
        clips::copy,
        "clip_copy",
        "Clips",
        "Copied",
        Nothing,
        "Copies clips with everything on them.",
        [
            CLIP,
            WHERE,
            p("to", Takes::Time, "Where the first copy starts; left out: right after"),
            p("count", Takes::Count, "How many copies"),
            p("every", Takes::Time, "From one copy to the next"),
            p("track", Takes::Layer, "On this layer"),
        ]
    ),
    command!(
        clips::replace,
        "clip_replace",
        "Clips",
        "Replaced",
        Nothing,
        "Another source in the same place, with the same timing, movement and effects.",
        [
            CLIP,
            WHERE,
            p("source", Takes::Name, "The new source, comp or file"),
            p("from", Takes::Time, "Where it starts inside it"),
        ]
    ),
    command!(
        clips::link,
        "clip_link",
        "Clips",
        "Linked",
        Nothing,
        "Clips that then move together.",
        [CLIP, WHERE]
    ),
    command!(
        clips::unlink,
        "clip_unlink",
        "Clips",
        "Unlinked",
        Nothing,
        "Takes linked clips apart. A picture with sound of its own gets a sound clip.",
        [CLIP, WHERE, p("track", Takes::Layer, "Where its sound goes: voice, music or effects"),]
    ),
    command!(
        clips::freeze,
        "clip_freeze",
        "Clips",
        "Freeze",
        Nothing,
        "Holds one picture still for a while; what follows moves on.",
        [
            CLIP,
            p("at", Takes::Time, "Which moment of the video; left out: the playhead"),
            p("length", Takes::Time, "How long, 1 s when left out"),
        ]
    ),
    command!(
        clips::gap_close,
        "gap_close",
        "Clips",
        "Closed gaps",
        Nothing,
        "Takes empty stretches out. On the main picture every layer moves up with it.",
        [
            p("at", Takes::Time, "The gap at this time; left out: all of them"),
            p("track", Takes::Layer, "On this layer; left out: the main picture"),
        ]
    ),
    command!(
        clips::speed_set,
        "speed_set",
        "Speed",
        "Speed",
        Nothing,
        "Faster or slower. The same part of the source is seen, so the clip gets shorter or longer; keep=true keeps its length instead.",
        [
            CLIP,
            WHERE,
            p("speed", Takes::Number, "2 twice as fast, 0.5 slow motion"),
            p("length", Takes::Time, "Or as fast as it takes to be this long"),
            p("keep", Takes::Switch, "The clip keeps its length"),
            p("ripple", Takes::Switch, "What follows moves along; usual on the main picture"),
        ]
    ),
    command!(
        clips::reverse,
        "clip_reverse",
        "Speed",
        "Reversed",
        Nothing,
        "Plays the same part backwards.",
        [CLIP, WHERE, p("on", Takes::Switch, "false plays it forwards again"),]
    ),
    command!(
        motion::key_set,
        "key_set",
        "Motion",
        "Keyframe",
        Numbers,
        "Sets keyframes: key_set lake at=0:02 scale=1.2 ease=snap. Between two of them the value moves.",
        [
            CLIP,
            WHERE,
            p("at", Takes::Time, "A time of the video, or start, middle, end, 25% of the clip"),
            p(
                "ease",
                Takes::Name,
                "How it gets there: smooth, steady, in, out, strong, snap, spring, hold, or [0.2, 0, 0, 1]"
            ),
        ]
    ),
    command!(
        motion::key_remove,
        "key_remove",
        "Motion",
        "Keyframes removed",
        Nothing,
        "Takes keyframes away. A value without any stands still.",
        [
            CLIP,
            WHERE,
            p("what", Takes::List, "Which values: scale or [x, y]; left out: all"),
            p("at", Takes::Time, "Only those at this time"),
        ]
    ),
    command!(
        motion::motion_add,
        "motion_add",
        "Motion",
        "Movement",
        Numbers,
        "Lets one clip or a thousand move to a place, or along a path given by a sum with t (0 to 1): x=0.3*cos(6*t). It becomes ordinary keyframes.",
        [
            CLIP,
            WHERE,
            p("from", Takes::Time, "Starts moving; left out: when the clip starts"),
            p("to", Takes::Time, "Arrives; left out: when the clip ends"),
            p("ease", Takes::Name, "smooth, steady, in, out, strong, snap, spring"),
            p("delay", Takes::Time, "Each a little later: 0.05*n"),
            p("step", Takes::Time, "How far apart keyframes on a path are, 6f"),
        ]
    ),
    command!(
        motion::effect_add,
        "effect_add",
        "Effects",
        "Effect",
        Knobs,
        "Puts an effect on clips. Simple ones also go with clip_set glow=0.4. video_docs `effects` lists them.",
        [CLIP, WHERE, p("kind", Takes::Name, "glow, blur, spot, wave, green_screen, …"),]
    ),
    command!(
        motion::effect_set,
        "effect_set",
        "Effects",
        "Effect",
        Knobs,
        "Changes an effect a clip has, switches it off or on, or gives a number keyframes with at=.",
        [
            CLIP,
            WHERE,
            p("kind", Takes::Name, "Which effect"),
            p("off", Takes::Switch, "Keeps it without using it"),
            p("at", Takes::Time, "Sets the numbers as keyframes at this time"),
            p("ease", Takes::Name, "How they get there"),
            p("to", Takes::Count, "Its place in the order, 1 is first"),
        ]
    ),
    command!(
        motion::effect_remove,
        "effect_remove",
        "Effects",
        "Effect removed",
        Nothing,
        "Takes effects off clips.",
        [CLIP, WHERE, p("kind", Takes::Name, "Which one; left out: all"),]
    ),
    command!(
        motion::layer_add,
        "layer_add",
        "Effects",
        "Effect layer",
        Settings,
        "A layer of its own that changes everything under it: a look, light, an effect.",
        [
            p(
                "look",
                Takes::Name,
                "ember, moonlit, faded, mono, teal, clear, or an effect: vignette"
            ),
            p("at", Takes::Time, "When; left out: from the start"),
            p("length", Takes::Time, "How long; left out: to the end"),
            p("track", Takes::Layer, "\"overlay 2\"; left out: a free one"),
            p("fade_in", Takes::Time, "Appears softly"),
            p("fade_out", Takes::Time, "Goes softly"),
            p("id", Takes::Name, "Its name for later commands"),
        ]
    ),
    command!(
        parts::transition_add,
        "transition_add",
        "Transitions",
        "Transition",
        Nothing,
        "From one clip to the next. Without at=, between= and after= every cut of the main picture gets one.",
        [
            p(
                "kind",
                Takes::Name,
                "dissolve, dip, push, slide, wipe, zoom, iris, glitch, burn, whip"
            ),
            p("at", Takes::Time, "The cut near this time"),
            p("between", Takes::List, "The cut between these two: [lake, canoe]"),
            p("after", Takes::Clips, "The cut after this clip"),
            p("length", Takes::Time, "How long, 0.6 s when left out"),
            p("track", Takes::Layer, "On this layer; left out: the main picture"),
        ]
    ),
    command!(
        parts::transition_set,
        "transition_set",
        "Transitions",
        "Transition",
        Nothing,
        "Changes transitions that are there.",
        [
            p("at", Takes::Time, "The one near this time; left out with between= and after=: all"),
            p("between", Takes::List, "The one between these two"),
            p("after", Takes::Clips, "The one after this clip"),
            p("kind", Takes::Name, "Another kind"),
            p("length", Takes::Time, "Another length"),
            p("track", Takes::Layer, "On this layer"),
        ]
    ),
    command!(
        parts::transition_remove,
        "transition_remove",
        "Transitions",
        "Transitions removed",
        Nothing,
        "Takes transitions away.",
        [
            p("at", Takes::Time, "The one near this time; left out with between= and after=: all"),
            p("between", Takes::List, "The one between these two"),
            p("after", Takes::Clips, "The one after this clip"),
            p("track", Takes::Layer, "On this layer"),
        ]
    ),
    command!(
        parts::comp_make,
        "comp_make",
        "Comps",
        "New comp",
        Nothing,
        "Puts clips into a comp: one clip on the timeline with everything inside. tidy=true finds what belongs together. Without clips it makes an empty one.",
        [
            p("name", Takes::Text, "Its name"),
            CLIP,
            WHERE,
            p("at", Takes::Time, "Where an empty one goes"),
            p("tidy", Takes::Switch, "Finds crowded places by itself"),
        ]
    ),
    command!(
        parts::comp_unpack,
        "comp_unpack",
        "Comps",
        "Taken apart",
        Nothing,
        "What is in a comp lies on the timeline again.",
        [CLIP, WHERE]
    ),
    command!(
        parts::comp_own,
        "comp_own",
        "Comps",
        "A comp of its own",
        Nothing,
        "One use of a comp gets a copy; changes there no longer show elsewhere.",
        [CLIP, WHERE]
    ),
    command!(
        parts::comp_rename,
        "comp_rename",
        "Comps",
        "Renamed",
        Nothing,
        "Another name for a comp.",
        [p("name", Takes::Comp, "Which one"), p("to", Takes::Text, "Its new name"),]
    ),
    command!(
        parts::comp_remove,
        "comp_remove",
        "Comps",
        "Comp removed",
        Nothing,
        "Removes a comp and every clip that shows it.",
        [p("name", Takes::Comp, "Which one"),]
    ),
    command!(
        parts::comp_open,
        "comp_open",
        "Comps",
        "Opened",
        Nothing,
        "Shows what is inside. Commands after it work there.",
        [p("name", Takes::Comp, "Which one, or main"),]
    ),
    command!(
        parts::comp_close,
        "comp_close",
        "Comps",
        "Closed",
        Nothing,
        "Back to the main video.",
        []
    ),
    command!(
        words::subtitle_add,
        "subtitle_add",
        "Subtitles",
        "Subtitle",
        Nothing,
        "One line of subtitles.",
        [
            p("text", Takes::Text, "What is said"),
            AT,
            p("length", Takes::Time, "How long; left out: as long as it takes to read"),
            p("track", Takes::Layer, "\"subtitles 2\" for another language"),
            p("id", Takes::Name, "Its name for later commands"),
        ]
    ),
    command!(
        words::from_text,
        "subtitles_from_text",
        "Subtitles",
        "Subtitles",
        Nothing,
        "Makes lines from a script. They follow the voice clips when there are some, else they are spread by their length.",
        [
            p("text", Takes::Text, "The whole script; a new line starts a new subtitle"),
            p("at", Takes::Time, "Starts here"),
            p("until", Takes::Time, "Ends here"),
            p("track", Takes::Layer, "\"subtitles 2\" for another language"),
        ]
    ),
    command!(
        words::import,
        "subtitles_import",
        "Subtitles",
        "Subtitles",
        Nothing,
        "Reads an .srt or .vtt file.",
        [
            p("file", Takes::File, "The file"),
            p("text", Takes::Text, "Or its text"),
            p("track", Takes::Layer, "\"subtitles 2\" for another language"),
            p("at", Takes::Time, "Moves all of them by this"),
        ]
    ),
    command!(
        words::style,
        "subtitles_style",
        "Subtitles",
        "Subtitle style",
        Nothing,
        "The style of all subtitles.",
        [
            p(
                "style",
                Takes::Name,
                "clean, plate, word (the spoken word lights up), big (for phones)"
            ),
            p("at", Takes::Number, "Where they stand: 0 top to 1 bottom, or usual"),
        ]
    ),
    command!(
        words::split,
        "subtitle_split",
        "Subtitles",
        "Split",
        Nothing,
        "One line becomes two.",
        [CLIP, p("before", Takes::Text, "The word the second one starts with"),]
    ),
    command!(
        words::merge,
        "subtitle_merge",
        "Subtitles",
        "Joined",
        Nothing,
        "Lines that follow one another become one.",
        [CLIP, WHERE]
    ),
    command!(
        words::cut,
        "words_cut",
        "By words",
        "Cut out",
        Nothing,
        "Cuts spoken words out of picture, voice and subtitles; everything after moves up. It needs words with times (from speech).",
        [
            p("words", Takes::Text, "What was said; several: \"um|you know\""),
            p("nth", Takes::Count, "Only this one of several; left out: all"),
        ]
    ),
    command!(
        parts::sound_duck,
        "sound_duck",
        "Sound",
        "Music under voice",
        Nothing,
        "The music goes down while somebody speaks.",
        [
            p("track", Takes::Layer, "What goes down: music"),
            p("by", Takes::Number, "How far, in dB: -9; 0 switches it off"),
        ]
    ),
    command!(
        parts::marker_add,
        "marker_add",
        "Markers",
        "Marker",
        Nothing,
        "A named moment. Clips can hang on it with at=marker:\"…\".",
        [AT, p("name", Takes::Text, "What is there"), p("colour", Takes::Name, "A colour"),]
    ),
    command!(
        parts::marker_set,
        "marker_set",
        "Markers",
        "Marker",
        Nothing,
        "Moves or renames a marker.",
        [
            p("marker", Takes::Name, "Its name"),
            p("at", Takes::Time, "When"),
            p("name", Takes::Text, "A new name"),
            p("colour", Takes::Name, "A colour"),
        ]
    ),
    command!(
        parts::marker_remove,
        "marker_remove",
        "Markers",
        "Markers removed",
        Nothing,
        "Removes a marker, or all of them.",
        [p("marker", Takes::Name, "Its name, or all"),]
    ),
    command!(
        parts::note_add,
        "note_add",
        "Notes",
        "Note",
        Nothing,
        "A remark on the picture that stays with its clip.",
        [
            p("say", Takes::Text, "What to change"),
            p("clip", Takes::Clips, "Which clip; left out: the main picture there"),
            p("at", Takes::Time, "When; left out: the playhead"),
            p("box", Takes::List, "Where: [x, y, width, height], parts of the picture from 0 to 1"),
            p(
                "marks",
                Takes::List,
                "Several drawn at once: [{box: [x, y, width, height]}, {arrow: [x, y, tip x, tip y]}, {pen: [x, y, x, y, …]}, {words: \"softer\", at: [x, y]}], each with ink=\"#ff5d5d\" if you like",
            ),
            p("by", Takes::Text, "Who says it"),
        ]
    ),
    command!(
        parts::note_done,
        "note_done",
        "Notes",
        "Note done",
        Nothing,
        "Ticks a note off.",
        [
            p("note", Takes::Name, "Its ID, or all"),
            p("done", Takes::Switch, "false opens it again"),
            p(
                "answer",
                Takes::Text,
                "What was done about it, in a few words. It stands on the note"
            ),
        ]
    ),
    command!(
        parts::note_remove,
        "note_remove",
        "Notes",
        "Notes removed",
        Nothing,
        "Removes a note, or all that are done.",
        [p("note", Takes::Name, "Its ID, all, or done"),]
    ),
];

/// Does a list of commands. Either all of it happens or nothing.
pub fn run(v: &Arc<Video>, world: &dyn World, text: &str) -> Result<Done, CommandError> {
    let lines = read_lines(text)?;
    if lines.is_empty() {
        return Err(error(
            "empty",
            "the list",
            "There is no command in this.",
            "Such as: clip_add source=lake at=0:04 length=3s",
        ));
    }
    let home = world.open().filter(|k| v.comp(k).is_some());
    let mut w = Work {
        v: (**v).clone(),
        ids: Ids { next: v.next },
        world,
        here: None,
        home,
        open: None,
        notes: Vec::new(),
        shifts: Vec::new(),
    };
    let mut said: Vec<Said> = Vec::with_capacity(lines.len());
    let (mut did, mut name) = (None, None);
    for line in lines {
        let a = Args::check(line, COMMANDS.iter().map(|c| &c.spec))?;
        w.here = w.place_for(&a)?;
        let before = w.v.clone();
        let Some(c) = COMMANDS.iter().find(|c| c.spec.name == a.spec.name) else { continue };
        let told = (c.run)(&mut w, &a)?;
        w.finish(&before);
        if w.v.comps.len() > DEEPEST && w.v.depth() > DEEPEST {
            let message = format!("Comps would lie in one another more than {DEEPEST} deep.");
            return Err(a.wrong("too_deep", "", message, "comp_unpack takes one of them apart."));
        }
        let mut text = match told.text {
            Some(t) => t,
            None => w.describe(a.spec.did, &told.clips),
        };
        for n in w.notes.drain(..) {
            text.push_str(". ");
            text.push_str(&n);
        }
        // Several commands are more than one thing.
        did = told.did.filter(|_| said.is_empty());
        name = told.name.filter(|_| said.is_empty());
        said.push(Said {
            command: a.spec.name,
            line: a.line.number,
            place: w.here.clone(),
            clips: told.clips,
            gone: told.gone,
            count: told.count,
            text,
        });
    }
    w.v.next = w.ids.next;
    let changed = !w.v.same(v);
    let label = label(&said, did, name.as_deref(), &w.v, v);
    let video = if changed { Arc::new(w.v) } else { Arc::clone(v) };
    Ok(Done { video, changed, said, label, open: w.open, shifts: w.shifts })
}

/// "Added: 3 clips and 5 more". `own`: a better word for the only command, and
/// `name`: what that is about.
fn label(
    said: &[Said],
    own: Option<&str>,
    name: Option<&str>,
    v: &Video,
    before: &Video,
) -> String {
    let Some(first) = said.iter().find(|s| !s.command.starts_with("comp_open")).or(said.first())
    else {
        return String::new();
    };
    let did = COMMANDS
        .iter()
        .find(|c| c.spec.name == first.command)
        .map_or(first.command, |c| c.spec.did);
    let did = own.unwrap_or(did);
    let (which, v) = if first.clips.is_empty() { (&first.gone, before) } else { (&first.clips, v) };
    let mut out = match (&which[..], name) {
        (_, Some(name)) if !name.trim().is_empty() => format!("{did}: {}", short(name)),
        ([], _) => did.to_string(),
        ([one], _) => match v.clip(one) {
            Some((_, c)) => format!("{did}: {}", short(&v.label(c))),
            None => format!("{did}: {one}"),
        },
        (many, _) => format!("{did}: {} clips", many.len()),
    };
    match said.len() {
        0 | 1 => {}
        2 => out.push_str(" and one more"),
        n => out.push_str(&format!(" and {} more", n - 1)),
    }
    out
}

/// The first words of a name, for a list of steps.
fn short(name: &str) -> String {
    const MOST: usize = 28;
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((at, next)) = name.char_indices().nth(MOST) else { return name };
    let cut = &name[..at];
    // Not in the middle of a word, unless there is only one.
    let word = cut.rfind(' ').filter(|i| next != ' ' && *i > at / 2);
    let cut = word.map_or(cut, |i| &cut[..i]);
    format!("{}\u{2026}", cut.trim_end_matches([' ', ',', '.', ';', ':', '-']))
}

// ----- what all commands share -----

pub(crate) struct Work<'a> {
    pub v: Video,
    pub ids: Ids,
    pub world: &'a dyn World,
    /// The comp this command works in.
    pub here: Option<Id>,
    /// The one it works in when it does not say.
    pub home: Option<Id>,
    pub open: Option<Option<Id>>,
    /// What else has to be said about this command.
    pub notes: Vec<String>,
    pub shifts: Vec<Shift>,
}

/// The timeline of a comp, or the main one.
pub(crate) fn place_of<'b>(v: &'b mut Video, here: Option<&Id>) -> &'b mut Place {
    match here.and_then(|k| v.comps.iter().position(|c| c.id == *k)) {
        Some(i) => &mut Arc::make_mut(&mut v.comps[i]).place,
        None => &mut v.main,
    }
}

impl Args {
    pub(crate) fn miss(&self, key: &str, m: Miss) -> CommandError {
        let mut e = self.wrong("not_found", key, m.message, "");
        e.fix = if m.near.is_empty() {
            "video_read shows what is there.".into()
        } else {
            format!("{key}={}", m.near[0])
        };
        e.did_you_mean = m.near;
        e
    }

    fn bad(&self, key: &str, message: impl Into<String>) -> CommandError {
        let fix =
            self.spec.params.iter().find(|p| p.name == key).map_or_else(String::new, |p| {
                format!("{key}: {} ({})", p.about, p.takes.written())
            });
        self.wrong("bad_value", key, message, fix)
    }

    /// One of a list, such as `ease=snap`.
    fn named(&self, key: &str, list: &'static [table::Named]) -> Res<Option<&'static str>> {
        let Some(t) = self.text(key) else { return Ok(None) };
        named(self, key, &t, list).map(Some)
    }
}

fn named(a: &Args, key: &str, t: &str, list: &'static [table::Named]) -> Res<&'static str> {
    if let Some(n) = table::by_name(list, t) {
        return Ok(n.id);
    }
    let ids = list.iter().map(|n| n.id);
    let mut e = a.wrong(
        "bad_value",
        key,
        format!("There is no {key} `{t}`."),
        format!("There are: {}.", ids.clone().collect::<Vec<_>>().join(", ")),
    );
    e.did_you_mean = crate::args::near(t, ids);
    Err(e)
}

impl<'a> Work<'a> {
    pub fn look(&self) -> Look<'_> {
        Look { video: &self.v, place: self.place() }
    }

    pub fn place(&self) -> &Place {
        self.v.place(self.here.as_deref()).unwrap_or(&self.v.main)
    }

    pub fn place_mut(&mut self) -> &mut Place {
        place_of(&mut self.v, self.here.as_ref())
    }

    fn place_for(&self, a: &Args) -> Res<Option<Id>> {
        match a.text("in") {
            None => Ok(self.home.clone()),
            Some(t) => crate::find::place(&self.v, &t).map_err(|m| a.miss("in", m)),
        }
    }

    /// After a command: transitions, ties, empty layers, lengths of comps.
    fn finish(&mut self, before: &Video) {
        let rate = self.v.rate;
        match self.stay_inside(before) {
            0 => {}
            1 => self.note("One clip got shorter, because its source ends there"),
            n => self.note(format!("{n} clips got shorter, because their sources end there")),
        }
        if !self.v.main.untouched(&before.main) {
            self.v.main.settle(Some(&before.main), rate);
        }
        for c in &mut self.v.comps {
            let old = before.comp(&c.id);
            if old.is_none_or(|o| !Arc::ptr_eq(o, c)) {
                Arc::make_mut(c).place.settle(old.map(|o| &o.place), rate);
            }
        }
        if !self.v.comps.is_empty() {
            crate::comps::follow_lengths(&mut self.v, before);
        }
        if self.home.as_ref().is_some_and(|k| self.v.comp(k).is_none()) {
            self.home = None;
            self.open = Some(None);
        }
        if self.here.as_ref().is_some_and(|k| self.v.comp(k).is_none()) {
            self.here = None;
        }
    }

    /// Whatever a command did, no clip shows more than its source has. Gives
    /// back how many had to get shorter.
    fn stay_inside(&mut self, before: &Video) -> usize {
        let mut long: Vec<(Option<Id>, TrackId, usize, f64)> = Vec::new();
        for (k, p) in self.v.places() {
            let old = before.place(k.map(|k| &**k));
            if old.is_some_and(|o| o.untouched(p)) {
                continue;
            }
            for t in &p.tracks {
                let was = old.and_then(|o| o.track(t.id));
                if was.is_some_and(|w| Arc::ptr_eq(w, t)) {
                    continue;
                }
                let was = was.map_or(&[][..], |w| &w.clips[..]);
                for (i, c) in t.clips.iter().enumerate() {
                    // Only what it shows counts, not where it is.
                    let part = |c: &Clip| (c.length, c.from);
                    let same = was.get(i).is_some_and(|w| {
                        Arc::ptr_eq(w, c)
                            || (w.what == c.what
                                && part(w) == part(c)
                                && w.num(Prop::Speed) == c.num(Prop::Speed))
                    });
                    if same || c.source().is_none() {
                        continue;
                    }
                    if let Some(all) = self.v.frames_of(c)
                        && c.from + c.travel(c.length as f64) > all + 1.0
                    {
                        long.push((k.cloned(), t.id, i, all));
                    }
                }
            }
        }
        for (k, t, i, all) in &long {
            if let Some(t) = place_of(&mut self.v, k.as_ref()).track_mut(*t) {
                Arc::make_mut(&mut t.clips[*i]).fit(*all);
            }
        }
        long.len()
    }

    /// Makes room in every layer: what comes after `at` moves back.
    pub fn time_in(&mut self, at: i64, by: i64, skip: &HashSet<Id>) {
        self.shifts.push(Shift { place: self.here.clone(), at, by });
        self.place_mut().insert_time(at, by, skip);
    }

    /// Takes a stretch out of every layer: what comes after it moves up.
    pub fn time_out(&mut self, from: i64, to: i64, skip: &HashSet<Id>) {
        let rate = self.v.rate;
        self.shifts.push(Shift { place: self.here.clone(), at: from, by: from - to });
        self.place_mut().remove_time(from, to, skip, rate);
    }

    /// Other pictures a second for the whole video.
    pub fn retime(&mut self, new: Rate) -> usize {
        let k = new.per_second() / self.v.rate.per_second();
        for s in &mut self.shifts {
            s.at = (s.at as f64 * k).round() as i64;
            s.by = (s.by as f64 * k).round() as i64;
        }
        self.v.retime(new)
    }

    pub fn note(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.notes.contains(&text) && self.notes.len() < 6 {
            self.notes.push(text);
        }
    }

    // --- times and numbers ---

    pub fn secs(&self, frames: i64) -> String {
        let s = (self.v.rate.seconds(frames) * 100.0).round() / 100.0;
        format!("{} s", crate::json::number(s))
    }

    pub fn sum(&self, a: &Args, key: &str, unit: Unit) -> Res<Option<Sum>> {
        let Some(t) = a.text(key) else { return Ok(None) };
        Sum::read(&t, unit).map(Some).map_err(|e| a.bad(key, e))
    }

    pub fn answer(&self, a: &Args, key: &str, s: &Sum, here: &Here<'_>) -> Res<f64> {
        let v = s.at(here);
        if v.is_finite() { Ok(v) } else { Err(a.bad(key, "This sum has no answer.")) }
    }

    /// A time or a sum of times, in pictures; not rounded.
    pub fn span(&self, a: &Args, key: &str) -> Res<Option<f64>> {
        match self.sum(a, key, Unit::Time(self.v.rate))? {
            None => Ok(None),
            Some(s) => {
                Ok(Some(self.answer(a, key, &s, &Here::default())? * self.v.rate.per_second()))
            }
        }
    }

    pub fn frames(&self, a: &Args, key: &str) -> Res<Option<i64>> {
        Ok(self.span(a, key)?.map(|v| (v + 1e-6).round() as i64))
    }

    /// A moment on the timeline: a time, a word such as `end`, or what it is
    /// tied to. `length` is that of the clip that goes there, for `before:`.
    pub fn moment(&self, a: &Args, key: &str, text: &str, length: i64) -> Res<(i64, Option<Tie>)> {
        let t = text.trim();
        let low = t.to_lowercase();
        // `end-2s`, `playhead+12f`
        for (word, at) in
            [("start", 0), ("end", self.place().end()), ("playhead", self.world.playhead())]
        {
            if let Some(rest) = low.strip_prefix(word) {
                return Ok((at + self.offset(a, key, rest)?, None));
            }
        }
        for form in ["after:", "before:", "with:", "marker:", "on:marker:", "on:word("] {
            let Some(rest) = low.strip_prefix(form) else { continue };
            let rest = &t[t.len() - rest.len()..];
            let tie = match form {
                "on:word(" => {
                    let Some((inner, after)) = rest.split_once(')') else {
                        return Err(a.bad(key, "Write on:word(\"fire\")."));
                    };
                    let mut parts = crate::args::split_commas(inner).into_iter();
                    let word = parts.next().unwrap_or_default().trim_matches('"').to_string();
                    let nth: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
                    let (clip, nth) =
                        self.said(&word, nth).ok_or_else(|| self.not_said(a, key, &word))?;
                    Tie::Word { clip, word: word.into(), nth, by: self.offset(a, key, after)? }
                }
                "marker:" | "on:marker:" => {
                    let (id, by) =
                        self.name_and_offset(a, key, rest, |n| self.marker(a, key, n))?;
                    Tie::Marker { marker: id, by }
                }
                _ => {
                    let (id, by) = self.name_and_offset(a, key, rest, |n| {
                        self.look().clip(n).map_err(|m| a.miss(key, m))
                    })?;
                    match form {
                        "after:" => Tie::After { clip: id, by },
                        "with:" => Tie::With { clip: id, by },
                        _ => Tie::With { clip: id, by: by - length },
                    }
                }
            };
            let at = self.place().tied_to(&tie, self.v.rate).unwrap_or(0);
            return Ok((at, Some(tie)));
        }
        let s = Sum::read(t, Unit::Time(self.v.rate)).map_err(|e| match self.look().clip(t) {
            // Whoever names a clip means the time at which it is.
            Ok(id) => {
                let message = format!("`{t}` is a clip and not a time.");
                let did_you_mean = vec![format!("with:{id}"), format!("after:{id}")];
                CommandError { did_you_mean, ..a.bad(key, message) }
            }
            Err(_) => a.bad(key, e),
        })?;
        let v = self.answer(a, key, &s, &Here::default())?;
        Ok((self.v.rate.frames(v + 1e-9), None))
    }

    /// `+12f` or `-1s` behind a word.
    fn offset(&self, a: &Args, key: &str, text: &str) -> Res<i64> {
        let t = text.trim();
        if t.is_empty() {
            return Ok(0);
        }
        if !t.starts_with(['+', '-']) {
            return Err(a.bad(key, format!("`{t}` is not clear. Add a time with + or -.")));
        }
        let s = Sum::read(t, Unit::Time(self.v.rate)).map_err(|e| a.bad(key, e))?;
        Ok(self.v.rate.frames(self.answer(a, key, &s, &Here::default())?))
    }

    /// `lake`, `"Dusk camp"`, `lake-1+12f`: a name that may itself hold a `-`.
    fn name_and_offset(
        &self,
        a: &Args,
        key: &str,
        text: &str,
        find: impl Fn(&str) -> Res<Id>,
    ) -> Res<(Id, i64)> {
        let t = text.trim();
        if let Some(q) = t.strip_prefix('"') {
            let (name, rest) = q.split_once('"').unwrap_or((q, ""));
            return Ok((find(name)?, self.offset(a, key, rest)?));
        }
        let first = match find(t) {
            Ok(id) => return Ok((id, 0)),
            Err(e) => e,
        };
        for (i, _) in t.match_indices(['+', '-']).collect::<Vec<_>>().into_iter().rev() {
            if i > 0
                && let Ok(by) = self.offset(a, key, &t[i..])
                && let Ok(id) = find(&t[..i])
            {
                return Ok((id, by));
            }
        }
        Err(first)
    }

    fn marker(&self, a: &Args, key: &str, name: &str) -> Res<Id> {
        let l = &self.place().markers;
        if let Some(m) = l.iter().find(|m| &*m.id == name || m.name.eq_ignore_ascii_case(name)) {
            return Ok(Arc::clone(&m.id));
        }
        let near = crate::args::near(name, l.iter().map(|m| m.name.as_str()));
        let mut m = Miss { message: format!("There is no marker \"{name}\""), near };
        if m.near.is_empty() && !l.is_empty() {
            let all: Vec<&str> = l.iter().take(8).map(|m| m.name.as_str()).collect();
            m.message.push_str(&format!(". There are: {}", all.join(", ")));
        }
        Err(a.miss(key, m))
    }

    /// Where a word is said for the `nth` time: in which clip, and which time
    /// that is in there.
    fn said(&self, word: &str, nth: usize) -> Option<(Id, u32)> {
        let place = self.place();
        let mut left = nth.max(1);
        for kind in [Kind::Voice, Kind::Subtitles, Kind::Picture] {
            for (_, c) in place.of_kind(kind) {
                if c.words.is_empty() {
                    continue;
                }
                let mut n = 1;
                while let Some(at) = word_at(c, word, n) {
                    if at >= 0.0 && self.v.rate.frames(at) < c.length {
                        left -= 1;
                        if left == 0 {
                            return Some((Arc::clone(&c.id), n));
                        }
                    }
                    n += 1;
                }
            }
            if left < nth.max(1) {
                return None;
            }
        }
        None
    }

    fn not_said(&self, a: &Args, key: &str, word: &str) -> CommandError {
        let any = self.place().clips().any(|(_, c)| !c.words.is_empty());
        a.wrong(
            "not_found",
            key,
            if any {
                format!("Nobody says \"{word}\".")
            } else {
                "No clip has words with times yet.".to_string()
            },
            if any {
                "video_read track=subtitles shows what is said."
            } else {
                "Subtitles from speech bring them."
            },
        )
    }

    // --- which clips ---

    /// The clips a command is about, in time order for `where=`.
    pub fn chosen(&mut self, a: &Args) -> Res<Vec<Id>> {
        let ids = self.chosen_any(a)?;
        let locked = |t: &Arc<Track>| t.head.locked;
        if !self.place().tracks.iter().any(locked) {
            return Ok(ids);
        }
        let held: std::collections::HashSet<Id> = self
            .place()
            .tracks
            .iter()
            .filter(|t| locked(t))
            .flat_map(|t| t.clips.iter().map(|c| Arc::clone(&c.id)))
            .collect();
        let free: Vec<Id> = ids.iter().filter(|i| !held.contains(*i)).cloned().collect();
        if free.is_empty() {
            return Err(a.wrong(
                "locked",
                "clip",
                if ids.len() == 1 {
                    format!("{} is on a locked layer.", ids[0])
                } else {
                    "All of these are on locked layers.".into()
                },
                "Unlock it first: track_set track=… locked=false",
            ));
        }
        if free.len() < ids.len() {
            self.note(format!("{} on locked layers stayed as they were", ids.len() - free.len()));
        }
        Ok(free)
    }

    fn chosen_any(&self, a: &Args) -> Res<Vec<Id>> {
        if a.has("clip") && a.has("where") {
            return Err(a.wrong("bad_value", "where", "Either clip= or where=, not both.", ""));
        }
        if let Some(q) = a.text("where") {
            let l = self.look().pick(&q).map_err(|m| a.miss("where", m))?;
            if l.is_empty() {
                return Err(a.wrong(
                    "not_found",
                    "where",
                    format!("No clip fits \"{q}\"."),
                    "video_read shows what is there.",
                ));
            }
            return Ok(l);
        }
        let Some(names) = a.list("clip") else {
            return Err(a.wrong(
                "missing",
                "clip",
                "Say which clips.",
                "clip=lake-1, clip=[lake-1, canoe-2] or where=\"track=picture\"",
            ));
        };
        if names.len() == 1 && matches!(names[0].as_str(), "selected" | "selection") {
            let here = self.place();
            let l: Vec<Id> =
                self.world.selection().into_iter().filter(|i| here.find(i).is_some()).collect();
            if l.is_empty() {
                return Err(a.wrong(
                    "not_found",
                    "clip",
                    "No clip is selected.",
                    "Name it, or use where=",
                ));
            }
            return Ok(l);
        }
        self.look().clips(&names).map_err(|m| a.miss("clip", m))
    }

    pub fn layer(&self, a: &Args, key: &str) -> Res<Option<Layer>> {
        let Some(t) = a.text(key) else { return Ok(None) };
        let l = self.look().layer(&t).map_err(|m| a.miss(key, m))?;
        Ok(Some(l))
    }

    /// A layer that has to be there already.
    pub fn old_layer(&self, a: &Args, key: &str) -> Res<Option<Layer>> {
        let Some(t) = a.text(key) else { return Ok(None) };
        self.look().old_layer(&t).map(Some).map_err(|m| a.miss(key, m))
    }

    /// Makes sure that a layer named with its number is there; the next
    /// number may be made.
    pub fn need(&mut self, a: &Args, key: &str, l: Layer) -> Res<()> {
        let Some(id) = l.one else { return Ok(()) };
        if self.place_mut().need_track(id) {
            return Ok(());
        }
        let top = TrackId { kind: l.kind, no: self.place().top(l.kind) };
        Err(a.wrong(
            "not_found",
            key,
            format!("There is no layer \"{id}\". The highest one is \"{top}\"."),
            "",
        ))
    }

    /// A source or a comp by name, or a file, which becomes a source.
    pub fn source(&mut self, a: &Args, key: &str, name: &str) -> Res<What> {
        if let Ok(id) = crate::find::source(&self.v, name) {
            return Ok(What::Source(id));
        }
        if let Ok(id) = crate::find::comp(&self.v, name) {
            if let Some(here) = &self.here
                && self.v.holds(&id, here)
            {
                return Err(a.wrong(
                    "inside_itself",
                    key,
                    format!("\"{name}\" cannot be put inside itself."),
                    "",
                ));
            }
            return Ok(What::Comp(id));
        }
        // Something with an ending is a file.
        let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let ending =
            file.rsplit_once('.').is_some_and(|(a, b)| !a.is_empty() && (2..=5).contains(&b.len()));
        if ending {
            let id = parts::add_file(self, a, key, name, None)?;
            return Ok(What::Source(id));
        }
        let m = match crate::find::source(&self.v, name) {
            Err(mut m) => {
                let comps = self.v.comps.iter().map(|c| c.name.as_str());
                m.near.extend(crate::args::near(name, comps));
                if m.near.is_empty() && !self.v.sources.is_empty() {
                    let all: Vec<&str> = self.v.sources.iter().take(10).map(|s| &*s.id).collect();
                    m.message.push_str(&format!(". There are: {}", all.join(", ")));
                } else if m.near.is_empty() {
                    m.message.push_str(". A file can be named by its path");
                }
                m
            }
            Ok(_) => Miss { message: String::new(), near: Vec::new() },
        };
        Err(a.miss(key, m))
    }

    /// A free ID for a new clip: the wished one, or one from a word.
    pub fn new_id(&mut self, a: &Args, wish: Option<&str>, word: &str) -> Res<Id> {
        let Some(w) = wish else { return Ok(self.ids.make(word)) };
        let good = !w.is_empty()
            && w.len() <= 60
            && w.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if !good {
            return Err(a.bad("id", "An ID has letters, numbers, - and _ only."));
        }
        if self.v.clip(w).is_some() {
            return Err(a.wrong(
                "taken",
                "id",
                format!("There is a clip \"{w}\" already."),
                "Take another name, or leave id= out.",
            ));
        }
        self.ids.seen(w);
        Ok(w.into())
    }

    /// "Added lake-1 (picture, 0:00 to 0:04.5)".
    pub fn describe(&self, did: &str, clips: &[Id]) -> String {
        let place = self.place();
        let one = |id: &Id| match place.find(id) {
            Some((t, i)) => {
                let c = &place.tracks[t].clips[i];
                let r = self.v.rate;
                format!("{id} ({}, {} to {})", place.tracks[t].id, r.short(c.at), r.short(c.end()))
            }
            None => id.to_string(),
        };
        match clips {
            [] => did.to_string(),
            l if l.len() <= 6 => {
                format!("{did}: {}", l.iter().map(one).collect::<Vec<_>>().join(", "))
            }
            [a, .., z] => format!("{did}: {} clips, from {} to {}", clips.len(), one(a), one(z)),
            [a] => format!("{did}: {}", one(a)),
        }
    }

    /// How many more pictures of the timeline a clip could show before its
    /// start (`head`) or after its end. None: as many as wanted.
    pub fn spare(&self, c: &Clip, head: bool) -> Option<i64> {
        let all = self.v.frames_of(c);
        let edge = if head { 0.0 } else { c.length as f64 };
        let speed = c.value(Prop::Speed, edge);
        if speed <= 0.0 || !matches!(c.what, What::Source(_) | What::Comp(_)) {
            return None;
        }
        if head != c.reverse {
            // Towards the beginning of the source. A still has none.
            all?;
            return Some((c.from / speed + 1e-6).floor() as i64);
        }
        let left = all? - c.from - c.travel(c.length as f64);
        Some((left / speed + 1e-6).floor().max(0.0) as i64)
    }
}

/// Settings of a clip as they were written: read once, then worked out for
/// every clip.
pub(crate) struct Settings {
    list: Vec<(String, Set)>,
    rate: Rate,
}

enum Set {
    Num(Prop, Sum),
    Say(Say, String),
    Effect(&'static EffectInfo, Knob, Option<Sum>),
    /// Keyframes: `scale=[1, 1.2]`.
    Keys(motion::Target, motion::KeyList),
}

impl Settings {
    /// Everything that is not a setting of the command itself, apart from `skip`.
    pub fn read(w: &Work<'_>, a: &Args, skip: &[&str]) -> Res<Self> {
        let mut list = Vec::new();
        for (k, v) in a.rest().filter(|(k, _)| !skip.contains(k)) {
            let t = v.text();
            let moves = match motion::Target::read(k) {
                Some(m) => {
                    motion::KeyList::read(a, k, m, v, w.v.rate, Ease::default())?.map(|l| (m, l))
                }
                None => None,
            };
            let set = if let Some((m, l)) = moves {
                if matches!(m, motion::Target::Prop(Prop::Speed)) {
                    return Err(a.wrong(
                        "bad_value",
                        k,
                        "Speed that changes needs a clip that is there.",
                        "key_set lake speed=[[0, 1], [2s, 0.3]]",
                    ));
                }
                Set::Keys(m, l)
            } else if let Some(p) = Prop::read(k) {
                let s = Sum::read(&t, Unit::Plain).map_err(|e| a.bad(k, e))?;
                let i = p.info();
                if s.still() {
                    let v = w.answer(a, k, &s, &Here::default())?;
                    if !s.builds_on() && !(i.min..=i.max).contains(&v) {
                        return Err(a.wrong(
                            "out_of_range",
                            k,
                            format!("{k} goes from {} to {}.", i.min, i.max),
                            format!("{k}: {}", i.about),
                        ));
                    }
                }
                Set::Num(p, s)
            } else if let Some(s) = Say::read(k) {
                let list = s.info().one_of;
                let t = if !list.is_empty() {
                    named(a, k, &t, list)?.to_string()
                } else if matches!(s, Say::Colour | Say::Accent) {
                    table::colour(&t).ok_or_else(|| {
                        a.wrong(
                            "bad_value",
                            k,
                            format!("`{t}` is not a colour."),
                            "Such as #ffcc00 or gold.",
                        )
                    })?
                } else {
                    t
                };
                Set::Say(s, t)
            } else if let Some(e) = table::effect(k) {
                let knob = e.knobs[0];
                if matches!(t.to_lowercase().as_str(), "off" | "none" | "false" | "no") {
                    Set::Effect(e, knob, None)
                } else {
                    let s = Sum::read(&t, Unit::Plain).map_err(|e| a.bad(k, e))?;
                    if s.still() && !s.builds_on() {
                        let v = w.answer(a, k, &s, &Here::default())?;
                        if !(knob.min..=knob.max).contains(&v) {
                            return Err(a.wrong(
                                "out_of_range",
                                k,
                                format!("{k} goes from {} to {}.", knob.min, knob.max),
                                "",
                            ));
                        }
                    }
                    Set::Effect(e, knob, Some(s))
                }
            } else {
                return Err(a.bad(k, format!("`{k}` is not known.")));
            };
            list.push((k.to_string(), set));
        }
        Ok(Settings { list, rate: w.v.rate })
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Is this setting there, and did it fit no clip?
    pub fn fails(&self, fitted: &[bool], key: &str) -> bool {
        self.list.iter().zip(fitted).any(|((k, _), f)| k == key && !f)
    }

    /// Does it put one value in the place of keyframes?
    pub fn stops(&self, p: Prop) -> bool {
        self.list.iter().any(|(_, s)| matches!(s, Set::Num(q, s) if *q == p && !s.builds_on()))
    }

    /// The first number of a setting, for the question whether it is small.
    pub fn first(&self, p: Prop, count: usize) -> Option<f64> {
        self.list.iter().find_map(|(k, s)| match s {
            Set::Num(q, s) if *q == p => Some(s.at(&Here { count, key: k, ..Here::default() })),
            Set::Keys(motion::Target::Prop(q), l) if *q == p => Some(l.most()),
            _ => None,
        })
    }

    /// Keyframes. They come last, when the clip has its length.
    pub fn keys(&self, a: &Args, c: &mut Clip, kind: Kind, here: Here<'_>) -> Res<()> {
        for (key, set) in &self.list {
            if let Set::Keys(t, l) = set
                && t.fits(c, kind)
                && let Some(n) = l.on(a, key, self.rate, c, here)?
            {
                t.set(c, n);
            }
        }
        Ok(())
    }

    /// Sets what fits this clip, and ticks off which settings did.
    pub fn apply(
        &self,
        a: &Args,
        c: &mut Clip,
        kind: Kind,
        here: Here<'_>,
        fitted: &mut [bool],
    ) -> Res<()> {
        let takes = c.takes(kind);
        for (i, (key, set)) in self.list.iter().enumerate() {
            let here = Here { key, ..here };
            let number = |v: f64| {
                if v.is_finite() {
                    Ok(v)
                } else {
                    Err(a.wrong("bad_value", key, "This sum has no answer.", ""))
                }
            };
            let fits = match set {
                Set::Num(p, _) => p.info().on & takes != 0,
                Set::Say(s, _) => s.info().on & takes != 0,
                Set::Effect(..) => (on::PICTURE | on::LAYER | on::TEXT) & takes != 0,
                Set::Keys(t, _) => t.fits(c, kind),
            };
            if !fits {
                continue;
            }
            fitted[i] = true;
            match set {
                Set::Keys(..) => {}
                Set::Num(p, s) => {
                    let info = p.info();
                    let fit = |v: f64| crate::doc::tidy(v.clamp(info.min, info.max));
                    let old = c.num(*p).cloned().unwrap_or(Num::Still(c.usual(*p)));
                    if s.builds_on() {
                        number(s.at(&Here { was: old.at(0.0), ..here }))?;
                        c.set(*p, old.map(|was| fit(s.at(&Here { was, ..here }))));
                    } else {
                        c.set(*p, Num::Still(fit(number(s.at(&here))?)));
                    }
                }
                Set::Say(Say::Look | Say::Blend | Say::Fit, t)
                    if matches!(t.as_str(), "none" | "normal" | "fill") =>
                {
                    let Set::Say(s, _) = set else { continue };
                    c.set_say(*s, "");
                }
                Set::Say(Say::Style, t) => {
                    let was = c.say(Say::Style) == Some("lower");
                    c.set_say(Say::Style, t);
                    if kind == Kind::Titles && was != (t == "lower") {
                        self.stand(c, t == "lower");
                    }
                }
                Set::Say(s, t) => c.set_say(*s, &t.replace("{n}", &(here.n + 1).to_string())),
                Set::Effect(e, knob, None) => {
                    let _ = knob;
                    c.effects.retain(|q| &*q.kind != e.id);
                }
                Set::Effect(e, knob, Some(s)) => {
                    let was = c.effect(e.id).map_or(0.0, |q| q.value(knob.name, 0.0));
                    let v = number(s.at(&Here { was, ..here }))?.clamp(knob.min, knob.max);
                    if v == 0.0 && knob.name == "amount" && knob.min == 0.0 {
                        c.effects.retain(|q| &*q.kind != e.id);
                    } else {
                        c.effect_mut(e.id).set(knob.name, Num::Still(crate::doc::tidy(v)));
                    }
                }
            }
        }
        Ok(())
    }

    /// A name with a line beside it stands low at the left and is small, all
    /// other titles stand in the middle. What somebody chose stays.
    fn stand(&self, c: &mut Clip, low: bool) {
        const LOW: [(Prop, f64); 3] = [(Prop::X, 0.07), (Prop::Y, 0.8), (Prop::Size, 5.5)];
        for (p, v) in LOW {
            let said = self.list.iter().any(|(_, s)| matches!(s, Set::Num(q, _) if *q == p));
            if said {
                continue;
            }
            if low && c.num(p).is_none() {
                c.set(p, Num::Still(v));
            } else if !low && matches!(c.num(p), Some(Num::Still(x)) if *x == v) {
                c.set(p, Num::Still(c.usual(p)));
            }
        }
    }

    /// What it is about, when it is about one thing.
    pub fn about(&self) -> Option<&'static str> {
        let name = |s: &Set| match s {
            Set::Num(Prop::X | Prop::Y, _) => "Place",
            Set::Num(p, _) | Set::Keys(motion::Target::Prop(p), _) => p.info().label,
            Set::Say(Say::Colour, _) => "Letter colour",
            Set::Say(Say::Accent, _) => "Colour of its line",
            Set::Say(Say::Sub, _) => "Second line",
            Set::Say(s, _) => match s {
                Say::Name => "Name",
                Say::Style => "Style",
                Say::Font => "Font",
                Say::Align => "Side",
                Say::Look => "Look",
                Say::Blend => "Mix",
                _ => "Fit",
            },
            Set::Effect(e, ..) | Set::Keys(motion::Target::Knob(e, _), _) => e.name,
        };
        // Another style comes with letters of its own.
        let letters = |s: &Set| matches!(s, Set::Num(Prop::Weight | Prop::Spacing, _));
        let style = self.list.iter().find(|(_, s)| matches!(s, Set::Say(Say::Style, _)));
        let first = name(&style.or(self.list.first())?.1);
        let same = |s: &Set| name(s) == first || (style.is_some() && letters(s));
        self.list.iter().all(|(_, s)| same(s)).then_some(first)
    }

    /// An error for the first setting that fitted no clip at all.
    pub fn check(&self, a: &Args, fitted: &[bool], what: &str) -> Res<()> {
        let Some(i) = fitted.iter().position(|f| !f) else { return Ok(()) };
        let key = &self.list[i].0;
        Err(a.wrong(
            "does_not_fit",
            key,
            format!("`{key}` cannot be set on {what}."),
            "video_docs `settings` says what goes where.",
        ))
    }
}

/// "titles", "a sound": what a kind of clip is called in a message.
pub(crate) fn kind_words(kind: Kind) -> &'static str {
    match kind {
        Kind::Subtitles => "subtitles",
        Kind::Titles => "titles",
        k if k.is_sound() => "sounds",
        _ => "pictures",
    }
}

#[cfg(test)]
pub(crate) mod tests;
