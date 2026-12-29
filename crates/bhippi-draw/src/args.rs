//! One command line, such as `rect at=[2, 3] size=[8, 4] color=#e04030`,
//! read and checked against the list of commands.

use bhippi_geom::CommandError;
use bhippi_geom::command::did_you_mean;

use crate::pic::Colour;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Number,
    Count,
    Switch,
    /// `true` for the middle of the picture, or the x of the mirror.
    Mirror,
    Name,
    /// `#rrggbb`, `#rrggbbaa`, `none`, or a colour the list has named.
    Colour,
    Colours,
    /// `[x, y]`.
    Point,
    /// `[x, y, x, y, …]`.
    Points,
    /// `[1, 2, 3, …]`.
    Numbers,
    /// A name, or `[name, name, …]`.
    Names,
    /// Pixels as text, rows split by `/`.
    Rows,
    /// Text in quotes when it has spaces.
    Text,
}

impl Kind {
    pub fn written(self) -> &'static str {
        match self {
            Kind::Number => "a number",
            Kind::Count => "a whole number, 0 or more",
            Kind::Switch => "true or false",
            Kind::Mirror => "true (in the middle of the picture), false, or the x of the mirror",
            Kind::Name => "a name without spaces (letters, digits, _ and -)",
            Kind::Colour => "a colour: #rrggbb, #rrggbbaa, none, or a name from color_define",
            Kind::Colours => "a list of colours [#rrggbb, …]",
            Kind::Point => "two numbers [x, y]",
            Kind::Points => "points [x, y, x, y, …]",
            Kind::Numbers => "a list of numbers [a, b, …]",
            Kind::Names => "a name without spaces, or a list of them [name, name, …]",
            Kind::Rows => "rows of one letter a pixel, split by /: .aa./abba",
            Kind::Text => "text, in \"quotes\" when it has spaces",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub about: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    pub name: &'static str,
    pub about: &'static str,
    pub params: &'static [Param],
    /// Also takes `layer`, `frame` and `every`.
    pub draws: bool,
}

const fn must(name: &'static str, kind: Kind, about: &'static str) -> Param {
    Param { name, kind, required: true, about }
}
const fn may(name: &'static str, kind: Kind, about: &'static str) -> Param {
    Param { name, kind, required: false, about }
}
const fn spec(name: &'static str, about: &'static str, params: &'static [Param]) -> Spec {
    Spec { name, about, params, draws: false }
}
const fn draw(name: &'static str, about: &'static str, params: &'static [Param]) -> Spec {
    Spec { name, about, params, draws: true }
}

/// What every drawing command takes too.
pub const WHERE: [Param; 3] = [
    may("layer", Kind::Name, "The layer to draw on (the one chosen with `on`)"),
    may("frame", Kind::Count, "The frame to draw on, from 0 (the one chosen with `on`)"),
    may("every", Kind::Switch, "Draw on every frame"),
];

const AT: Param = must("at", Kind::Point, "Its top left corner");
const COLOR: Param = must("color", Kind::Colour, "Its colour");
const FILL: Param = may("color", Kind::Colour, "The colour inside");
const STROKE: Param = may("stroke", Kind::Colour, "The colour of its outline");
const WIDTH: Param = may("width", Kind::Number, "Width of the outline (1)");
const TO: Param = may("to", Kind::Colour, "Fades to this colour");
const ANGLE: Param = may("angle", Kind::Number, "Where the fade runs: 0 right, 90 down (90)");
const WIDTHS: Param = may(
    "widths",
    Kind::Numbers,
    "A pen line: its widths from start to end, such as [0, 5, 1], in place of `width`",
);
const INSIDE: Param = may(
    "inside",
    Kind::Switch,
    "Only on what this layer already shows, such as a shadow on a face or teeth in a mouth (false)",
);

const MIRROR: Param = may(
    "mirror",
    Kind::Mirror,
    "Draw it mirrored, left and right, as well: the other half of a jacket, the other ear (false)",
);

const FRAMES: Param = may(
    "frames",
    Kind::Numbers,
    "The frame of each, for uneven times: [0, 9, 11, 12]; instead of from and step",
);

/// Every command, in the order the docs list them.
pub const COMMANDS: &[Spec] = &[
    spec(
        "canvas",
        "Starts the picture. First in every list.",
        &[
            must("size", Kind::Point, "Width and height of one frame"),
            may(
                "kind",
                Kind::Name,
                "pixel (hard pixels), paint (pixels with smooth edges, for paintings and photos) or vector (smooth shapes, any size) (pixel)",
            ),
        ],
    ),
    spec(
        "palette",
        "Sets the colours the picture keeps to; they are named p0, p1 and so on.",
        &[
            may("colors", Kind::Colours, "The colours"),
            may("preset", Kind::Name, "grey4, grey8, pico8 or dusk16"),
        ],
    ),
    spec(
        "color_define",
        "Names a colour. A name of one letter can be used in `pixels`.",
        &[must("name", Kind::Name, "Its name"), COLOR],
    ),
    spec(
        "layer_add",
        "Adds an empty layer on top and draws on it from here.",
        &[
            must("name", Kind::Name, "A name no other layer has"),
            may("under", Kind::Name, "Put it under this layer instead"),
            may(
                "inside",
                Kind::Names,
                "It shows only where these layers are painted, and goes along with the first: an iris in an eye, a shadow on a sleeve",
            ),
            may(
                "copy",
                Kind::Name,
                "Start as a copy of this layer: its drawing, joint, poses and morphs as they are now",
            ),
            may(
                "mirror",
                Kind::Mirror,
                "The copy mirrored, left and right, such as the other eye; best after the first one moves (false)",
            ),
        ],
    ),
    spec(
        "shadow",
        "Adds a layer that is the shadow of others: their outline in one colour, moved a little, wherever they go. With `inside` it falls on that layer only: hair on a face.",
        &[
            must("name", Kind::Name, "A name no other layer has"),
            must("of", Kind::Names, "The layers that throw it"),
            must("color", Kind::Colour, "Its colour"),
            may("by", Kind::Point, "How far right and down it falls ([0, 0])"),
            may("soft", Kind::Number, "How far its edge fades, in pixels (0)"),
            may("inside", Kind::Names, "It shows only where these layers are painted"),
            may("under", Kind::Name, "Put it under this layer instead of on top"),
        ],
    ),
    spec(
        "layer_set",
        "Shows, hides, fades, blends or renames a layer.",
        &[
            must("layer", Kind::Name, "The layer"),
            may("visible", Kind::Switch, "Is it shown"),
            may("opacity", Kind::Number, "0 to 1"),
            may("blend", Kind::Name, "normal, multiply, screen or add"),
            may(
                "inside",
                Kind::Names,
                "It shows only where these layers are painted; none ends it",
            ),
            may("name", Kind::Name, "Its new name"),
        ],
    ),
    spec(
        "layer_move",
        "Moves a layer.",
        &[
            must("layer", Kind::Name, "The layer"),
            must("index", Kind::Count, "Its new place, 0 is the bottom"),
        ],
    ),
    spec("layer_remove", "Removes a layer.", &[must("layer", Kind::Name, "The layer")]),
    spec(
        "frame_add",
        "Adds frames at the end and draws on the first of them from here.",
        &[
            may("count", Kind::Count, "How many (1)"),
            may("copy", Kind::Count, "Start each as a copy of this frame"),
        ],
    ),
    spec("frame_remove", "Removes a frame.", &[must("frame", Kind::Count, "The frame, from 0")]),
    spec(
        "clip",
        "Names a run of frames as an animation.",
        &[
            must("name", Kind::Name, "Such as idle, run or jump"),
            must("from", Kind::Count, "Its first frame"),
            must("to", Kind::Count, "Its last frame"),
            may("fps", Kind::Number, "Frames a second (10)"),
            may("looping", Kind::Switch, "Starts over at its end (true)"),
        ],
    ),
    spec(
        "on",
        "Chooses where the next commands draw.",
        &[may("layer", Kind::Name, "The layer"), may("frame", Kind::Count, "The frame, from 0")],
    ),
    draw(
        "pixels",
        "Draws pixels from text: . is left alone, _ is cleared, a letter is a colour from color_define.",
        &[AT, must("rows", Kind::Rows, "Such as .aa./abba")],
    ),
    draw("dots", "Colours single pixels.", &[must("points", Kind::Points, "Where"), COLOR]),
    draw(
        "line",
        "Draws a line through points.",
        &[
            must("points", Kind::Points, "At least two points"),
            COLOR,
            may("width", Kind::Number, "Its width (1)"),
            WIDTHS,
            INSIDE,
            MIRROR,
        ],
    ),
    draw(
        "rect",
        "Draws a box.",
        &[
            AT,
            must("size", Kind::Point, "Width and height"),
            FILL,
            TO,
            ANGLE,
            STROKE,
            WIDTH,
            may("radius", Kind::Number, "Rounds the corners (0)"),
            INSIDE,
            MIRROR,
        ],
    ),
    draw(
        "ellipse",
        "Draws a circle or an ellipse.",
        &[
            must("center", Kind::Point, "Its middle"),
            must("radius", Kind::Point, "Half its width and height"),
            FILL,
            TO,
            ANGLE,
            STROKE,
            WIDTH,
            INSIDE,
            MIRROR,
        ],
    ),
    draw(
        "circle",
        "Draws a circle.",
        &[
            must("center", Kind::Point, "Its middle"),
            must("radius", Kind::Number, "From the middle to the edge"),
            FILL,
            TO,
            ANGLE,
            STROKE,
            WIDTH,
            INSIDE,
            MIRROR,
        ],
    ),
    draw(
        "arc",
        "Draws a part of a circle, clockwise from one angle to another.",
        &[
            must("center", Kind::Point, "The middle of the circle"),
            must("radius", Kind::Number, "From the middle to the arc"),
            must("start", Kind::Number, "In degrees: 0 right, 90 down, 180 left, 270 up"),
            must("end", Kind::Number, "In degrees, such as 270"),
            may("pie", Kind::Switch, "Closed through the middle, like a slice (false)"),
            FILL,
            TO,
            ANGLE,
            STROKE,
            WIDTH,
            WIDTHS,
            INSIDE,
            MIRROR,
        ],
    ),
    draw(
        "curve",
        "Draws a smooth curve that goes exactly through every point.",
        &[
            must("points", Kind::Points, "At least two points"),
            may("closed", Kind::Switch, "Back to the first point, without a corner (false)"),
            FILL,
            TO,
            ANGLE,
            STROKE,
            WIDTH,
            WIDTHS,
            INSIDE,
            MIRROR,
        ],
    ),
    draw(
        "star",
        "Draws a star, or without `inner` a shape with equal sides.",
        &[
            must("center", Kind::Point, "Its middle"),
            must("radius", Kind::Number, "From the middle to its points"),
            must("points", Kind::Count, "How many points or corners, 3 to 360"),
            may("inner", Kind::Number, "From the middle to the corners between the points"),
            may("turn", Kind::Number, "Where the first point is, in degrees (-90, up)"),
            FILL,
            TO,
            ANGLE,
            STROKE,
            WIDTH,
            INSIDE,
            MIRROR,
        ],
    ),
    draw(
        "polygon",
        "Draws a closed shape through points.",
        &[
            must("points", Kind::Points, "At least three points"),
            FILL,
            TO,
            ANGLE,
            STROKE,
            WIDTH,
            WIDTHS,
            INSIDE,
            MIRROR,
        ],
    ),
    draw(
        "path",
        "Draws an SVG path: M, L, H, V, C, S, Q, T, A and Z, large letters absolute.",
        &[
            must("d", Kind::Text, "Such as \"M 2 8 Q 8 0 14 8 Z\""),
            FILL,
            TO,
            ANGLE,
            STROKE,
            WIDTH,
            WIDTHS,
            INSIDE,
            MIRROR,
        ],
    ),
    draw(
        "text",
        "Writes text in the font Inter.",
        &[
            must("at", Kind::Point, "The start of its baseline (the line the letters stand on)"),
            must("text", Kind::Text, "Such as \"New game\""),
            must("size", Kind::Number, "Height of the font; capital letters are 0.73 of it"),
            may("align", Kind::Name, "left, center or right of `at` (left)"),
            FILL,
            TO,
            ANGLE,
            STROKE,
            WIDTH,
            INSIDE,
        ],
    ),
    draw(
        "fill",
        "Pours a colour over the pixels of one colour that touch each other. Pixel pictures only.",
        &[
            must("at", Kind::Point, "Where it starts"),
            COLOR,
            may("tolerance", Kind::Count, "How far colours may differ, 0 to 255 (0)"),
        ],
    ),
    draw(
        "speckle",
        "Scatters single pixels over what is drawn. Pixel pictures only.",
        &[
            COLOR,
            may("amount", Kind::Number, "Share of the pixels, 0 to 1 (0.1)"),
            may("seed", Kind::Count, "Another number, other places (1)"),
        ],
    ),
    draw(
        "outline",
        "Draws a line of one pixel round what is drawn. Pixel pictures only.",
        &[COLOR, may("corners", Kind::Switch, "Also where only corners touch (false)")],
    ),
    draw(
        "recolor",
        "Changes one colour into another.",
        &[
            must("from", Kind::Colour, "The colour to change"),
            must("to", Kind::Colour, "What it becomes"),
        ],
    ),
    draw("clear", "Empties the layer in this frame.", &[]),
    draw(
        "move",
        "Moves what is drawn.",
        &[
            must("by", Kind::Point, "How far right and down"),
            may(
                "wrap",
                Kind::Switch,
                "What leaves one side comes in at the other: for tiles (false)",
            ),
        ],
    ),
    draw(
        "flip",
        "Mirrors what is drawn in place.",
        &[must("axis", Kind::Name, "x (left and right change) or y")],
    ),
    draw("turn", "Turns what is drawn a quarter to the right. Square pictures only.", &[]),
    draw(
        "rotate",
        "Turns what is drawn by any angle.",
        &[
            must("by", Kind::Number, "In degrees, clockwise"),
            may("around", Kind::Point, "The point that stays (the middle of the picture)"),
        ],
    ),
    draw(
        "scale",
        "Makes what is drawn larger or smaller.",
        &[
            must("by", Kind::Point, "Times its width and height, such as [1.5, 1.5]"),
            may("around", Kind::Point, "The point that stays (the middle of the picture)"),
        ],
    ),
    spec(
        "part",
        "Makes a layer a part with a joint, such as an arm: `pose` turns it about the joint, and it goes along with the part it hangs on. It has one drawing for all frames, in its resting place.",
        &[
            must("layer", Kind::Name, "The layer"),
            may(
                "joint",
                Kind::Point,
                "The point it turns about, such as the shoulder; a part that has one keeps it",
            ),
            may("on", Kind::Name, "The layer it hangs on, such as body"),
            may("tip", Kind::Point, "Its far end, such as the hand; needed for `reach`"),
            may(
                "cycle",
                Kind::Switch,
                "After the last pose it goes back to the first, for a walk (false)",
            ),
        ],
    ),
    spec(
        "pose",
        "Sets how a part stands in one frame; what is left out stays as it was there. The frames between two poses are filled smoothly, so say where a movement begins too.",
        &[
            must("layer", Kind::Names, "The part, or several that do the same: [lid, lash]"),
            may("turn", Kind::Number, "Degrees from its resting place, clockwise"),
            may(
                "bend",
                Kind::Number,
                "Degrees more at its tip than at its joint: hair, a tail, cloth",
            ),
            may("by", Kind::Point, "Its joint moved right and down from its place"),
            may("size", Kind::Number, "Times its size (1)"),
            may("show", Kind::Switch, "Seen from this frame until the next pose (true)"),
            may("frame", Kind::Count, "The frame, from 0 (the one chosen with `on`)"),
        ],
    ),
    spec(
        "poses",
        "Sets how a part stands in many frames at once, such as the turns of one leg in a walk. Takes the place of its earlier poses.",
        &[
            must("layer", Kind::Names, "The part, or several that do the same: [lid, lash]"),
            may("turns", Kind::Numbers, "One turn after another, degrees clockwise"),
            may("bends", Kind::Numbers, "One bend after another: degrees more at its tip"),
            may("by", Kind::Points, "Its joint moved right and down: one pair for each pose"),
            may("sizes", Kind::Numbers, "Times its size, one after another"),
            may(
                "from",
                Kind::Count,
                "The frame of the first (0); with `cycle` the rest goes round, so the other leg starts half a walk later",
            ),
            may("step", Kind::Count, "Frames from one to the next (spread over all frames)"),
            FRAMES,
        ],
    ),
    spec(
        "swing",
        "Lets parts swing after what they hang on, as hair, an ear-ring or a tail do: works out how far each one bends in every frame. Give it again when the movement was changed.",
        &[
            must("layers", Kind::Names, "Parts with a joint; the shorter, the quicker they swing"),
            may(
                "speed",
                Kind::Number,
                "Swings a second of the longest: 1 long hair, 3 short hair, 6 stiff (3)",
            ),
            may(
                "fade",
                Kind::Number,
                "How soon it rests: 0.1 long after, 0.3 hair, 1 not at all (0.3)",
            ),
            may("amount", Kind::Number, "Times as much (1)"),
            may(
                "flare",
                Kind::Number,
                "Hair left and right of the joint it hangs on also opens outwards when that drops: how much (0.5; 0 for stiff things)",
            ),
            may(
                "stiff",
                Kind::Switch,
                "They turn as a whole and do not bend, as an ear-ring (false)",
            ),
            may("fps", Kind::Number, "Frames a second (those of the clip, else 24)"),
        ],
    ),
    spec(
        "morph",
        "Lets a layer's drawing become that of another one: a mouth that opens, an eye that shuts. Draw both with the same commands and other numbers; the other layer is hidden.",
        &[
            must(
                "layer",
                Kind::Names,
                "The layer that changes, or several that do it together: [mouth, tongue]",
            ),
            must("to", Kind::Names, "The layer with the other drawing; one for each"),
            must(
                "amounts",
                Kind::Numbers,
                "One after another: 0 its own drawing, 1 the other, 0.5 half way",
            ),
            may("from", Kind::Count, "The frame of the first (0)"),
            may("step", Kind::Count, "Frames from one to the next (spread over all frames)"),
            FRAMES,
        ],
    ),
    spec(
        "reach",
        "Turns a part and the one it hangs on so that its tip lies on a point: a hand on a door.",
        &[
            must("layer", Kind::Name, "The part with the tip, such as the forearm"),
            must("to", Kind::Point, "Where the tip goes"),
            may(
                "bend",
                Kind::Name,
                "left, right, up or down: where the joint between them goes (the nearer way)",
            ),
            may("frame", Kind::Count, "The frame, from 0 (the one chosen with `on`)"),
        ],
    ),
    spec(
        "reference",
        "Shows a picture under the drawing, to draw after it. It never becomes part of the result.",
        &[
            must("file", Kind::Text, "A picture of the project"),
            may("at", Kind::Point, "Its top left corner ([0, 0])"),
            may("size", Kind::Point, "Scaled to this (as large as the canvas holds)"),
            may("opacity", Kind::Number, "0 (hidden) to 1 (0.5)"),
            may("frame", Kind::Count, "Under this frame only, such as one pose of a walk (all)"),
        ],
    ),
    draw("symmetry", "Copies the left half, mirrored, onto the right. Pixel pictures only.", &[]),
    draw(
        "image",
        "Puts in a picture of the project. Pixel and paint pictures only.",
        &[
            must("file", Kind::Text, "Such as assets/sprites/hero.png"),
            may("at", Kind::Point, "Its top left corner ([0, 0])"),
            may("size", Kind::Point, "Scaled to this (its own size)"),
            may(
                "cells",
                Kind::Point,
                "Columns and rows of a sheet: each cell goes to the next frame",
            ),
        ],
    ),
    draw(
        "model",
        "Puts in a drawing of a 3D model of the project. Pixel pictures only.",
        &[
            must("file", Kind::Text, "Such as assets/models/chair.glb"),
            may("yaw", Kind::Number, "Turned from the front, in degrees (35)"),
            may("pitch", Kind::Number, "Seen from above, in degrees (20)"),
            may("turn", Kind::Count, "This many frames, turned once round"),
            may("clip", Kind::Text, "This animation, over as many frames as `count`"),
            may("count", Kind::Count, "Frames of the animation (8)"),
            may("look", Kind::Name, "color or normal (a normal map for 2D lights) (color)"),
        ],
    ),
    draw(
        "quantize",
        "Moves every pixel to the nearest palette colour and makes it solid or empty: cleans up renders and outside pictures.",
        &[may(
            "colors",
            Kind::Count,
            "Without a palette: pick this many colours and keep them as one (16)",
        )],
    ),
    spec(
        "tileset",
        "Says the canvas is a set of tiles: it is cut into these and not into frames.",
        &[must("tile", Kind::Count, "Width and height of one tile")],
    ),
    draw(
        "autotile",
        "Makes the 16 tiles of one ground from two drawings. The canvas is 4 by 4 tiles. Tile n (from 0) is used where n = 1 (same ground above) + 2 (right) + 4 (below) + 8 (left).",
        &[
            must("base", Kind::Name, "The layer with the inner tile in its top left corner"),
            must(
                "edge",
                Kind::Name,
                "The layer with what lies on an open top side, in the same corner",
            ),
        ],
    ),
];

pub(crate) fn error(
    code: &'static str,
    location: impl Into<String>,
    message: impl Into<String>,
    fix: impl Into<String>,
) -> CommandError {
    CommandError {
        code,
        location: location.into(),
        message: message.into(),
        did_you_mean: Vec::new(),
        fix: fix.into(),
    }
}

/// A line, checked: every parameter is known and written as its kind asks.
#[derive(Debug)]
pub(crate) struct Args {
    pub spec: &'static Spec,
    values: Vec<(String, String)>,
}

/// `key=value` pairs; values may be `[…]` or `"…"`.
fn split(line: &str) -> Result<(String, Vec<(String, String)>), CommandError> {
    let line = line.trim();
    let (name, mut rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let mut out = Vec::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return Ok((name.into(), out));
        }
        let bad =
            |m: &str| error("bad_syntax", name, m, "Write key=value pairs, such as size=[16, 16].");
        let (key, after) = rest.split_once('=').ok_or_else(|| bad("A word stands alone."))?;
        if key.is_empty() || key.contains(char::is_whitespace) {
            return Err(bad(&format!("`{key}` is not one key.")));
        }
        let (value, next) = match after.chars().next() {
            Some('[') => {
                let end = after.find(']').ok_or_else(|| bad("A [ has no ]."))?;
                (after[1..end].to_string(), &after[end + 1..])
            }
            Some('"') => {
                let end = after[1..].find('"').ok_or_else(|| bad("A quote is not closed."))? + 1;
                (after[1..end].to_string(), &after[end + 1..])
            }
            _ => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (after[..end].to_string(), &after[end..])
            }
        };
        out.push((key.to_string(), value));
        rest = next;
    }
}

fn items(v: &str) -> impl Iterator<Item = &str> {
    v.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty())
}

fn numbers(v: &str) -> Option<Vec<f32>> {
    items(v)
        .map(|n| n.parse::<f32>().ok().filter(|n| n.is_finite() && n.abs() <= 100_000.0))
        .collect()
}

fn fits(kind: Kind, v: &str) -> bool {
    match kind {
        Kind::Number => numbers(v).is_some_and(|n| n.len() == 1),
        Kind::Count => v.parse::<u32>().is_ok(),
        Kind::Switch => matches!(v, "true" | "false"),
        Kind::Mirror => fits(Kind::Switch, v) || fits(Kind::Number, v),
        Kind::Name => {
            !v.is_empty() && v.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        }
        Kind::Colour => items(v).count() == 1,
        Kind::Colours => !v.is_empty(),
        Kind::Point => numbers(v).is_some_and(|n| n.len() == 2),
        Kind::Points => numbers(v).is_some_and(|n| n.len() >= 2 && n.len() % 2 == 0),
        Kind::Numbers => numbers(v).is_some_and(|n| !n.is_empty()),
        Kind::Names => items(v).count() > 0 && items(v).all(|n| fits(Kind::Name, n)),
        Kind::Rows | Kind::Text => !v.is_empty(),
    }
}

impl Args {
    pub fn read(line: &str) -> Result<Self, CommandError> {
        let (name, values) = split(line)?;
        let Some(spec) = COMMANDS.iter().find(|c| c.name == name) else {
            let mut e = error(
                "unknown_command",
                name.as_str(),
                format!("There is no command `{name}`."),
                "See engine_docs `drawing` for every command.",
            );
            e.did_you_mean = did_you_mean(&name, COMMANDS.iter().map(|c| c.name));
            if name == "export" {
                e.fix = "It is no command but a parameter of draw_run: export=name.png beside \
                         commands."
                    .into();
            }
            return Err(e);
        };
        let known: Vec<&Param> =
            spec.params.iter().chain(WHERE.iter().filter(|_| spec.draws)).collect();
        for (i, (key, v)) in values.iter().enumerate() {
            let place = format!("{name}.{key}");
            let Some(p) = known.iter().find(|p| p.name == key) else {
                let names: Vec<&str> = known.iter().map(|p| p.name).collect();
                let mut e = error(
                    "unknown_parameter",
                    place,
                    format!("`{name}` has no `{key}`."),
                    format!("It takes: {}.", names.join(", ")),
                );
                e.did_you_mean = did_you_mean(key, names);
                return Err(e);
            };
            if values[..i].iter().any(|(k, _)| k == key) {
                return Err(error(
                    "given_twice",
                    place,
                    format!("`{key}` is given twice."),
                    "Keep one.",
                ));
            }
            if !fits(p.kind, v) {
                return Err(error(
                    "wrong_type",
                    place,
                    format!("`{key}` must be {}; got `{v}`.", p.kind.written()),
                    format!("{}: {}.", p.name, p.about),
                ));
            }
        }
        if let Some(p) =
            known.iter().find(|p| p.required && !values.iter().any(|(k, _)| k == p.name))
        {
            return Err(error(
                "missing_parameter",
                format!("{name}.{}", p.name),
                format!("`{name}` needs `{}`.", p.name),
                format!("{}: {}; it is {}.", p.name, p.about, p.kind.written()),
            ));
        }
        Ok(Self { spec, values })
    }

    pub fn place(&self, key: &str) -> String {
        format!("{}.{key}", self.spec.name)
    }
    pub fn text(&self, key: &str) -> Option<&str> {
        self.values.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
    pub fn number(&self, key: &str) -> Option<f32> {
        self.text(key)?.trim().parse().ok()
    }
    pub fn count(&self, key: &str) -> Option<usize> {
        self.text(key)?.parse().ok()
    }
    pub fn switch(&self, key: &str) -> bool {
        self.text(key) == Some("true")
    }
    /// The x of a mirror; `true` puts it in the middle.
    pub fn mirror(&self, key: &str, middle: f32) -> Option<f32> {
        match self.text(key)? {
            "false" => None,
            "true" => Some(middle),
            _ => self.number(key),
        }
    }
    pub fn point(&self, key: &str) -> Option<[f32; 2]> {
        match numbers(self.text(key)?)?[..] {
            [x, y] => Some([x, y]),
            _ => None,
        }
    }
    pub fn points(&self, key: &str) -> Vec<[f32; 2]> {
        let all = self.text(key).and_then(numbers).unwrap_or_default();
        all.as_chunks::<2>().0.to_vec()
    }
    pub fn numbers(&self, key: &str) -> Vec<f32> {
        self.text(key).and_then(numbers).unwrap_or_default()
    }
    pub fn list(&self, key: &str) -> Vec<&str> {
        self.text(key).map(|v| items(v).collect()).unwrap_or_default()
    }
    /// A number that must lie between two others.
    pub fn within(&self, key: &str, lo: f32, hi: f32, or: f32) -> Result<f32, CommandError> {
        let v = self.number(key).unwrap_or(or);
        if (lo..=hi).contains(&v) {
            return Ok(v);
        }
        Err(error(
            "out_of_range",
            self.place(key),
            format!("`{key}` is {v}; it goes from {lo} to {hi}."),
            format!("Give a number from {lo} to {hi}."),
        ))
    }
    /// One of a list of names.
    pub fn pick<'n>(&self, key: &str, known: &[&'n str]) -> Result<Option<&'n str>, CommandError> {
        let Some(w) = self.text(key) else { return Ok(None) };
        if let Some(n) = known.iter().find(|n| **n == w) {
            return Ok(Some(n));
        }
        let mut e = error(
            "unknown_name",
            self.place(key),
            format!("There is no {key} `{w}`."),
            format!("Use one of: {}.", known.join(", ")),
        );
        e.did_you_mean = did_you_mean(w, known.iter().copied());
        Err(e)
    }
}

/// `#rgb`, `#rrggbb`, `#rrggbbaa` or `none`.
pub fn hex(v: &str) -> Option<Colour> {
    if v == "none" {
        return Some([0; 4]);
    }
    let h = v.strip_prefix('#')?;
    if !h.is_ascii() {
        return None;
    }
    let one = |i: usize| u8::from_str_radix(h.get(i..i + 1)?, 16).ok().map(|v| v * 17);
    let two = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        3 => Some([one(0)?, one(1)?, one(2)?, 255]),
        4 => Some([one(0)?, one(1)?, one(2)?, one(3)?]),
        6 => Some([two(0)?, two(2)?, two(4)?, 255]),
        8 => Some([two(0)?, two(2)?, two(4)?, two(6)?]),
        _ => None,
    }
}

/// A colour as it is written.
pub fn hex_of(c: Colour) -> String {
    match c {
        [_, _, _, 0] => "none".into(),
        [r, g, b, 255] => format!("#{r:02x}{g:02x}{b:02x}"),
        [r, g, b, a] => format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
    }
}
