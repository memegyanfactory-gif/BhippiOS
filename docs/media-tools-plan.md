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

Owner, 2026-12-27 in the evening, with a picture from Claude's app (a film
frame, beside it a heat map of where the clip flickers, below it the three worst
places enlarged in three frames each): "see this too it might be generating heat
map like this for images too see this also, so it can use these techniques and
even like depth maps if possible" → M39, M40, M41. And with a second one (18
takes of a laugh on one sheet: frequencies, loudness, the same seconds): "see
this claude did something can we do this too?" → M42. About the depth model:
"can you not like build our own depth map thingy in Rust so it can be used by
every one, and it should be very small" → built in, 17.9 MB (M41). And: "can we
somehow improve our roto with depth map too so hair and everything is good [...]
these tools that AI made they use it according to their need, like in here they
saw the voice, the hahaha, and according to it they adjusted the mouth of the
character. If AI wanted to use them in Bhippi like any tool can it use it
properly?" → M43, M44.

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
| Many takes of a voice on one sheet, the same seconds for all, with pitch, range, loudness and where the voice begins and ends, to choose one (`pick.py`) | 27 Dec | `sound_look` with several files (M42) |
| Where a clip flickers though nothing moves there: a heat map over all its frames, the worst places enlarged, one number to get under (`flick.py`) | 27 Dec | `motion_look`, view `flicker` (M39) |
| How far away each place is, guessed from one picture, for lens blur, haze and flicker taken out along the camera's way (`prep.py`, `steady.py`, `air.py`) | 27 Dec | `depth_map` (M41); **flicker taken out is missing → M31** |
| A drawing program of its own for one figure: shapes shown only inside others, pen lines, a mouth and eyes that change shape, hair on springs, its shadow on the face (`rig.py`, 27 KB; in Bhippi, M44) | 28 Dec | `draw_run` (M45) |
| Where each "ha" begins and ends, how far a mouth is open in every frame, and whether it goes with the sound in the end (M44) | 28 Dec | `sound_look` with `fps`, `motion_look` view `lips` (M45) |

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
      Done on 2026-12-28 for a mouth: `motion_look`, view `lips`, up to 96 frames
      with their bars (`films::a_mouth_is_held_against_the_voice_of_its_film`).
      Open: picture, mask and result side by side.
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
- [x] **M39** Where a film flickers: a heat map over all its frames of what
      movement does not explain, the worst places enlarged from the frame
      before, itself and the next, and two numbers (the whole picture, the worst
      place) that say whether it looks calm. A view of `motion_look`.
      Evidence (2026-12-27):
      `motion::flicker_is_found_where_it_is_and_movement_is_none`,
      `flow::tests`; on the very frames of Claude's own heat map it marks the
      same three places (§5, "What flickers"), looked at.
- [x] **M40** One picture in heat colours in `picture_look`: how light each place
      is, how sharp, how grainy; two pictures: the worst places enlarged.
      Evidence (2026-12-27): `pictures::heat_shows_what_the_eye_misses`,
      `hot::tests`; two patches hidden in a painted room jump out, looked at.
- [x] **M41** `depth_map`: how far away each place of a picture or film is,
      guessed on this PC by a free model (Depth Anything V2 Small, Apache 2.0)
      reckoned in Rust, or taken from a depth map that is there; steady from
      frame to frame; near and far as numbers, metres when two distances are
      known; and what it is good for: lens blur with a focus, haze, layers from
      near to far, a depth picture for picture makers. The model comes with
      Bhippi (17.9 MB, `crates/bhippi-media/data`): nothing is downloaded.
      Evidence (2026-12-27): `guess::tests` (the same answers as the original
      network), `depth::` (five tests against rooms whose distances are known
      and against how light behaves), §5 "How near things are"; looked at on
      pieces of anime, a painted room and a classroom. A Claude and a Codex
      stand-in get the same answers over Bhippi's own server:
      `media_tools::both_see_how_near_things_are_and_compare_takes`.
- [x] **M42** Many takes on one sheet in `sound_look`: frequencies and loudness
      of up to 24 sounds with the same seconds and the same colours, and for
      each: how long, where it begins and ends, its syllables or strokes and
      their rhythm, pitch and range, loudness, noise before or after it, so that
      a take is chosen by eye and by number.
      Evidence (2026-12-27):
      `sound::many_takes_lie_on_one_sheet_with_their_numbers`; the 18 laughs of
      Claude's own sheet, looked at (§5, "Many takes"); the two stand-ins as in
      M41. One voice by itself: view `pitch` says when each syllable is loudest,
      for a mouth that goes with it.
- [ ] **M43** Depth helps `roto`: where a thing and what lies behind it look
      alike, the step in distance is a witness for the edge. Tried on the
      practice pieces of M28 with and without it; kept only where the numbers get
      better. Single hairs are too fine for a depth map and stay with the strand
      finder.
- [x] **M44** A whole job done in Bhippi by a provider's agent with these tools,
      as Claude did it in its own app: several takes of a laugh, the one that
      fits chosen by its syllables, a mouth that opens on each of them, the clip
      checked for flicker. What the agent stumbles over is mended. Needs the
      owner's yes: it runs on their account. (Yes given on 2026-12-28.)
      Evidence (2026-12-28): the job done twice in a real chat of Bhippi by
      Claude Code, before and after the mending, with the ignored test
      `job_live::a_whole_job_in_a_chat` (§5, "A whole job in Bhippi").
- [x] **M45** What the agent of M44 had to build for itself, because our tools
      lacked it. It wrote a drawing program of its own (27 KB of Python) for the
      laughing boy, "because the drawing tool can't clip shadows inside shapes".
  - [x] `draw_run`: layers that show only inside others (an iris, a shadow on a
        sleeve), and shapes painted only on what their layer already shows.
        (`alive::a_layer_shows_only_inside_others_and_leaves_their_rim_alone`,
        `a_shape_is_painted_only_on_what_its_layer_shows`)
  - [x] `draw_run`: shadows, the outline of other layers in one colour that goes
        wherever they go (hair on a face), hard or soft.
        (`alive::a_shadow_goes_wherever_what_throws_it_goes`)
  - [x] `draw_run`: pen lines whose width changes from start to end.
        (`alive::a_pen_line_is_as_wide_as_it_is_told`)
  - [x] `draw_run`: a drawing that becomes another one by numbers (a mouth, an
        eye), parts that bend, and hair or cloth that swings after what it hangs
        on; a mirrored copy of a layer for the other eye.
        (`alive::a_mouth_opens_by_numbers`,
        `a_part_bends_little_at_its_root_and_fully_at_its_tip`,
        `what_hangs_swings_after_and_comes_to_rest`,
        `the_other_eye_is_a_mirrored_copy`)
  - [x] `draw_run`: the frames written as a film with sound, and long clips
        without a sheet of a thousand megapixels.
        (`films::a_drawing_becomes_a_film_with_its_sound`,
        `draw_tools::tests::a_drawing_becomes_a_film_with_sound`)
  - [x] `sound_look`: where every syllable begins and ends, and how far a mouth
        is open in every frame of a film.
        (`sound::a_mouth_opens_on_every_syllable`)
  - [x] A whole path is understood by `draw_run` as it is by the other tools.
        (`agent::tests::a_whole_path_inside_the_project_is_understood`)

  Seen in the first try as well, and mended: answers of `draw_run` are a line
  for each thing instead of a page, a mistake names the line of the list it is
  in, notes in a list are kept, a .png of someone else is not written over, a
  part with a single pose or a joint beside its drawing is named.

  What it still wrote a script for in the second try, now built in as well:
  - [x] The drawing reference came cut in two, as an answer holds 16,000
        letters: how to draw is topic `drawing`, every setting
        `drawing_commands`. (`docs::tests::the_drawing_reference_is_whole_in_two_answers`)
  - [x] One place of several frames beside each other: `frames` with `area`.
        (`drawing::tests::some_frames_are_shown_beside_each_other`)
  - [x] The other half of a jacket: `mirror` on a shape, about any line.
        (`alive::a_shape_is_drawn_with_its_other_half`,
        `a_copy_is_mirrored_about_any_line_with_all_it_becomes`)
  - [x] Keys at uneven times (`frames`), the same movement for several layers in
        one line, an empty layer that carries a whole face.
        (`alive::keys_lie_where_they_are_said_and_several_parts_move_alike`)
  - [x] Hair left and right that opens when the head drops: `flare`.
        (`alive::hair_beside_the_head_opens_when_the_head_drops`)
  - [x] Whether the mouth in the finished film goes with its sound, syllable by
        syllable: `motion_look`, view `lips`; when the head moves, something on
        the face is followed (`track`). Tried on 14 spoken shots of a finished
        anime (§5, "Mouth against voice"); on filmed mouths `[unverified]`.
        (`films::a_mouth_is_held_against_the_voice_of_its_film`, `lips::tests`)
  - [x] Films in the colours players expect. Ours carried no word about them, and
        HD players showed them up to 15 of 255 steps off, now 2.
        (`films::a_drawing_becomes_a_film_with_its_sound`)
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
- [ ] Depth as a witness (M43): where a thing and what lies behind it have the
  same colours, the step in distance says where the edge is

### Depth and looking by heat (`depth_map`, `motion_look`, `picture_look`)

- [x] How far away each place is, from one picture; from a film without
  flicker (`depth::distances_in_a_known_hall_come_out_in_metres`,
  `a_film_is_calmer_than_its_frames_and_can_be_blurred`, §5)
- [x] Depth maps of other programs read (gray pictures or films), and written
  with 8 and 16 bits (`depth::a_map_of_another_program_blurs_as_a_lens_does`,
  the film test above)
- [ ] Depth as .exr, as Blender writes it with full exactness
- [x] Distances in metres from two known ones (the test of the hall)
- [x] Lens blur as a real lens makes it, focus on a place, also in a film (the
  tests above; looked at on anime)
- [ ] The focus of a film following a thing, or set anew for every shot
- [x] Haze by distance (`depth::haze_layers_and_a_move_keep_to_the_map`; looked
  at on 60 frames of anime)
- [x] The depth model built in, so that it works on every PC. Owner, 2026-12-27:
  "so what if my system doesn't have the model for depth, then still can it do
  it" and "build our own [...] in Rust [...] very small": the network is reckoned
  in our own Rust, and what it has learned (Depth Anything V2 Small, Apache 2.0)
  is packed from 99 to 17.9 MB
  (`guess::tests::it_sees_what_the_original_sees`, §5)
- [x] A picture cut into layers from near to far, what lies behind filled in;
  laid on each other they are the picture again (the test of the haze; §5)
- [x] A small camera move out of one still picture (the same test; a long one
  in several calls, `depth::tests::a_long_move_goes_on_where_it_stopped`)
- [ ] Depth measured from a camera that moves (from `camera_track`), in true
  proportions
- [x] Heat map of where a film flickers, the worst places enlarged, with
  numbers (M39)
- [x] False colours for light, sharpness and grain, as cameras show them (M40)
- [ ] Flicker taken out along the movement (M31)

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
- [x] Many takes on one sheet with the same seconds; the syllables of each,
  their rhythm, pitch, loudness, and what is heard before and after them
  (`sound::many_takes_lie_on_one_sheet_with_their_numbers`, §5)
- [x] How far a mouth is open in every frame for a voice, and in a finished film
  whether it comes with the sound, early or late, in ms
  (`sound::a_mouth_opens_on_every_syllable`,
  `films::a_mouth_is_held_against_the_voice_of_its_film`, §5)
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
- [x] Lines of any width, swelling and thinning out as from a pen
  (`alive::a_pen_line_is_as_wide_as_it_is_told`)
- [ ] Dashed lines, square ends
- [x] Colours that run; shadows of layers, hard or soft
  (`alive::a_shadow_goes_wherever_what_throws_it_goes`)
- [ ] Glow, blur
- [x] Layers shown only inside others, shapes only on what is there
  (`alive::a_layer_shows_only_inside_others_and_leaves_their_rim_alone`,
  `alive::a_shape_is_painted_only_on_what_its_layer_shows`)
- [ ] Shapes joined and cut out of each other
- [x] Shapes that become others by numbers, parts that bend, hair that swings by
  itself (`alive::a_mouth_opens_by_numbers`,
  `alive::a_part_bends_little_at_its_root_and_fully_at_its_tip`,
  `alive::what_hangs_swings_after_and_comes_to_rest`)
- [x] Keys at any frame, the way between them smooth and never past a key
  (`alive::keys_lie_where_they_are_said_and_several_parts_move_alike`)
- [ ] Held drawings, on twos and threes; keys that ease in, ease out or hold
- [ ] A camera over the drawing: pan, zoom, turn, shake; nearer layers move more
- [ ] Words in fonts, also along a curve
- [x] Layers with blends, order, copies, mirrored copies
  (`alive::the_other_eye_is_a_mirrored_copy`)
- [ ] Copies in rows and rings
- [x] A film with its sound out of a drawing
  (`films::a_drawing_becomes_a_film_with_its_sound`)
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

### A whole job in Bhippi (M44, 2026-12-28)

An AI (Claude Code, model Opus, middle effort) got this in a real chat of
Bhippi: six recordings of a laugh; choose the one that fits a boy of about 16
who laughs hard, draw him in anime style and make the film with the laugh, the
mouth open on every "ha". The same words both times; the second time it was told
nothing of what had been mended in between.

| | First try | Second try |
|---|---|---|
| Until it was done | about 23 min | 10 min 21 s |
| Until the first film | 930 s | 545 s |
| Tokens it wrote | 84,816 | 39,081 |
| Drawn with | a program it wrote itself (27 KB of Python), "because the drawing tool can't clip shadows inside shapes" | `draw_run` alone: 268 lines, 50 layers, 15 that change shape |
| Our tools it called by itself | 6 kinds; `draw_run` given up | 5 kinds; `draw_run` 10 times |
| Its choice among the recordings | by measured syllables | by measured syllables, all six |
| Syllables on which the mouth opens (`motion_look`, view `lips`) | 8 of 8 | 8 of 8 |
| Mouth against sound, on average | 2 ms before | 9 ms before |
| By eye | fair: hair like a helmet, long neck | a boy as in an anime: eyes that squeeze shut, locks with their shadow on the face, clean lines, no flicker seen |

Nobody has listened to either film but by numbers; an AI cannot hear. The owner
judges how it sounds and whether they like it.

### Mouth against voice (M45, 2026-12-28)

`motion_look`, view `lips`, on 14 spoken shots of a finished anime episode, 1.9
to 5.2 s long, 1080p, 24 fps, music under the voice; one check takes 1.3 to 5.1
s. The place of the mouth was given by hand, and in five shots the nose or the
hair was followed. Each result was held against the frames by eye.

| What is seen | Shots | What the tool says |
|---|---|---|
| A mouth that speaks: the camera moves in, the head tilts, lies on its side, is very small, fills the picture | 5 | it opens on 58 of 58 syllables, 0 to 22 ms off |
| A still drawing while an inner voice speaks | 3 | "Nothing opens in this area" |
| A mouth that does not follow the words: a grin, one that opens once and stays open, a laugh and a shout that stay open, one that trembles, a flickering scream | 6 | it "hardly goes with the voice", and no time is given |

The five that speak once more, with the sound moved by 125 ms (3 frames) both
ways: found as 103 to 138 ms, always the right way round.

The first version of this check was wrong here: it took a shade over the skin
for a wide open mouth, and a narrow one with teeth for wider than an open one.
Which frames show the mouth shut is now guessed in two ways, and the voice
decides between them; only frames in which somebody speaks count for that. In
300 made-up sentences after which the mouth stays open it chose the right one
300 times.

What it cannot tell: when a mouth is never shut in the part that is looked at,
its least open frame counts as shut; the picture under the numbers shows it.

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

### How near things are (M41)

Our own reckoning against the original network in Python, with all of its 99 MB:
0.000003 off on average (values from 0 to 11). One picture takes 2.6 s on three
threads of the processor, the original 10.8 s on four.

| Learned numbers | Size | Off the full ones, in % of the range | Distances in a made-up room, middle and mean error |
|---|---|---|---|
| all of them | 99 MB | 0 | 2.2 %, 2.9 % |
| five bits each, as built in | 17.9 MB | 0.5 to 0.8; six other pictures 0.2 to 2.4, one nearly black face 7.6 | 2.1 %, 2.8 % |
| four bits each | 14.8 MB | not measured | 2.8 %, 4.2 %: too weak |

A walk of 40 frames through that room, looked at quickly (378 pixels): each frame
by itself changes by 0.46 % of the range from one to the next beyond what the
movement explains, as written 0.21 %. Its distances are 3.5 % off in the middle,
4.5 % on average (one by one 3.2 and 4.3 %).

Laid onto the picture's own edges the map is 3.4 % off within three pixels of a
step (before 4.0 %). A room and a classroom cut into three layers and laid
together again differ from the picture by 0.01 levels of 255 on average; 0.02 %
of the pixels by more than three.

A camera move of 48 pictures of 1664 × 928 takes 12 s, the look at the picture
among it (49 s at first, the pictures the same to the last pixel): it begins to
search where something is, and frames are packed in 27 ms instead of 607 at the
same size. That packing serves every tool that writes a folder of frames. A
longer move, or one in 4K, goes on with the next call
(`depth::tests::a_long_move_goes_on_where_it_stopped`).

The movement of every pixel between two frames (`flow`), which the film and the
flicker map need, against OpenCV's DIS, half under / mean, in pixels:

| | ours | DIS |
|---|---|---|
| the camera turns | 0.10 / 0.16 | 0.11 / 0.15 |
| it comes nearer | 0.11 / 0.16 | 0.15 / 0.21 |
| things in front | 0.11 / 0.30 | 0.14 / 0.38 |
| fast, 38 pixels | 0.11 / 0.78 | 0.12 / 1.15 |
| thin strips | 0.06 / 0.24 | 0.07 / 0.35 |

Not good: a face in the dark; what is painted on a wall is taken for real; a cut
by distance goes through whatever reaches across it.

### What flickers (M39)

Clips of 24 frames, 960 by 540, whose flicker is known; in levels of 255:

| Clip | mean | worst place | found |
|---|---|---|---|
| the camera moves, nothing flickers | 0.12 | 0.4 | |
| two places boil, by 9 and by 3 levels up and down | 0.42 | 18 | both, 18 and 6, in the right frames |
| one patch drawn anew | 0.26 | 11.8 | place and frame |
| a thing passes in front | 0.11 | 2.2 | no false alarm |
| a lamp goes down | 0.12 | 0.6 | no false alarm |
| grain of 4 levels | 1.46 | 2.4 | |

The seven frames of Claude's own heat map: ours marks the same three places, 5.3
at the worst (its way 12.5, as it counts what movement explains too), in 5 s.

### Many takes (M42)

The 18 takes of a laugh that Claude laid on one sheet, in 0.6 s: 8 syllables in
the take it chose "with eight clear HAs"; the pure laughs agree with what one
counts on the picture. Twelve spoken texts whose syllables are known: 412 of 432
found, each text 6 % off on average (in quick speech some run together).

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
