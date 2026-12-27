# Media tools for agents

Owner, 2026-12-25 (voice), about the tools an AI made for itself while making
anime: "I'm not saying like a proper pipeline or something for specifically
creating this, but all the tools that are required to make this app should
have them."

Owner, 2026-12-26 (voice): "make sure each AI provider also has some rules to
do stuff. Not forcing each tool to do in a similar pipeline: it has the freedom
to do whatever it wants. We are just providing them … But we have to make sure
that the tools are capable enough that the AI can actually do a better work."
And: "nothing should be forced, but it should be just a suggestion … it should
have like a feature to check if it can do better than this, and it should use
that. Else our proposed one should be used."

Owner, 2026-12-26 (in this chat): "see each thing how this claude ai does it ok
, and improve on our system so we can help other ai providers and claude too so
they can just do stuff without creating all the tech behind each time for
users". About hair: "now u have to find each strand of the hair too and roto
it", "u might have to change the image color to see if there are any … so u can
add that thing in code so ai can also do that", "do r and the g then b".

Owner, later on 2026-12-26: about sound, with six pictures of graphs: "make
sure ur audio thing is also very good and detailed … it should have like
wavelength and its graph … better then claude and what it made". About
tracking: "use codex cli to improve ur tracking … it can track a very small pen
part and what the user is writing", "the point of this is so our tracking
becomes best in the world", "make sure multiple tracking points and tracking
camera tracking and other things are done perfectly too". And: "why are u
adding them now u should have added them already … do it ur self and make this
app perfect": the whole list of what professional software can do is therefore
in §4, and is worked through without waiting to be asked.

So: separate, general tools. No fixed anime pipeline, no forced order. Each
tool is useful by itself (a game, a video, a poster, an anime) and works the
same for every provider. An agent may always write its own script instead.

Where the ideas come from: the owner's own `/director` skill and Manga VOX.
Rewrite in Rust inside Bhippi; do not ship those scripts or their fixed paths.

Already there: `app_run_headless` (ffmpeg, ffprobe, ImageMagick, Blender on
the CPU), `video_frames`, `picture_check`, `picture_compare`,
`reference_image`, `draw_run`, `character_make`.

## 1. Why the same work went better in Claude's app (2026-12-26)

Read from the records of both runs (read only) and measured with today's tools.
Good run: the chat "Anime generation in BBOS" and an earlier one of the same
film in Claude's app. Poor run: the chat Mercury in Bhippi, same film.

1. **Not the model.** Both used Claude Opus 5.6. Effort was max in the good
   run; in Bhippi mostly xhigh (4,421 answers), then max (880).
2. **Bhippi told the agent off for checking its work.** After three looks at
   the same picture file in one turn the next message began with "you repeated
   the same step several times with the same result. Stop repeating it". This
   happened 7 times for pictures (and once for `peers`). In none of the 7 did
   the three looks give the same picture (compared byte for byte): it was make,
   look, correct, look again. The check only counts the call, never whether
   anything changed.
3. **Bhippi's picture tools were never used.** In 3,280 tool calls of the poor
   run: `draw_run`, `picture_check`, `picture_compare`, `video_frames` 0 times.
   In all Bhippi chats together `draw_run` and `video_frames` have 0 uses. They
   are unlisted, and neither `more_tools` nor its rule names one of the drawing
   or picture tools; their texts call them game tools.
4. **What the good run did by its own scripts, and Bhippi had no tool for:**

   | Kind | What for | Example |
   |---|---|---|
   | Sheets of many pictures with numbers | see a whole move or all variants at once | 77 and 78 scripts |
   | Zoom and rulers | read places in the picture's own pixels | logo, tie, tiny strokes |
   | Difference of two pictures | does the room stand still, is the seam gone | 22 of 360 scripts; the poor run had 1 of 410 |
   | Black and white, outline, cut-out | lay in the exact logo, find holes and leftovers | 5 % against 1.5 % |
   | Colours as numbers | tell a leftover corner from fur by saturation | c692b86c, 08:17 |
   | A jointed figure, walking, seen by a camera | fixes the pose of every frame for the picture maker | 24 Dec, 8 poses |
   | Wave, frequencies, loudness, beats, pitch | how a sound is made, where it is cut off | music and every effect |
   | The same check again after the change | does the number get better | every step |

5. **The yellow line, reproduced.** The nearest thing to the owner's yellow
   line is the outline the poor run laid over the painted room (own script,
   09:15). Its notes say "3D edges lie on the painted lines". Measured after
   lining both pictures up to 0.4 px: 23 to 31 % of the line is more than 3 px
   (6 px in the film) beside the painted edge, on the shelf 34 to 53 %. With
   today's `draw_run` the same happens: outlines of the lantern, knight and mug
   placed by eye from the picture it returns are 27 %, 21 % and 9 % off by more
   than 3 px, worst 8 px. Causes: the answer is a small copy (0.38 of the size)
   without a ruler, so every place is multiplied by hand; nothing finds or
   follows an edge; nothing says how far a line is off; the line has hard steps.
6. **The round shape, reproduced.** `ellipse` in a pixel picture is lopsided at
   most sizes: of the 80 circles from 4 to 101 px measured, 45 have a left half
   that does not mirror the right (66 px: 18 pixels, its ring 36), and up to 55
   pixels lie on the wrong side of the true circle. Cause: a circle of four
   curves goes through a fill that rounds coarsely when edges are hard. There is
   also no arc, no smooth curve, no star, no turning by an angle, and no part
   with a joint, so an arm cannot keep its place while it turns.
7. **A start message without the useful part.** The poor run was told
   "Installed: node, npm"; Python, ffmpeg and Blender were there but not named.

What an agent in Bhippi could already do as in Claude's app: run scripts, look
at a picture it made, install a library in its own folder. No permission rule
needed a change.

### Trick by trick: what Claude had to write for itself

Read again on 2026-12-26, step by step: the three records of the good run
(`e0308645`, `c692b86c` and `d18ed020`, 9,618 calls; 4,795 of them with a script
or ffmpeg). How many of those scripts did what, and which tool does it here, so
that no agent has to write it again:

| What it did | Scripts | Here |
|---|---|---|
| Read a clip frame by frame | 1,659 | `motion_look` |
| Laid pictures side by side with labels | 1,273 | `motion_look`, `picture_look` |
| Worked on a cut-out: a green ground taken away, green edges, leftovers | 375 | **missing → M29** |
| Enlarged one part | 318 | `picture_look` |
| Filled or patched a place from another picture or from round it | 300 | **missing → M30** |
| Drew a pose guide or a figure from shapes | 228 | `pose_guide`, `draw_run` |
| Measured colours | 215 | `picture_measure` |
| Laid a ruler or grid over a picture | 179 | `picture_look` |
| Grew, shrank or softened a mask | 177 | `roto` (M26), M29 |
| Moved, turned or scaled one picture onto another | 166 | measured by `picture_measure`; **done → M30** |
| Compared two pictures by their difference | 158 | `picture_look` |
| Measured movement and jumps | 152 | `motion_look`; **each jump beside its neighbours, flicker → M32** |
| Found loose pieces by their size | 112 | **missing → M29** |
| Changed colours to match another picture | 70 | **missing → M30** |
| Turned speech into words with times | 57 | **missing → M34** |
| Measured a sound | 50 | `sound_look` (M21) |
| Made or mixed a sound | 20 | `sound_make` (M22) |

The largest single tools it wrote, all general: a ground that stands perfectly
still behind whatever moves, in equal colours (`lock.py`, `tone.py`) → **M31**;
sheets of poses cut into figures of one size on one ground line → M29; a check
of every cut-out for background left round it, torn-off and see-through parts →
M29; people set into a room by its horizon → **M33**.

## 2. Rules for these tools

- The same tools and texts for every provider; offered through `more_tools`,
  with one line that says what they are for. The guide is read when wanted.
- Every answer lets the agent judge its own work: a picture with rulers in the
  picture's own pixels, and numbers.
- Pictures are ordinary PNG files, sounds ordinary WAV files, so they go to any
  picture maker: ComfyUI, a connected MCP server, a provider's own image tool.
- Nothing leaves the PC and nothing uses an account in these tools.
- Reading: the chat's folder and its attachments; in Bypass also other local
  files, as the agent's own commands may there. Writing: the chat's folder; in
  Bypass also other local folders. Never a network share. Never over a file the
  tool did not make, unless `replace` says so.

## 3. Tasks

First set (this build):

- [ ] **M12** Checking one's work is not a loop: a repeated call counts only
  when nothing was changed in between (`crates/bhippi-core/src/robust.rs`).
- [ ] **M13** Exact 2D drawing in `draw_run`: true circles and ellipses at every
  size, arcs, smooth curves through points, regular shapes and stars, turning
  and scaling by any amount about a point.
- [ ] **M14** Parts with a joint: a part hangs on another part, turns about its
  joint in each frame, and keeps its place there; the frames between two poses
  are filled smoothly.
- [ ] **M15** `draw_run` shows its work: rulers in the drawing's own pixels, an
  optional grid, a reference under the drawing that is never exported, pictures
  of any size as output, joints that can be shown.
- [ ] **M16** `picture_look`: any part of a picture at any size with rulers;
  plain, grey, black and white, outlines, saturation; beside, over, or as the
  difference with a second picture. Red, green and blue each on its own, and
  "thin lines" (the ground taken away) for finding hairs, scratches and wires;
  it says in which colour they show best (owner, 2026-12-26).
- [ ] **M17** `picture_measure`: colours, distances and angles, the box and
  middle of a thing, edges along a line, the best circle and how round it is,
  and how far a second picture is moved, scaled or different.
- [ ] **M18** `picture_trace`: the exact outline of a thing from a point in it
  or from a few rough points, as points and as a path for `draw_run`; and how
  far a given line lies from the nearest edge.
- [ ] **M19** `pose_guide`: a jointed figure of circles and simple shapes, in a
  chosen perspective, frame by frame (24 frames of a walk). Walks, runs and own
  poses, own body shapes. One sheet to check, then one ordinary picture for each
  frame for whatever makes pictures here.
- [ ] **M20** `picture_choose`: own or ours. Two to six versions against a pose
  or a reference, side by side with numbers. The better one is kept; ours is
  used when the agent's own is not better.
- [ ] **M21** `sound_look`: wave, frequencies, loudness (LUFS) over time, beats,
  pitch, sudden stops and joins, and what a sound is made of as a recipe.
- [ ] **M22** `sound_make`: a sound from a list of commands (tones, noise,
  strings, hits, files, filters, echo, room, fades, loudness), mixed on tracks,
  measured in the same answer.
- [ ] **M1** Contact sheet: many pictures or video moments on one labelled
  picture, beside their references (`motion_look`).
- [ ] **M2** Motion view: what moves and what stands still in a clip or a row of
  pictures; jumps, cuts, frozen parts and the seam of a loop as numbers; one
  thing followed from frame to frame (`motion_look`).
- [ ] **M25** The checks of the good run's own pictures (shown by the owner on
      2026-12-26), one by one: a bar under each frame for how loud the voice is
      at that moment, to check lips; picture, mask in green and result side by
      side, frame by frame; one part of the picture over up to 100 frames.
- [ ] **M26** `roto`: cutting a thing out of moving pictures as in Nuke
      (owner, 2026-12-26). A closed shape for each part (head, hair, arm,
      clothes) with key frames; between the keys it follows the picture; soft
      edges, motion blur, one shape taken from another. Out: a mask and a
      cut-out in clean colours for each frame, and for each frame how surely
      the edge was found, so the agent knows where to set the next key.
- [ ] **M27** Hair in `roto`: a solid shape for its mass, single strands on top
      as thin lines that taper from root to tip, each followed from frame to
      frame; the fine edge worked out pixel by pixel. Every strand that can be
      told apart is found: looked for in red, green, blue, light and the mix of
      them in which this hair stands out most from this ground.
- [ ] **M28** Practice loop, so that the tool gets better by its own mistakes:
      full character, then hair, then fine hair. Measured on made-up hair whose
      true mask is known; looked at on real frames (the owner chose Solo
      Leveling, read from their own copy, and gives a filmed clip). The film's
      pictures stay out of this repo. What failed and what was changed is
      written here.
- [ ] **M29** `picture_cut`: a figure cut off a plain ground (green, magenta,
      blue, white, any even colour; it finds which) with soft edges and without
      that colour on them; loose specks taken away, small holes closed; a sheet
      of several poses split into single pictures of one size on one ground
      line. And a check of any cut-out: background left round it, torn-off or
      see-through parts, cut by the picture's edge.
- [ ] **M30** `picture_fix`: a place in a picture mended from another picture or
      frame (which finds its own place, takes on the colours round it and has a
      soft edge) or closed from what lies round it; a picture's colours made
      like another's, all of them or one range such as hair, shading kept; one
      picture moved, turned and scaled exactly onto another. For one picture or
      a row of frames, with numbers before and after.
- [ ] **M31** `motion_fix`: a clip's ground held perfectly still behind what
      moves (against a still picture, or the clip's own middle), shake and drift
      taken out, brightness and colours kept equal from frame to frame.
- [ ] **M32** More to see in `motion_look`: each suspicious frame beside its
      neighbours; every different drawing once; flicker and colour drift; where
      a loop closes best.
- [ ] **M33** Perspective in `picture_measure`: horizon and vanishing point from
      lines that are parallel in the room, and how tall a person is at any spot
      on the ground.
- [ ] **M34** A voice in a mix: how far it stands above the rest, ends that are
      cut off, its pitch; and its words with their times through the speech
      model the user has installed in Settings › Voice (on this PC only).
- [ ] **M35** `motion_track`: one thing followed to a part of a pixel through
  a film (a point, its turn and size; a flat surface in perspective; many
  points by themselves), tips that are hidden, what a pen writes, pictures laid
  onto what moves. Measured against films whose truth is known, against OpenCV
  and against Codex (§5).
- [ ] **M36** `camera_track`: the camera's own path, turn and lens worked out
  from the film, the floor and true lengths, things pinned and pictures laid
  into the room, a shaking film made still or smooth, and files for Blender,
  Nuke and others.
- [ ] **M10** One short guide for every provider: which tool for what, how to
  look at a picture for wrong hands, objects, sizes and faces, how to hand a
  frame to a picture maker, and that all of it is a choice (`media_guide`).
- [ ] **M23** The tools are named where every provider sees them, inside the
  token budget, and work with the same calls for Claude and Codex.
- [ ] **M11** Tests with stand-in providers and measured accuracy, the two
  failures of §1 done again with before and after pictures looked at, fmt,
  clippy, tests, smoke.

Later (the open lines of §4 belong here too):

- [ ] **M3** Make a picture from words and reference pictures, through what
  the user has (ComfyUI on this PC, a connected MCP server, or a signed-in
  provider). Ask before pictures leave the PC or use an account's allowance.
- [ ] **M4** Key poses: draw the next pose from an earlier picture, and flip
  or onion-skin through the poses before any video is made.
- [ ] **M5** Make a clip from key pictures pinned at frame numbers, through
  ComfyUI. One job at a time, 200 W limit, with progress and Stop.
- [ ] **M6** Finish a clip: camera moves and shake, take out a drift, wind in
  chosen areas, mouth shapes and blinks in time with a voice, hold a pose.
- [ ] **M7** Speak a line with a local voice.
- [ ] **M8** Cut: join clips, pictures, sound, titles and subtitles from a
  simple list, with a quick draft (the video section, `docs/video-plan.md`).
- [ ] **M9** Board: pictures and clips the user or the agent has approved are
  kept, and never made again unless asked.
- [ ] **M24** The start message names Python, ffmpeg, Blender and ComfyUI when
  they are installed (`crates/bhippi-core/src/env_snapshot.rs`).

## 4. What professional software can do, and where we stand

Written down on 2026-12-26 on the owner's word, from what Nuke, Mocha,
SynthEyes, After Effects, Blender, iZotope RX, Audition and Illustrator offer
their users. A tick means: built here, with the test or measurement named. What
needs a trained model stays open until the owner agrees to a download.

### Tracking (`motion_track`, `camera_track`)

One thing:

- [ ] A point to a part of a pixel; the pattern round it and how far to look
  are found by themselves
- [ ] Its turn and size with it; leaning; a flat surface in perspective
  (corner pin)
- [ ] Keys on any frame, followed forward and backward, joined between them
- [ ] Stretches where it is hidden: guessed, and marked as guessed
- [ ] Smear by movement: the shutter is measured, the place is that at the
  middle of the exposure
- [ ] Changing light
- [ ] No drift: each frame is laid on the key's look, not on the last frame's
- [ ] Parts that come into the picture later are learned
- [ ] How far off each place may be; warnings for look-alikes and leaps; the
  doubtful frames shown
- [ ] A tip that is never seen, worked out from the part that is
- [ ] A surface with something moving in front of it (planar tracking)
- [ ] Surfaces that bend: cloth, a turning page, a face (a net of points)

Many points:

- [ ] Found and followed by themselves, found again after being hidden, false
  corners between near and far things left out
- [ ] Points sorted by what moves together (which belong to one thing)

What a hand writes:

- [ ] The pen's angle, touching or lifted, strokes, lengths, speed, the drawing
  on the sheet; all of it laid over the film

Used for something:

- [ ] A picture laid onto what moves, in every blend, behind masks
- [ ] A film steadied: still or smooth, with a limit for the enlarging
- [ ] The empty rim of a steadied film filled from other frames
- [ ] A thing taken out of a film, its place filled from frames where it is
  gone
- [ ] One film's movement given to another picture

The camera:

- [ ] Path, turn and lens; a tripod and a camera that stands still recognised;
  zooming; the bend of the lens
- [ ] What moves by itself left out; an outline or masks left out on request
- [ ] The floor, the axes, true lengths
- [ ] Things pinned in the room; pictures on floors and walls, behind masks
- [ ] Files for others: JSON, CSV, `.chan`, Blender, glTF
- [ ] Each shot of a film for itself
- [ ] Rolling shutter of phones
- [ ] The path of a thing that moves by itself in the room
- [ ] The lens' bend taken out of a film and put onto a picture

With a trained model, only after the owner's yes:

- [ ] Any point through any turn (CoTracker, TAPIR), anything cut out by a
  click (SAM 2), faces and bodies

### Cutting out (`roto`, `picture_cut`)

- [ ] A closed curve for each part, added, taken away, with holes
- [ ] Key frames, followed between them in both directions, stopping at cuts
- [ ] The edge fitted to the picture: sharp where it is sharp, soft where soft
- [ ] Smear by movement on the edge
- [ ] Single hairs as tapering lines, each followed
- [ ] Strokes that say "in" or "out"
- [ ] The result over black, white, grey, a colour; the mask alone; the edge
- [ ] Which frames are doubtful, and where something new came in
- [ ] Colours of the old ground taken off the edge
- [ ] Masks and cut-outs for each frame as pictures
- [ ] A film with see-through ground as one file (ProRes 4444, WebM)
- [ ] By colour: green, blue, any even ground (M29)
- [ ] A mask grown, shrunk, softened; how much it flickers as a number
- [ ] A shape that goes along with a track of `motion_track`

### Sound (`sound_look`, `sound_make`)

To see and measure:

- [ ] The wave, down to one swing of it, with its length and note
- [ ] Frequencies over time, sharp in time and in tone, with scales on every
  side; left and right apart
- [ ] Loudness as broadcasters measure it: whole, range, moment, true peak
- [ ] What it is made of, on average; two sounds compared band by band
- [ ] Left against right: width, and whether one takes the other away
- [ ] Pitch; starts of notes and hits; tempo and beat; key, chords, melody
- [ ] Faults: clicks, holes, cut ends, flat tops, silence, hum, hiss, an offset
- [ ] How much room is on it
- [ ] A voice against everything else; its words with their times (M34)

To make and mend:

- [ ] Tones, noise, strings, bells, drums, notes, own files; envelopes, voices,
  shaking, layers
- [ ] Filters, equaliser, drive, echo, room, wide voices
- [ ] Louder and softer by itself: compressor, limiter, gate, one sound making
  way for another
- [ ] Pitch and length changed apart from each other; backwards; loops without
  a seam
- [ ] Fades, joins, tracks with places, loudness and peak to a target
- [ ] Hiss, hum, clicks and flat tops taken out
- [ ] WAV with 16, 24 and 32 bit

### Drawing (`draw_run`)

- [ ] True circles, arcs, smooth curves, stars, rounded boxes, turned by any
  angle
- [ ] Lines of any width, tapering, dashed, with round or square ends
- [ ] Colours that run, soft shadows, glow, blur
- [ ] Shapes joined, cut out of each other, clipped
- [ ] Words in fonts, also along a curve
- [ ] Layers with blends; order; copies, mirrored and in rows and rings
- [ ] Parts with joints, reaching for a place, poses and what lies between them
- [ ] The frame before and after shown through
- [ ] Rulers, grid, a reference under the drawing, how far a line is off it
- [ ] In and out as SVG; sheets of sprites; any size

## 5. What was measured

