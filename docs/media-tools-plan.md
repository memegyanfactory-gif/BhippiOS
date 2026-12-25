# Media tools for agents

Owner, 2026-12-25 (voice), about the tools an AI made for itself while making
anime: "I'm not saying like a proper pipeline or something for specifically
creating this, but all the tools that are required to make this app should
have them."

So: separate, general tools. No fixed anime pipeline, no forced order. Each
tool is useful by itself (a game, a video, a poster, an anime) and works the
same for every provider. Built after the characters (G3.47 in
`game-engine-plan.md`), unless the owner says otherwise.

Where the ideas come from: the owner's own `/director` skill and Manga VOX.
Rewrite in Rust inside Bhippi; do not ship those scripts or their fixed paths.

Already there: `app_run_headless` (ffmpeg, ffprobe, ImageMagick, Blender on
the CPU), `video_frames`, `picture_check`, `picture_compare`,
`reference_image`, `draw_run`, `character_make`.

## Tasks

- [ ] **M1** Contact sheet: many pictures or video moments on one labelled
  picture, beside their references.
- [ ] **M2** Motion view: the path of everything that moves in a clip,
  coloured by time, so frozen, jumping or spinning things are seen.
- [ ] **M3** Make a picture from words and reference pictures, through what
  the user has (ComfyUI on this PC, or a signed-in provider). Ask before
  pictures leave the PC or use an account's allowance.
- [ ] **M4** Key poses: draw the next pose from an earlier picture, and flip
  or onion-skin through the poses before any video is made.
- [ ] **M5** Make a clip from key pictures pinned at frame numbers, through
  ComfyUI. One job at a time, 200 W limit, with progress and Stop.
- [ ] **M6** Finish a clip: camera moves and shake, take out a drift, wind in
  chosen areas, mouth shapes and blinks in time with a voice, hold a pose.
- [ ] **M7** Voice and sound: speak a line with a local voice, mix, and show
  loudness over time.
- [ ] **M8** Cut: join clips, pictures, sound, titles and subtitles from a
  simple list, with a quick draft.
- [ ] **M9** Board: pictures and clips the user or the agent has approved are
  kept, and never made again unless asked.
- [ ] **M10** One short guide for every provider: which tool for what, and how
  to look at a picture for wrong hands, objects, sizes and faces.
- [ ] **M11** Tests with stand-in providers, fmt, clippy, smoke. New screens
  looked at.
