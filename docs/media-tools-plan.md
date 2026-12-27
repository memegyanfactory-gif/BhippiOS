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

Owner, 2026-12-27: about a song of theirs (made by an AI) and a real recording
from a video, which is the main comparison: "u can use this song as ur
experiment for audio, check it with claude how it does it and then implement on
ur thing and make sure our system is far better then theirs". And: "u can use
like openai cli too so we can add each thing from both codex and claude and
from our bhippi to compare, and we might be missing something that other high
grade softwares has, add that too" (§5, "Songs: Claude, Codex and ours").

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
| Moved, turned or scaled one picture onto another | 166 | measured by `picture_measure`; **doing it is missing → M30** |
| Compared two pictures by their difference | 158 | `picture_look` |
| Measured movement and jumps | 152 | `motion_look`; **each jump beside its neighbours and flicker are missing → M32** |
| Found loose pieces by their size | 112 | **missing → M29** |
| Changed colours to match another picture | 70 | **missing → M30** |
| Turned speech into words with times | 57 | **missing → M38** |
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

- [x] **M12** Checking one's work is not a loop: a repeated call counts only
  when nothing was changed in between (`crates/bhippi-core/src/robust.rs`).
  2026-12-27: `robust::tests::looking_again_after_a_change_is_not_a_loop` and
  the 12 `robust_fake` tests.
- [x] **M13** Exact 2D drawing in `draw_run`: true circles and ellipses at every
  size, arcs, smooth curves through points, regular shapes and stars, words,
  turning and scaling by any amount about a point; `kind=paint` for pixels with
  soft edges.
  2026-12-27: `bhippi-draw/tests/accuracy.rs`:
  `hard_circles_are_round_to_the_pixel` (3 to 160 px, no pixel wrong),
  `soft_circles_lie_where_they_were_asked`,
  `a_curve_goes_through_every_point_and_does_not_swing_out`,
  `arcs_run_clockwise_between_their_angles`,
  `stars_and_even_shapes_have_their_points_on_the_circle`,
  `text_stands_on_its_line`, `drawings_turn_about_the_point_they_are_given`,
  `paint_has_soft_edges_and_a_rubber`.
- [x] **M14** Parts with a joint: a part hangs on another part, turns about its
  joint in each frame, and keeps its place there; the frames between two poses
  are filled smoothly (`poses`); a hand or foot can be told where to be
  (`reach`), and the joints before it follow.
  2026-12-27: `a_turned_arm_keeps_its_joint_and_its_length`,
  `a_hand_reaches_the_point_it_is_given`,
  `frames_between_two_poses_run_smoothly`,
  `a_part_has_one_drawing_and_keeps_its_place_in_the_body`,
  `a_joint_beside_its_drawing_is_reported`.
- [x] **M15** `draw_run` shows its work: rulers in the drawing's own pixels, an
  optional grid, a part of it enlarged, the joints, a reference under the
  drawing that is never exported, and by how many pixels each layer's outlines
  are off it; pictures of any size as output, or each frame as its own file.
  2026-12-27: `bhippi-media` `drawing::tests`
  (`a_drawing_says_how_far_it_lies_from_its_reference`,
  `joints_are_shown_where_they_are`,
  `a_part_is_shown_sharp_and_where_the_rulers_say`), `bhippi-game`
  `draw_tools::tests::a_drawing_is_checked_against_a_picture_and_written_larger`;
  the picture with the joints looked at.
- [x] **M16** `picture_look`: any part of a picture at any size with rulers;
  plain, grey, black and white, outlines, saturation; beside, over, or as the
  difference with a second picture. Red, green and blue each on its own, and
  "thin lines" (the ground taken away) for finding hairs, scratches and wires;
  it says in which colour they show best (owner, 2026-12-26).
  2026-12-27: `pictures::a_picture_is_seen_in_other_ways`,
  `pictures::each_colour_alone_shows_what_hides_in_the_others`.
- [x] **M17** `picture_measure`: colours, distances and angles, the box and
  middle of a thing, edges along a line, the best circle and how round it is,
  and how far a second picture is moved, scaled or different.
  2026-12-27: `pictures::a_thing_is_measured`, `circles_are_found_exactly`
  (under grain within 0.15 px), `moves_and_places_are_found` (a move within 0.3
  px, a size within 0.2 %).
- [x] **M18** `picture_trace`: the exact outline of a thing from a point in it
  or from a few rough points, as points and as a path for `draw_run`; and how
  far a given line lies from the nearest edge.
  2026-12-27: `pictures::a_rough_line_is_laid_onto_the_edge` (under 0.3 px off
  on average, under 1 px at worst), `corners_and_tips_are_reached` (star, box
  with a shadow, drawn outlines, a hand), `a_line_is_told_how_far_off_it_is`,
  `patches_and_drawn_lines_are_found`. Which of two edges is the outline: the
  one with the ground outside of it, with a drawn dark line along it, the outer
  one of two that are as good. Before and after on a painted lantern, mug and
  knight looked at (§5).
- [x] **M19** `pose_guide`: a jointed figure of circles and simple shapes, in a
  chosen perspective, frame by frame (24 frames of a walk). Walks, runs and own
  poses, own body shapes. One sheet to check, then one ordinary picture for each
  frame for whatever makes pictures here.
  2026-12-27: `poses::a_walk_is_24_ordinary_pictures`,
  `it_stands_where_it_is_told`, `the_eye_line_sets_the_perspective`,
  `left_and_right_are_told_apart`, `pose::tests`
  (`the_standing_foot_does_not_slide`, …), `figure::tests`.
- [x] **M20** `picture_choose`: own or ours. Two to six versions against a pose
  or a reference, side by side with numbers. The better one is kept; ours is
  used when the agent's own is not better.
  2026-12-27: `choose::the_better_one_is_kept`,
  `rows_are_judged_frame_by_frame`, `without_a_reference_the_eye_decides`.
- [x] **M21** `sound_look`: a sound, or a film's sound, as graphs like those the
  owner sent and as numbers. The wave down to one swing of it; frequencies over
  time with scales on every side, left and right apart; loudness as
  broadcasters measure it, in rows for whole scenes with cuts, moments and
  lines marked; the tones it is made of; a voice's pitch; faults (clicks, gaps,
  flat tops, hum, cut ends, an offset); how much of a room is on it; where the
  frequencies end; a second sound laid on it in time and compared.
  2026-12-27: `sound::a_tone_lies_at_its_frequency_in_its_own_channel`,
  `a_short_part_is_measured_as_one_wave`,
  `faults_are_named_and_a_clean_sound_has_none`,
  `moments_are_marked_and_mistakes_explained`,
  `two_sounds_are_laid_on_each_other`, `hear::tests` (9), and sounds with one
  known fault (§5). The graphs were laid beside the owner's six pictures and
  looked at.
- [x] **M37** Music in `sound_look`: beats, bars, how it swings, key, chords,
  bass, tune and parts, on one picture and bar by bar in words, and written to
  .json or .mid for other programs. Without a trained model. Measured on songs
  whose notes are known, against scripts that Claude and Codex wrote for the
  same task (§5).
  2026-12-27: `sound::a_piece_is_written_down`,
  `what_has_no_beat_gets_no_tempo`; ten songs none of the three had seen and 26
  others with known notes (§5).
- [ ] **M22** `sound_make`: a sound from a list of commands (tones, noise,
  strings, hits, files, filters, echo, room, fades, loudness), mixed on tracks,
  measured in the same answer.
- [x] **M1** Contact sheet: many pictures or video moments on one labelled
  picture, beside their references (`motion_look`).
  2026-12-27: `motion::a_video_is_read_as_its_frames`,
  `a_still_ground_and_a_moving_thing_are_told_apart`.
- [x] **M2** Motion view: what moves and what stands still in a clip or a row of
  pictures; jumps, cuts, frozen parts and the seam of a loop as numbers; one
  thing followed from frame to frame (`motion_look`).
  2026-12-27: `motion::a_still_ground_and_a_moving_thing_are_told_apart`,
  `a_moving_camera_is_measured`; cuts of five film pieces found at the right
  frames, none in a piece without one.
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
  So far (2026-12-27):
  `roto::a_rough_outline_becomes_an_exact_mask_in_every_frame` (one rough
  outline, 24 frames, under 0.6 px off on average, under 1 px in the worst
  frame), `a_stroke_says_what_is_part_of_it`,
  `one_shape_is_taken_from_another`, `a_film_of_any_size_is_cut_up_to_its_rim`,
  `a_list_is_kept_as_text_and_changed_line_by_line`; five anime pieces and a
  filmed clip looked at. Open: smear on the edge; a test with a second key.
- [ ] **M27** Hair in `roto`: a solid shape for its mass, single strands on top
      as thin lines that taper from root to tip, each followed from frame to
      frame; the fine edge worked out pixel by pixel. Every strand that can be
      told apart is found: looked for in red, green, blue, light and the mix of
      them in which this hair stands out most from this ground.
  So far (2026-12-27): `hair::single_hairs_are_found_and_few_are_made_up` (75
  and 82 % found, 0.13 and 0.18 px off, 90 and 97 % of them real). Open: a test
  for hairs that move.
- [ ] **M28** Practice loop, so that the tool gets better by its own mistakes:
      full character, then hair, then fine hair. Measured on made-up hair whose
      true mask is known; looked at on real frames (the owner chose Solo
      Leveling, read from their own copy, and gives a filmed clip). The film's
      pictures stay out of this repo. What failed and what was changed is
      written here.
  So far: the log is in §5. Open: the last changes looked at on all six pieces.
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
- [x] **M34** A voice in a mix: where one line lies in it, how loud it was laid
      in, how far it stands above the rest, ends that are cut off, its pitch.
  2026-12-27: `voice::tests::a_line_is_found_wherever_it_lies`,
  `a_voice_is_measured_against_the_rest`,
  `holes_and_cut_ends_are_found_and_pauses_are_not`,
  `sound::two_sounds_are_laid_on_each_other` (where the line lies to 0.1 ms,
  how loud it was laid in to 0.1 dB, and a line that is not in the mix is not
  found), `a_pitch_that_glides_is_followed`.
- [ ] **M38** The words of a voice with their times, through the speech model
      the user has installed in Settings › Voice (on this PC only).
- [x] **M35** `motion_track`: one thing followed to a part of a pixel through
  a film (a point, its turn and size; a flat surface in perspective; many
  points by themselves), tips that are hidden, what a pen writes, pictures laid
  onto what moves. Measured against films whose truth is known, against OpenCV
  and against Codex (§5).
  2026-12-27: `track::a_tip_is_followed_and_what_it_writes_is_read`,
  `a_tip_that_cannot_be_known_is_no_sure_place`,
  `many_points_stay_where_they_are`,
  `a_picture_stays_on_a_moving_thing_and_behind_another`,
  `a_hidden_tip_is_worked_out`, `lines_that_make_no_sense_are_explained`;
  measured against OpenCV and Codex (§5). Codex is still nearer on a pen's tip.
- [x] **M36** `camera_track`: the camera's own path, turn and lens worked out
  from the film, the floor and true lengths, things pinned and pictures laid
  into the room, a shaking film made still or smooth, and files for Blender,
  Nuke and others.
  2026-12-27: `track::the_camera_is_found_again`,
  `a_shaken_film_is_made_to_stand_still`, `space::tests` (a walking camera, a
  tripod, only a floor); five films of known truth and the files opened in
  Blender (§5).
- [x] **M10** One short guide for every provider: which tool for what, how to
  look at a picture for wrong hands, objects, sizes and faces, how to hand a
  frame to a picture maker, and that all of it is a choice (`media_guide`).
  2026-12-27: `guide::tests::the_guide_names_every_tool_and_stays_short`,
  `every_example_in_the_guide_is_a_call_the_tool_takes`.
- [x] **M23** The tools are named where every provider sees them, inside the
  token budget, and work with the same calls for Claude and Codex.
  2026-12-27: `bhippi-mcp/tests/media_tools.rs`:
  `claude_and_codex_find_the_tools_and_get_the_same_answers`,
  `both_hear_the_same_sound`, `a_mode_allows_what_it_allows_elsewhere`;
  `media::tests::every_tool_suits_every_provider`;
  `chats::tests::token_budget_per_chat_kind`,
  `tool_budget::every_tool_a_chat_gets_fits_the_budget`.
- [x] **M11** Tests with stand-in providers and measured accuracy, the two
  failures of §1 done again with before and after pictures looked at, fmt,
  clippy, tests, smoke.
  2026-12-27: all tests named here, run together with fmt, clippy, the
  workspace's tests and the smoke run; the line and the round shape of §1 done
  again and looked at (§5).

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

- [x] A point to a part of a pixel; the pattern round it and how far to look
  are found by themselves
  (`track::a_tip_is_followed_and_what_it_writes_is_read`)
- [x] Its turn and size with it; leaning; a flat surface in perspective (corner
  pin) (the same test for turn and perspective;
  `tracks::tests::moves_are_fitted_exactly`)
- [ ] Keys on any frame, followed forward and backward, joined between them
- [ ] Stretches where it is hidden: guessed, and marked as guessed
- [x] Smear by movement: the shutter is measured, the place is that at the
  middle of the exposure (five films with an open shutter, §5)
- [ ] Changing light
- [x] No drift: each frame is laid on the key's look, not on the last frame's
  (188 frames from one key, §5)
- [ ] Parts that come into the picture later are learned
- [x] How far off each place may be; warnings for look-alikes and leaps; the
  doubtful frames shown (`track::a_tip_that_cannot_be_known_is_no_sure_place`)
- [x] A tip that is never seen, worked out from the part that is (as long as
  something on the visible part tells it apart:
  `track::a_hidden_tip_is_worked_out`, §5)
- [x] A surface with something moving in front of it (planar tracking)
  (`track::a_picture_stays_on_a_moving_thing_and_behind_another`)
- [ ] Surfaces that bend: cloth, a turning page, a face (a net of points)

Many points:

- [x] Found and followed by themselves, found again after being hidden, false
  corners between near and far things left out
  (`track::many_points_stay_where_they_are`,
  `tracks::tests::what_was_hidden_is_found_again`, §5)
- [ ] Points sorted by what moves together (which belong to one thing)

What a hand writes:

- [x] The pen's angle, touching or lifted, strokes, lengths, speed, the drawing
  on the sheet; all of it laid over the film
  (`track::a_tip_is_followed_and_what_it_writes_is_read`)

Used for something:

- [x] A picture laid onto what moves, in every blend, behind masks
  (`track::a_picture_stays_on_a_moving_thing_and_behind_another`)
- [x] A film steadied: still or smooth, with a limit for the enlarging
  (`track::a_shaken_film_is_made_to_stand_still`, `steady::tests`)
- [ ] The empty rim of a steadied film filled from other frames
- [ ] A thing taken out of a film, its place filled from frames where it is
  gone
- [ ] One film's movement given to another picture

The camera:

- [x] Path, turn and lens; a tripod and a camera that stands still recognised;
  zooming (`space::tests`, §5)
- [ ] The bend of the lens found with them (built, not measured yet)
- [ ] What moves by itself left out; an outline or masks left out on request
- [x] The floor, the axes, true lengths
  (`camera::tests::the_floor_is_found_among_other_points`)
- [x] Things pinned in the room; pictures on floors and walls, behind masks
  (pins: `track::the_camera_is_found_again`; signs on a wall, a floor and a box
  over 120 frames looked at; the masks are those of `motion_track`)
- [x] Files for others: JSON, CSV, `.chan`, Blender, glTF (the same test; the
  last two opened in Blender 5.3)
- [ ] Each shot of a film for itself
- [ ] Rolling shutter of phones
- [ ] The path of a thing that moves by itself in the room
- [ ] The lens' bend taken out of a film and put onto a picture

With a trained model, only after the owner's yes:

- [ ] Any point through any turn (CoTracker, TAPIR), anything cut out by a
  click (SAM 2), faces and bodies

### Cutting out (`roto`, `picture_cut`)

- [x] A closed curve for each part, added, taken away, with holes
  (`roto::one_shape_is_taken_from_another`,
  `a_list_is_kept_as_text_and_changed_line_by_line`)
- [x] Key frames, followed between them in both directions, stopping at cuts
  (`roto::a_rough_outline_becomes_an_exact_mask_in_every_frame`; cuts looked
  at)
- [x] The edge fitted to the picture: sharp where it is sharp, soft where soft
  (the same test)
- [ ] Smear by movement on the edge
- [ ] Single hairs as tapering lines, each followed (found:
  `hair::single_hairs_are_found_and_few_are_made_up`; followed: looked at)
- [x] Strokes that say "in" or "out" (`roto::a_stroke_says_what_is_part_of_it`)
- [x] The result over black, white, grey, a colour; the mask alone; the edge
  (the answer shows picture, mask and cut-out)
- [x] Which frames are doubtful, and where something new came in (looked at on
  film pieces)
- [x] Colours of the old ground taken off the edge (the same roto test checks
  the cut-out's colours)
- [x] Masks and cut-outs for each frame as pictures
  (`roto::a_film_of_any_size_is_cut_up_to_its_rim`)
- [ ] A film with see-through ground as one file (ProRes 4444, WebM)
- [ ] By colour: green, blue, any even ground (M29)
- [ ] A mask grown, shrunk, softened; how much it flickers as a number
- [ ] A shape that goes along with a track of `motion_track`

### Sound (`sound_look`, `sound_make`)

To see and measure:

- [x] The wave, down to one swing of it, with its length and note
  (`sound::a_short_part_is_measured_as_one_wave`)
- [x] Frequencies over time, sharp in time and in tone, with scales on every
  side; left and right apart
  (`sound::a_tone_lies_at_its_frequency_in_its_own_channel`, `shades::tests`)
- [x] Loudness as broadcasters measure it: whole, range, moment, true peak
  (`hear::tests::a_tone_has_its_frequency_and_loudness`,
  `peaks_between_samples_are_seen`; three programs agree on two songs, §5)
- [x] What it is made of, on average; two sounds compared band by band
  (`sound::two_sounds_are_laid_on_each_other`)
- [x] Left against right: width, and whether one takes the other away (§5,
  opposite channels)
- [x] Pitch; starts of notes and hits; tempo and beat, also when it drifts;
  key, chords, bass, melody, parts (`sound::a_pitch_that_glides_is_followed`,
  `a_piece_is_written_down`, §5)
- [x] The notes, beats and parts as a file for music programs (.mid) and
  scripts (`sound::a_piece_is_written_down`)
- [x] Faults: clicks, holes, cut ends, flat tops, silence, hum with its
  frequency, the noise floor, an offset, frequencies that are cut off
  (`sound::faults_are_named_and_a_clean_sound_has_none`, §5)
- [x] How much room is on it
  (`hear::tests::hum_noise_and_the_ring_of_a_room_are_measured`)
- [x] Two recordings of the same thing laid on each other in time
  (`sound::two_sounds_are_laid_on_each_other`)
- [x] A voice against everything else, and where a line lies in a mix
  (`voice::tests`, the same test)
- [ ] The words of a voice with their times (M38)
- [ ] Width and phase for each band; hissing "s" and popping "p" sounds; the size
  of a voice (formants)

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
- [ ] Its tones and its beats taken apart; the middle of the stereo taken out;
  the tone of a reference taken over
- [ ] Voice, drums, bass and the rest taken apart (needs a trained model: only
  after the owner's yes)
- [ ] WAV with 16, 24 and 32 bit

### Drawing (`draw_run`)

- [x] True circles, arcs, smooth curves, stars, rounded boxes, turned by any
  angle (`bhippi-draw/tests/accuracy.rs`)
- [ ] Lines of any width, tapering, dashed, with round or square ends
- [ ] Colours that run, soft shadows, glow, blur
- [ ] Shapes joined, cut out of each other, clipped
- [ ] Words in fonts, also along a curve
- [ ] Layers with blends; order; copies, mirrored and in rows and rings
- [x] Parts with joints, reaching for a place, poses and what lies between them
  (the same file)
- [ ] The frame before and after shown through
- [x] Rulers, grid, a reference under the drawing, how far a line is off it
  (`drawing::tests`)
- [ ] In and out as SVG; sheets of sprites; any size

## 5. What was measured

All films and songs below are made up, so that the truth is known, unless a
line says otherwise. The owner's own film pieces and songs stay on their PC and
out of this repo; what is said of them was looked at, not measured.

### The two failures of §1, done again

| | Before | After |
|---|---|---|
| Circles that are lopsided | 45 of 80 (4 to 101 px) | 0 of 158 (3 to 160 px) |
| Pixels on the wrong side of the true circle | up to 55 | 0 |
| Line round lantern, mug, knight (a painted room) | 1.6 to 2.2 px off on average, worst 6 to 8; 9 to 27 % more than 3 px off | laid on the edge by `picture_trace`, looked at on all three |
| Nine shapes whose true edge is known (star, blob, boxes with a shadow, drawn outlines, a hand), each from four rough lines | no tool | 0.28 px off on average; the farthest place of a line 1.0 px, on the hand 2.5 px |

What is left: on the painted mug the line changes sides of the thin light rim
in places, and a gap between two fingers that a rough line passes over is not
always entered to its end.

### Songs: Claude, Codex and ours (2026-12-27)

Three ways of writing down a song, none with a trained model: a script that
Claude wrote for one song of the owner's (a helper of this chat, 1 h 54 min,
316,000 tokens), a script that Codex wrote for eight made-up songs and two of
the owner's (20 min on the owner's account, with their yes; the sounds stayed
on this PC), and `sound_look`. Each was then frozen and given ten random songs
that none had seen: 62 to 169 beats a minute, straight, swung and shuffled,
with and without drums. In percent of the song's time or beats:

| Ten unseen songs | Claude's script | Codex's script | `sound_look` |
|---|---|---|---|
| Beats, within 70 ms | 86 | 88 | **92** |
| Beats, within 20 ms | 82 | 82 | **91** |
| Bars | 72 | 88 | **91** |
| Chords, their root | 93 | 90 | **93** |
| Chords, whole name | 80 | 86 | **91** |
| Bass | 71 | 95 | **96** |
| Tune, right octave | 50 | 82 | 82 |
| Key | 10 of 10 | 9 of 10 | 10 of 10 |

(One run; nothing was tuned on these songs. Two later changes, for speed and to
stop counting where a song has died away, gave the same within one percent.) On
26 other songs, on which `sound_look` was built and of which Codex knew eight:
beats 80, 97, 97; bars 73, 97, 97; chords 86, 90, 95; bass 89, 93, 95; tune 66,
94, 95.

On the owner's two songs, where nobody has the true notes, all three agree:

| | Claude | Codex | `sound_look` |
|---|---|---|---|
| Recording from a video: beats a minute, first bar | 118.00, 2.97 s | 118.00, 2.97 s | 118.03, 2.98 s |
| its key, and where the off-beat lies | Eb major, 0.65 | Eb major, 0.66 | Eb major, 0.65 |
| its loudness and range | -6.9 LUFS, 6.1 | -6.9 LUFS, 6.1 | -6.9 LUFS, 6 |
| Song made by an AI: beats a minute, first bar | 133.74, 0.53 s | 133.79, 0.59 s | 133.73, 0.54 s |
| its key, and where the off-beat lies | F minor, 0.50 | F minor, 0.50 | F minor, 0.50 |
| its loudness, range and true peak | -14.7, 4.5, -0.3 | -14.7, 4.5, -0.3 | -14.7, 4.5, -0.3 |

A chord sheet of the recording that people wrote down gives the same key, bar
and four chords (Eb, Bb, Cm, Ab). An agent gets all this from one call instead
of writing 1,700 lines first.

What was taken over. From Codex: both channels instead of one (what stands in
the middle is mostly the tune), one table of all notes over time in which
natural overtones do not count, the sound that is always there under a chord
taken away before the tune is looked for, and a chord that returns speaking for
itself. From Claude: for each part, on how many of its beats a low sound
strikes. What stays open: the choice between a tempo and its double when both
fit (two of the ten; `bpm` settles it), and quick chords over a walking bass.

A sound without music must not be given a tempo or a key: speech, rain, steps,
typing and hum get neither; a ticking clock gets a tempo and no key.

### Sounds with one known fault

| Made with | Found |
|---|---|
| steady tones of 27.5 to 9,876.5 Hz | the same, to 0.005 Hz |
| hum of 50 and 60 Hz | 50 and 60 Hz, -48.8 and -49.1 dBFS |
| noise at -40 dBFS | quietest -40.1 |
| an offset of 3 % | 3 % |
| a room that rings 0.3 and 0.8 s; dry | 0.39 and 0.93 s; 0.06 |
| frequencies cut off at 11,025 Hz | 10,869 Hz |
| left and right opposite | alike -100 %, 25.6 dB quieter in mono |

The test that asks through both providers found a flaw here on 2026-12-27: a
tone of exactly 440 Hz was read as 439.9, its hard end was listed as something
that begins, and its middle of frequencies was said to be 523 Hz. Now the place
between two steps is worked out exactly, from the looks that lie wholly in the
sound; what ends does not begin; and the middle is that of the usual moment,
which an edge does not pull away.

### Following a point

A pen of known path in five films, 122 to 188 frames, at 1080p. Pixels between
the found and the true tip; hidden: the tip is never seen and worked out from
the barrel.

| Film | mean | half are under | 95 % under | worst |
|---|---|---|---|---|
| pen | 0.49 | 0.33 | 0.95 | 6.6 |
| several pens | 0.34 | 0.28 | 0.62 | 3.9 |
| hidden tip | 0.54 | 0.51 | 1.13 | 3.0 |
| hidden tip, camera zooming | 1.82 | 1.56 | 4.40 | 5.0 |
| pen, camera zooming | 0.56 | 0.41 | 1.29 | 7.0 |

Codex, asked on 2026-12-26 to follow the first and third film with scripts of
its own (28 min, 74 commands): 0.15 px on average, better than ours. It fits
the page first, then place and smear of a stiff pen together, and uses the
finished ink as a second witness. Its number counts the end of a movement, ours
the middle of the exposure; the rest of the difference is real. Open: the ink
as a witness here too.

Many points at once, against OpenCV's (Lucas and Kanade, checked forwards and
backwards):

| Film | ours: half under, 95 % under, more than 1 px off | OpenCV |
|---|---|---|
| walk through a room | 0.12 px, 1.2 px, 5.5 % | 0.45 px, 33 px, 33 % |
| half round a thing | 0.11 px, 1.0 px, 5.0 % | 0.85 px, 50 px, 46 % |
| turning on a tripod | 0.10 px, 0.4 px, 0.5 % | 0.34 px, 1.3 px, 9 % |
| only a floor | 0.17 px, 0.7 px, 3.2 % | 0.77 px, 4.6 px, 42 % |

### The camera

| Film | lens off | turn off, mean | path off | a pinned thing slides, 95 % under |
|---|---|---|---|---|
| walk | 0.01 % | 0.005° | 0.01 % | 0.11 px |
| half round | 0.04 % | 0.014° | 0.00 % | 0.08 px |
| tripod | 0.00 % | 0.000° | none | 0.03 px |
| only a floor | 0.08 % | 0.009° | 0.03 % | 0.13 px |
| zooming | 0.03 % | 0.007° | 0.02 % | 0.03 px |

The files for Blender were opened in Blender 5.3: the same places within 0.03
px. A shaken anime shot held still: the ground trembled by 68 px from frame to
frame, afterwards by 0.16 px; the 12 frames of a smear in which there is nothing
to follow are named.

### Cutting out: the practice loop (M28)

Full figure, hair and single hairs of five short pieces the owner chose, and
one filmed clip; made-up hair for the numbers. Of 60 made-up hairs 75 % were
found, 0.13 px off, and 90 % of those found were real; of 150 hairs 82 %, 0.18
px off, 97 % real. What went wrong and what was changed, in order:

1. A shaken shot was lost: the whole picture is searched first, at an eighth of
   its size.
2. A flat patch of hair went to the ground: the movement comes from the clear
   places and is shared.
3. Drift: every frame is compared with the key frames, not with the last one.
4. Skin between locks of a fringe closed up: opened again by its colour.
5. Loose hairs were cut off: they are found as lines, taken away, and looked
   for again, three rounds, in whichever mix of red, green, blue and light they
   stand out most.
6. A fold of cloth, a hook, a line inside the thing were taken for hairs: none
   inside the thing counts, and a hair is thin, stiff and even.
7. Strands flickered: a hair that was followed keeps its shape, width and
   colour.
8. A lit sleeve and a shaded place were cut wrong: each is compared with the
   ground right beside it, and says less where that looks alike.
9. Outlines ran on over a cut: they stay in their shot, by a new cut finder.
10. 104 s for 40 frames became 48 s.
11. A mark on the ground in the thing's own colour stuck to it as an island: what
    was not there in the frames before, and is there in the ground, goes.
12. Films whose size does not divide evenly stopped the tool: the last column and
    row are carried on. Found by a run of all tools over odd sizes and kinds of
    files (17 × 9 pixels, one frame, no sound), which is kept clean since.
13. A stroke that says "this belongs to it" took only a piece of an even part:
    now it takes along all that hangs together with it in the same colours.

Open: fast hands need a second outline; smear at the edge is not widened yet.
