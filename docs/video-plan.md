# Video section — plan

**Status (2026-12-28): in the app are looking at videos inside Files (VE1), the Video panel with everything for editing by hand (VE2), export (VE3), and the agents' tools with their
pointers and the chat beside it (VE4). Crates: `bhippi-video`, `bhippi-film`, `bhippi-video-ui`, `bhippi-video-tools`. Next: the rest of text and sound (VE5, VE7), the Kit (VE6), 3D (VE8). §18.0 counts.**
Written 2026-12-26. Mockup: [`docs/video/index.html`](video/index.html) (open it in a browser; in Edge or Chrome it also writes real MP4 files).
Pictures of it: [`docs/video/img/`](video/img/).
The owner looked at the mockup and gave the go-ahead on 2026-12-27 ("go move forward and do whatever you want"). Being built: see §18.
The mockup really works: it plays, cuts, mixes sound, runs code effects on the graphics card and writes real MP4 and GIF
files in Edge or Chrome. Only the AI in it is a script. What was measured in it is in §20 and says so.

Read with: `docs/game-engine-plan.md` (§5.3 frame transport, §5.6 load limit, §6 AI contract, §15 licences),
`docs/media-tools-plan.md` (its M8 "Cut" is done here), `docs/ui-mix-plan.md` (the look), `AGENTS.md` rule 11.

Checkboxes: `- [ ]` not done, `- [x]` done with evidence written after it.

---

## 0. Rules for whoever builds this

The engine plan's §0.1 rules hold here too. The ones that matter most for this work:

1. **This file is the source of truth.** Missing from here? Add it here first, then build it.
2. **One task at a time**, tests with the feature, evidence after every tick.
3. **Never invent** crates, APIs or results. Unsure: write `[unverified]` and add it to §19.
4. **Nothing copyleft is linked in.** FFmpeg may only ever run as a separate program (§21).
5. **The mouse and the AI use the same commands.** If a button does something no command can do, it is a bug.
6. **Smooth first.** A change that breaks a budget in §16 fails like a failing test.
7. **Nothing moves, nothing runs.** Paused and untouched means 0% CPU and GPU, and no redraws.
8. **The machine's limits**: CPU for exports and editing copies by default, GPU under 200 W, builds with
   `CARGO_BUILD_JOBS=3`, caches never on drive C unless the project itself is there.
9. **The mockup is the target look.** Where the app cannot do something the mockup shows, say so in §19.
10. Same commit as the work: tick the box, update `docs/mac-plan.md` §1 and §10, `cargo xtask codemap`.
11. **Tools are offered, never forced** (owner, 2026-12-28). No text an agent gets says that it must use them, in which order, or that a check has to pass. Its own
    scripts, code, FFmpeg or Blender are as good, and whatever it makes that way can go on the timeline. Only the user's files and the work of others are protected.

---

## 1. What we are building

A video editor inside Bhippi: a clean preview, a real timeline and a library of finished parts. The user's AI
agents edit in it with pointers you can see, several at once, and the user can take over at any moment by hand.

### 1.1 The owner's goals (register)

| # | In the owner's words (2026-12-26) | Where |
|---|---|---|
| O1 | "whenever a user tries to make a video in my app, it should refer to that" | §13.1, VE4.8 |
| O2 | "giving the AI a timeline, so it could add things … and a full control to use that timeline" | §6, §13 |
| O3 | "a clean preview window, a clean timeline" | §14.2, §14.3 |
| O4 | "people can look video inside the file section too … like how they are shown in Premiere Pro or After Effects" | §14.7 |
| O5 | "the file section shows all the relevant videos that the user has made … visually very nice" | §14.6 |
| O6 | "the AI should have all the tools to do everything" | §6, §13.2 |
| O7 | "visually it should show like mouse is moving and editing the timeline" | §13.4 |
| O8 | "Multiple mouse can come … multiple agents working on separate videos like in the same timeline" | §13.5 |
| O9 | "export in whatever resolution he wants, like portrait, landscape, 1:1, 19:6, 16:9, whatever" | §15 |
| O10 | "a proper system inside, so AI doesn't need to create everything from scratch again and again … really important" | §12 |
| O11 | "the timeline should be very smooth. When scrubbing … Zooming in, zooming out" | §7, §16 |
| O12 | "play button. It should be centered" | §14.2 |
| O13 | "there should be like a audio button" | §9, §14.2 |
| O14 | "if the AI thinks to add subtitles, then it should be properly in layers, how it is in Premiere Pro" | §10, §14.3 |
| O15 | "if the user wants to edit inside it, he can manually edit too" | §14 |
| O16 | "it should have every effects and everything" | §8 |
| O17 | "we have a 3D engine … it can use that … or if the AI chooses to create 3D from Blender, then they can do that too" | §11 |
| O18 | "very good, very clean, very minimalistic" | §14.1 |
| O19 | "First make a plan … you have to show me the UI in an HTML file" | this file and the mockup |
| O20 | "it should have everything so it helps you … whatever you may need in terms of tools, make it here so you can use it and do things faster, like 100X faster than if you don't have those tools" | §6, §13.2, §13.6, §13.7, VE4 |
| O21 | "make sure the side chat panel is actual chat … same to same" | §14.10, VE4.19 |
| O22 | "add like so user can annotate and draw on the preview so giving feedbacks is easy … visually too it looks nice and clean" | §14.11, D19, VE4.20 |
| O23 | "according to the project the panels should open … the panels automatically adjust and opens up … very dynamic" | §13.8, D20, VE4.21 |
| O24 | "is this like code or something … like how like hyperframes" and "if AI wants to make a clip or an effect or a layer … it can create that in code and it should show … like in layer" | §1.4, §8.1, D18, VE5.13 to VE5.17 |
| O25 | "it can be infinity layers in text, in music, sfx, in video or whatever and it never hangs … export is fast very fast and … preview is never slow" | §7.1, §15.1, §16, D22, D25, VE2.15, VE3.8 |
| O26 | "you can do things inside comps right so the main comp is clean and good" | §14.12, D21, VE2.16 |
| O27 | "user or AI can open and close comps and it should show like a tab in the timeline … the tabs of the comps should be scrollable if needed and smart" | §14.12, VE2.17 |
| O28 | "when a user deletes a layer make a good simple effect but nice for eyes … like disintegrate" | §14.13, D23, VE2.18 |
| O29 | "add a toggle to hide timeline so either user can hide it or if there is small space … it can be auto hidden and everything looks clean and good" | §14.14, D24, VE2.19 |
| O30 | "Go in a QA loop … as perfect as you can" | §17: every phase ends with a full round that turns up nothing new |
| O31 | "Make sure you keep space for AI to do its own thing too … that's the main thing. We're not like forcing it to use these tools. We are just suggesting them" (2026-12-28) | §0 rule 11, §13.1, D12 |
| O32 | "People don't need to scroll from left to right. They just need to go from up to down" (2026-12-28, code areas) | §14.15, VE10.1 |
| O33 | "whenever a user makes it, it automatically gets saved. The full video project and everything" (2026-12-28) | §5, VE10.2 |
| O34 | "make it compact so it doesn't use that much storage" (2026-12-28) | §7 point 1, §20, VE10.3 |
| O35 | "Make sure currently it is muted so I do not get disturbed" (2026-12-28, test runs) | §17, VE10.4 |
| O36 | "make the preview like good quality so whatever happens it stays like good viewing quality and somehow is super fast … so fluid the scrubbing of timeline is so good" (2026-12-28) | §7.2, D7, VE10.5 to VE10.8 |
| O37 | "make the export faster very fast" (2026-12-28) | §15.2, D7, VE10.9 |
| O38 | "make sure it can export any thing and in any output like mp3 mp4 avi mkv mov or so on … import any format and view them" (2026-12-28) | §15.3, VE10.10, VE10.11 |
| O39 | "test like 4k videos and do a proper edit on it make it very detailed, so you can improve on it … a proper stress test" (2026-12-28) | §17, §20, VE10.12 |

"19:6" is taken as said: **any ratio can be typed**. If 9:16 or 21:9 was meant, both are one click.

### 1.2 Honest scale

Premiere Pro and After Effects are decades of work by large teams. Bhippi will not have everything they have, and
this file never claims it. What it can do better: agents that really edit, a clean pane beside the chat, 3D shots
from its own engine, and parts that are reused instead of made again.

First releases: cutting, layers, titles, subtitles, transitions, keyframes, colour, common effects, sound mixing,
any export size. **Not** in the first releases, each with a place in §18 "Later": several cameras in sync, node
compositing, 3D camera tracking, HDR mastering, other makers' plug-ins, optical-flow slow motion.

### 1.3 What already exists and is reused

| Need | Already in the app | Used for |
|---|---|---|
| Frames from another process to a pane | `crates/bhippi-engine/src/frames.rs` (lock-free triple buffer in shared memory) | the preview picture |
| Load limit | `crates/bhippi-governor` (Windows job objects) | the editor and export processes |
| GPU renderer | `wgpu` 31 in `bhippi-engine` | 3D shots, effects written by agents |
| 3D scenes, cameras, particles | `bhippi-engine`, `bhippi-player` (headless, exact frame stepping) | 3D shots |
| Drawings, sprites, vector shapes | `bhippi-draw`, `tiny-skia` | drawn titles, stickers |
| Text shaping | `fontdb`, `rustybuzz`, `unicode-bidi`, `zeno` and `tiny-skia`, all in the tree already (`draw/words`) | titles, subtitles |
| Sound: decode, waves, playing | `symphonia`, `kira`, `cpal`; `bhippi-game/src/{waves,listen}.rs` | sound tracks, waveforms |
| Speech to text | `bhippi-voice` (local Whisper, Deepgram with the user's key) | subtitles |
| Text to speech | `bhippi-voice/src/tts.rs` (Windows voices, Deepgram) | narration |
| Looking at a clip | MCP tool `video_frames` (FFmpeg as a program) | stays for loose files |
| Chat video player | `bhippi-ui/src/chat_view/media.rs` | stays; later uses the new reader |
| File viewers | `files.rs::ShownView`, `file_view.rs` | gets a Video viewer beside Model, Picture, Graph, Drawing |
| "What was made shows up" | `workspace/previews.rs` | opens the Video pane when an agent made a video |
| Commands as text, dry run, "did you mean" | `bhippi-draw/src/args.rs`, `bhippi-geom::command` | the video commands |
| Command lists and tools listed only when needed | `bhippi-mcp/src/more_tools.rs` | keeps other chats' token cost at zero |
| The owner's anime cuts | `/director` skill's `film.json` (shots, voice, music, hits) | opened as a real timeline (VE8.7) |
| A pane that opens after a turn | `workspace/previews.rs` (`to_open`: Game and Mobile, once per folder, at the **end** of a turn) | widened by §13.8: at the start of the work, and for Video |
| Which pane a tool call belongs to | `workspace/panels.rs` (the list from `game_play`, `mobile_tap`, `browser_click` … to a pane) | the `video_*` tools join it |
| A browser engine | `crates/bhippi-browser` (WebView2 through `wry`) | one way to draw code clips (§8.1) `[unverified]` |
| Checking shader text | `naga` (it comes with `wgpu`) | effects written in code (§8.1) |

### 1.4 Is a video code here? Yes, and a timeline too

The owner asked whether this is "like code … like HyperFrames". HyperFrames is HeyGen's open-source tool (Apache 2.0). In it the AI
writes a **web page**: every part has a start and a length in its HTML, movement mostly with GSAP. A Chrome without a window then goes
through the page picture by picture and FFmpeg makes the file. It has a browser editor with a timeline as well, marked "evolving"
in its own docs (all read 2026-12-26, links in §24).

| | HyperFrames | Bhippi's video section |
|---|---|---|
| What a video is | an HTML page | one small text file, one line a clip (§5). Any AI can write it like code |
| What plays it | headless Chrome | our own engine, live: the same file **is** the timeline |
| Changing it by hand | in its Studio, or in the code | drag, cut, type; user and agent change the same thing at the same moment |
| Footage, voice, music, several layers | possible, through the page | what it is made for: editing copies, mixing, subtitles, ducking |
| Things made in code | everything | clips, effects and layers in code sit on the timeline **like any other clip**, with sliders (§8.1) |
| Needs | Node.js 22.19 or later and FFmpeg | nothing extra |

So the good part of the idea is in here: whatever an AI can write, it can put in the video. What is added is that nobody has to
read code to change it afterwards. Opening a HyperFrames page as a code clip is on the "Later" list `[unverified]`.

---

## 2. Decisions

| # | Decision | Why |
|---|---|---|
| D1 | One text file per video: `videos/<name>.video.json`, with an ID on everything | Agents read it, git shows it, nothing lives only in memory |
| D2 | The file keeps the **result**; a second file keeps the **history** (who, when, what) | A timeline gets many small edits by several writers. Replaying a list, as drawings do, would be slow and hard to merge |
| D3 | All times are whole frames of the video; sound may be nudged by samples | No rounding drift. In the engine time is counted in 1/705,600,000 s, which holds 24, 25, 30, 60, 23.976, 29.97 fps and 44.1 / 48 kHz exactly |
| D4 | A process of its own (`bhippi.exe --video`), and another for exports | A broken file cannot take the app down; exporting does not slow editing |
| D5 | Every file gets a small **editing copy** in which every frame can be shown by itself | Measured here: seeking in the original took 1.4 to 1.9 s a frame, in a copy under 2 ms (§20) |
| D6 | Reading and writing video through the system's codecs first (Media Foundation; VideoToolbox on Mac), FFmpeg as a separate program for the rest | No licence trouble, hardware support where the driver offers it |
| D7 | Pictures are combined **by the graphics card when it is there and quick, else by the processor**, and both give the same picture (on average less than 1.1 of 255 apart, tested) | Changed twice. First planned for the card, then built for the processor, because the owner's card is kept busy for hours by ComfyUI and the preview would wait for it. The 4K stress test (O39) showed where the processor ends: 400 to 1,500 ms for eight full layers, which the card draws in 4 to 14 ms. So there are both: the card is asked first, and whenever it is missing, fails or is too slow, the processor goes on in the middle of the film |
| D8 | Sound is the clock. The picture follows it and drops frames when late | The ear notices a gap long before the eye does |
| D9 | Agents edit through the same commands as the mouse; the pointer you see **replays real edits** | It is not a robot mouse on the screen: it cannot miss, and it never slows the agent |
| D10 | **The Kit**: titles, looks, sounds, moves and whole recipes as small files with settings | O10. An agent looks here first and is told when it is about to make something that exists |
| D11 | An agent may choose Blender itself **for video shots** | O17. Elsewhere the older rule stays: only when the user names it |
| D12 | ~~An agent may not say "done" until `video_check` passes~~ Changed 2026-12-28 (O31): `video_check` is offered, and what is meant to be so can stay | Catches black frames, gaps, too-fast subtitles, clipped sound before the user sees them |
| D13 | Timelines can leave: OpenTimelineIO, SRT, WAV stems | Premiere Pro 25.6 and later reads `.otio` files. Nobody gets locked in |
| D14 | The preview and the timeline are all you see by default | O18. Library and settings slide in when asked for |
| D15 | Whatever an agent would otherwise have to write itself is **one call**: a whole first cut, one change on many clips, finding a shot, seeing and hearing the result (§13.6) | O20. Agents lose their time in many small steps and in waiting for renders |
| D16 | Every file is **studied once** when it comes in: shots, what is in them, words, beats, sharpness, loudness. Agents read those facts, not the video | Looking at footage again and again is the slowest and dearest part of the work |
| D17 | Places can be **tied**: after a clip, on a word, on a beat, at a marker | Nothing has to be worked out again when something moves |
| D18 | **Whatever an agent writes in code is a real clip, effect or layer**: seen on the timeline, moved, cut and faded like the rest; its numbers become sliders; the code is checked **before** the agent gets its answer; the last version that worked stays in the picture | O24. Code gives freedom; the timeline keeps it editable for someone who does not read code |
| D19 | **Notes are drawn on the picture** and kept in the video: place, time, clip, words. An agent gets the picture with the mark and the same as numbers | O22. "Here" with an arrow beats three sentences, and nothing has to be described |
| D20 | **Panels open for the work at hand**, once, without taking the keyboard. What the user opens or closes wins | O23 |
| D21 | **Comps**: a video inside the video, kept in the same file, shown as one clip, opened as a tab. An agent puts more than a handful of layers that belong together into one | O26, O27. A clean main timeline is what lets a person follow 300 layers |
| D22 | **No limit on layers.** What is not seen costs nothing, and speed is a budget with a test (§7.1, §16) | O25 |
| D23 | A deleted layer **falls to dust** in under 0.9 s. The edit is done at once; the dust is only paint | O28 |
| D24 | The timeline **can be hidden**, and hides by itself when the picture would get no room. What the user does wins | O29 |
| D25 | **Export goes straight from the graphics card into its encoder**, in pieces, and makes again only what changed | O25. The encoder is the limit, not the drawing (§20) |
| D26 | **No codec of our own for files that leave Bhippi**, one of our own for the editing copies | O36, asked by the owner. A file that only Bhippi can open is of no use to anybody, and the encoder chips are faster than any program. The copies nobody else opens: there each picture can be read by itself in 0.3 to 0.6 ms |

---

## 3. Names (fixed, so nothing collides)

| Thing | Name |
|---|---|
| The pane | **Video** (`PaneTab::Video`, new icon `Film`), beside Game and Mobile |
| A timeline file | a **video** (`*.video.json`) |
| Something on the timeline | a **clip**; what it comes from is its **source** |
| Small copy for editing | **editing copy** (the word "proxy" is not shown to users) |
| Reusable parts | **the Kit** |
| A video inside the video | a **comp**; open ones are **tabs** over the timeline |
| One row of the timeline | a **layer** in what users read, `track` in commands ("titles 2", "overlay 3") |
| An effect that changes everything under it | an **effect layer** |
| A number in written code that the user can turn | a **knob**, shown as a slider |
| A mark drawn on the picture | a **note** |
| An agent's mouse | its **pointer** |
| Document, commands, history, subtitles, Kit, interchange (no UI, GPU or media) | crate `bhippi-video` |
| Reading, copies, thumbnails, sound, compositor, export (no UI) | crate `bhippi-film` (`bhippi-media` is the crate of the picture and sound tools for agents, `docs/media-tools-plan.md`) |
| What is seen of videos: viewer, wall, later the timeline | crate `bhippi-video-ui` |
| Pictures from one process to another | crate `bhippi-frames` (it was `bhippi-engine/src/frames.rs`; the engine uses it too) |
| Scripted hands and pictures of a window, for test runs | crate `bhippi-hands` (it was in the app's smoke run) |
| Processes | `bhippi.exe --video` (the player, later the editor), `--video-copy` (looks and copies), `--video-export`, `--video-look` (what agents see and hear) |
| Agent tools | `video_*`, in the crate `bhippi-video-tools` (words, numbers and pictures; no UI) |
| What the tools ask an open video | trait `bhippi_film::live::Videos`; the app's side of it is `bhippi-video-ui/src/agents.rs` |
| Phases | VE0 to VE9 |

---

## 4. Architecture

```
 user's mouse ─┐                        ┌─► history (.jsonl, who did what)
               ├─► commands ─► document ┤
 agents (MCP) ─┘   (bhippi-video)       └─► file (.video.json, saved 0.5 s after the last change)
                        │ changes
                        ▼
 Bhippi window  ◄── frames (shared memory) ── bhippi.exe --video       reader ► compositor ► picture
 (GPUI: pane,   ◄── sound position ───────── (bhippi-film)             mixer ► speakers
  timeline)     ── "show frame N" ─────────►
                                              bhippi.exe --video-export  originals ► file
```

- The window owns the document. If the editor process crashes it is started again and given the document; nothing
  is lost.
- Both processes sit inside the load limit (§5.6 of the engine plan). Exports run below normal priority.
- A fourth process, `--video-look`, makes the pictures and the sound that agents ask for (§13.10). It is below normal priority too, so whoever
  edits or plays meanwhile notices nothing, and it ends 90 seconds after the last look.

### 4.1 The path of one frame while scrubbing

1. The mouse moves. Only the newest position counts; older requests are dropped.
2. Is the finished frame in memory? Show it.
3. If not: read each visible clip's frame from its editing copy (under 2 ms each).
4. One plain clip? It is the picture. More layers or effects? The painter puts them together (`draw.rs`).
5. The frame goes into shared memory and the pane paints it.
6. When the mouse rests for 150 ms, the exact frame from the **original** replaces it, sharp.

### 4.2 Files in a project

```
my-project/
  videos/
    trailer.video.json       the timeline
    trailer.history.jsonl    who changed what, one line each
    media/                   files dropped in (files elsewhere stay where they are)
    kit/                     this project's own titles, looks, sounds
    exports/                 finished videos
  .bhippi/cache/video/       editing copies, thumbnails, waves, kept passages, finished export pieces: never committed, safe to delete
  .bhippi/video/facts/       what was learnt about each file (§13.6): small text, kept, made again if the file changes
```

A chat without a project keeps its videos in the Projects folder under `My videos`. The cache stays on the
project's drive, has a limit (20 GB, Settings › Video) and drops what was not used for longest. Copies of a loose file that belongs to no
project lie in the app's data folder, 4 GB at most. A folder's `.bhippi/cache` gets a `.gitignore` of its own.

### 4.3 Looking at videos, as it is built (VE1)

- **Two processes, both this program started once more.** One player for each film that is open, and one maker of copies for the whole app, below
  normal priority. Both sit inside the load limit, speak in lines of JSON (`talk.rs`, `work.rs`), and are started again when a film kills them: the
  player goes on where it was, and a film that does it twice is not opened a third time (`host.rs`, `play/remote.rs`). Pictures come through shared memory.
- **The sound leads** (`play/clock.rs`): the place the sound card has reached says which picture is due. Without sound, or without speakers, a clock does.
- **Quick and sharp.** Two threads make pictures ahead: one from the copy, one from the film itself. Whichever is best when its moment comes is shown,
  so a slow original never holds up what is seen; at rest the sharp one always wins.
- **Look first, copy after.** A look (32 small pictures, the poster, the facts) is made first, then the wave, then the copy. Films longer than 20 minutes get
  their copy only when a video uses them. Sounds get a wave and no copy. Nothing is made when less than 12 GB would stay free.
- **Files stay free.** Films are opened so that everybody else may write, move and delete them (`reader/shared.rs`). When an agent makes a film once more,
  the viewer keeps the last picture, says "New version coming", and opens the new one as soon as nobody writes to it any more.
- **Nothing waits in the window.** The viewer and the wall draw what is there; everything else arrives as news. A film whose panel is closed or covered
  stops by itself.

---

## 5. The video file

```json
{
  "format": "bhippi.video/1", "name": "Dusk Camp trailer",
  "size": [1920, 1080], "fps": 30,
  "sources": [
    { "id": "lake", "file": "media/lake.mp4", "seconds": 9.2, "picture": [1920, 1080], "sound": true, "notes": "Dusk, slow push in. 0:02 to 0:09 is best." },
    { "id": "lantern", "scene": "../game/scenes/lantern.scene.json", "camera": "turntable" }
  ],
  "tracks": ["subtitles", "titles", "overlay", "picture", "voice", { "id": "music", "duck": -9 }, "effects"],
  "clips": [
    { "id": "lake-1", "track": "picture", "source": "lake", "at": 0, "length": 135, "from": 60, "scale": [[0, 1], [135, 1.08, "smooth"]], "warmth": 0.12, "look": "ember" },
    { "id": "name-9", "track": "titles", "text": "DUSK CAMP", "at": 903, "length": 105, "style": "rise", "size": 12, "tied": { "after": "voice-6", "by": 55 } }
  ],
  "transitions": [ { "id": "t-4", "between": ["lake-1", "canoe-2"], "kind": "dissolve", "length": 18 } ],
  "markers": [ { "id": "m-5", "at": 300, "name": "Music opens up" } ]
}
```

One thing is one line. **The words of the file are the words of the commands**: what a clip line calls `scale`, `warmth` or `look` is what `clip_set` sets. A number that
moves is a list of keyframes: `[frame, value, ease]`, counted from the start of the clip. What is as usual is not written at all.

**Written down only when they are there:**

```json
{
  "effects_in_code": { "rain": { "name": "Rain", "knobs": { "amount": 0.6 }, "code": "knob amount = 0.5; // 0 to 1\nvec3 effect(vec2 p) { … }" } },
  "clips": [
    { "id": "rain-1", "track": "overlay 2", "layer": true, "at": 150, "length": 228, "effects": [{ "kind": "own:rain" }], "fade_in": 12 },
    { "id": "plough", "track": "overlay", "code": "kit/own/star-lines.html", "at": 540, "length": 100 },
    { "id": "fireside-3", "track": "picture", "comp": "fireside", "at": 430, "length": 240 }
  ],
  "comps": [ { "id": "fireside", "name": "Fireside", "tracks": [], "clips": [], "transitions": [] } ],
  "notes": [ { "id": "n1", "clip": "camp", "at": 452, "by": "you", "say": "Brighter here", "marks": [ { "box": [0.565, 0.672, 0.056, 0.135] } ] } ]
}
```

- A layer is named by its kind and a number without an upper end: `titles`, `titles 2`, `overlay 14`. `tracks` lists them from top to bottom; one without settings is just its name.
- A video file brings its own sound along, in the same clip. "Unlink sound" makes a sound clip of its own from it.
- A comp holds the same things as a video, comps too. A comp can never contain itself; a command that would do it fails.
- Clips keep their IDs when they go into a comp or come out, so history, notes and ties still fit.
- A note belongs to its clip and moves with it, also when the start of the clip is trimmed or the clip is cut: it stays with its picture. Places are parts of the picture (0 to 1), so
  they hold in every size. What is drawn is written as `{ "pen": [x, y, x, y, …] }`, `{ "arrow": [x, y, x, y] }` (the second place is the tip), `{ "box": [x, y, width, height] }` or
  `{ "words": "softer", "at": [x, y] }`, each with `"ink": "#rrggbb"` when it is not yellow. `"done": true` and `"answer": "…"` say what became of it.
- **What a file holds need not be written.** A source with nothing but its `file` is looked into when the video is opened (length, size, sound), so a video written by hand, or by an agent
  with an editor, just works. A wrong length is put right and said.
- **A picture of another shape** than the video fills it and loses its edges (`focus_x`, `focus_y` say what stays in view), or is seen as a whole with room
  beside it: `fit: "whole"`. A clip that comes onto an overlay with another shape gets that by itself, so a logo or a phone video is never cut.

**Rules the file always keeps** (a command that would break one fails and changes nothing):

1. Clips on one track never overlap. A transition is its own thing between two clips.
2. Times are whole frames, never below 0. A clip's part lies inside its source; stills and drawn sources are endless.
3. IDs given by Bhippi are never used twice, not even after a clip is deleted. Who names a clip may use the name again once that clip is gone.
4. Picture and its own sound stay together until they are unlinked.
5. Fields this version does not know are kept when the file is saved.
6. A tied clip still has its place written in `at`. When the thing it is tied to moves, it moves along in the same step.
7. A new clip never covers an old one by surprise. Is the place taken, it gets a layer of its own, made by itself and gone again when empty.
8. Whatever the text says, the picture never goes away: broken code or a broken line leaves the last good version in place.

**History.** Every command is one line: time, who (user, or the chat and its agent), what, and how to undo it.
From it come undo and redo, "undo only what Venus did", the history view (§14.5), crash recovery, and the summary
an agent gives at the end. Undo is per person: Ctrl+Z takes back *your* last step, not an agent's, unless you ask.

**Changed from outside.** An agent or the user may edit the file as text. The pane reads it again, shows it as one
step in the history, and keeps the last good version if the new text is broken, saying what is wrong and where.
Such a text can be mended or dropped in the pane (§14.15). Is no good version known, the video opens empty with its text, and nothing is written until it was mended.

---

## 6. Commands (the same for the mouse and for agents)

Written as in `draw_run`: `name key=value`. Times may be `4.5`, `0:12.4`, `00:00:12:12` or `372f`. Every command has
typed settings, a dry run, and errors with the reason, the place, a "did you mean" and a fix (engine plan §6.2).

| Group | Commands |
|---|---|
| Video | `video_new` `video_set` (size, fps, background, loudness) |
| Sources | `source_add` `source_relink` `source_note` (what is in it, which part is good) `source_remove` |
| Layers | `track_add` `track_set` (name, hidden, muted, solo, locked, volume) `track_move` `track_remove`. As many as wanted, of every kind |
| Clips | `clip_add` (overwrite, insert or append; **several at once**: `source=lake,canoe grid=10x10 order=center every=1f until=0:21`) `clip_move` `clip_trim` `clip_split` `clip_slip` `clip_slide` `clip_roll` `clip_remove` (with or without closing the gap) `clip_copy` `clip_replace` (keeps timing and effects) `clip_set` `clip_group` `clip_link` `clip_unlink` `clip_freeze` |
| Comps | `comp_make` (`clip=`, `where=`, `at=`, or `tidy=true` for the whole timeline) `comp_open` `comp_close` `comp_rename "X" to="Y"` `comp_unpack` `comp_own` (a copy of its own, when a comp is used more than once) `comp_remove`. `clip_add source="Fireside"` uses one again |
| Speed | `speed_set` `speed_ramp` `clip_reverse` |
| Motion | `motion_set` (place, scale, turn, anchor, opacity, crop, blend) `key_set` `key_remove` `motion_add` (a small sum with `n` and `t` for many clips; it becomes keyframes one can take in the hand) `move_use` (a camera move from the Kit) `stabilize` |
| Colour | `grade_set` `look_set` (Kit or `.cube` file) `grade_match` (make this shot match that one) |
| Effects | `effect_add` `effect_set` `effect_move` `effect_remove` `mask_add` `mask_set` |
| Transitions | `transition_add` `transition_set` `transition_remove` |
| Text and shapes | `title_add` `title_set` `title_animate` (in, out; by letter, word or line) `shape_add` `shape_set` |
| Subtitles | `subtitles_from_speech` `subtitles_from_text` `subtitles_import` `subtitles_export` `subtitle_set` `subtitle_split` `subtitle_merge` `subtitles_style` |
| Sound | `sound_set` (volume, pan, fades) `sound_key` `sound_duck` `sound_clean` `sound_eq` `loudness_set` `voice_make` `beats_find` (puts markers on the beat) |
| 3D and drawn | `shot3d_add` `shot3d_set` `shot_blender` `drawing_add` |
| Markers | `marker_add` `marker_set` `marker_remove` `range_set` |
| Framing | `frame_to` (another size or ratio) `focus_set` (the point to keep in view, may move over time) |
| Kit | `kit_use` `kit_save` |
| By words | `words_cut` (cut these words out of picture and sound) `words_keep` `fillers_cut` (um, uh, repeats) `silence_cut` (longer than …) `chapters_make` |
| By itself | `beat_cut` (put the cuts on the music) `auto_color` (even light and colour over all shots) `auto_frame` (find the focus points) `auto_level` (voice, music and effects to good levels) `sync_sound` (line up a separate recording) |
| Own commands | `command_save` (a list with settings becomes one command) `command_use` |
| Made in code (§8.1) | `clip_write` (a code clip: charts, maps, counters, moving type) `effect_write` (on one clip, or as a layer with `at=` and `length=`) `effect_set` (one knob) `layer_add` (an effect from the library as a layer) `code_read`. `drawing_add` with a time setting for simple moving shapes |
| Notes (§14.11) | `note_add` `note_done` `note_remove` |
| Files | `video_export` (§15) |

**Four things every command understands**, so that one line does what would be fifty calls:

- **Many at once**: `where=` picks clips by track, source, length, time, tag, look, author or words.
  `clip_set where="track=picture and longer than 4s" speed=1.15`
- **Ties**: `at=after:lake` · `at=on:word("lantern")` · `at=on:beat(12)` · `at=marker:"Music opens up"` · `length=to:next`.
- **Small formulas**: `at=n*2s`, `scale=1+0.02*n`, `text="Step {n}"`. They know `n` and `count` (which clip, of how many), `col` and
  `row` (its place in a grid), `t` (0 to 1 through the clip), `rnd` (the same every time) and `pi`.
- **Where**: `in="Fireside"` works inside that comp, `in=main` in the main video. Also for `video_read`, `video_look`, `video_hear`.

Example, one agent's first pass:

```
clip_add track=picture source=src-lake from=2 length=4.5 id=lake
clip_add track=picture source=src-canoe from=1 length=3.6 id=canoe
transition_add between=[lake, canoe] kind=dissolve length=0.6
kit_use id=title.rise at=0:30.1 values={text: "DUSK CAMP"}
subtitles_from_speech track=voice style=kit:subs.clean
sound_duck track=music under=voice by=-9
```

A list is **one step** in the history and is applied as a whole or not at all.

**What was tried in the mockup.** 33 of these commands and tools (§13.2) run there for real, with the same words, errors that name the place and the
nearest right word, and one step in the history each. The mockup's tests type them and look at the timeline (§20).
Two things turned out to matter:

- **No setting is ever ignored.** A setting that a command does not know is refused, nothing changes, and the answer names what was probably
  meant or what the command looks at. Before that, `transition_add at=0:04.5` quietly changed every cut.
- **A cut can be named in three ways**: by its time (`at=0:04.5`), by the clips beside it (`between=[lake, canoe]`), or by the clip before it (`after=lake`).

**As built in `bhippi-video` (2026-12-27).** 59 commands: all of video, sources, layers, clips, comps, speed, motion, effects, transitions, markers and notes, and the text part of
subtitles, sound and cutting by words. The rest needs the files read first (VE3 on). Where it differs from the table:

- **One word for one thing.** `clip_set` sets everything a clip has: place, colours, look, volume, fades, simple effects (`glow=0.4`). So there is no `motion_set`,
  `grade_set`, `title_set`, `sound_set` or `effect_move`; `clip_link` does what `clip_group` would; `key_set speed=…` is the ramp. New are `gap_close` and `subtitle_add`.
- **A list moves**: `scale=[1, 1.2]` from the start of the clip to its end, `scale=[[0, 1], [2s, 1.2, snap]]` with times of its own, in `clip_add`, `clip_set`, `layer_add` and `key_set`.
- `was` is the value a clip has now: `volume=was*0.5`. `where=` knows `or` beside `and` and `not`: `where="source=camp or stars"`. Times take a little more behind any word: `end-1s`, `after:lake+12f`.
- A tie is stronger than a cut: a clip that hangs on another one moves along, also when something is pushed in between. Ties in a ring are opened at the newest one.
- Comps lie at most 12 deep in one another. Packing clips into a comp and taking it apart again changes neither what is seen nor how loud anything is.
- A layer that steps back for the voice (`duck`) listens to every voice that is heard at that moment, in this comp, in those inside it and around it.
- `layer_add vignette` takes the name of an effect as well as of a look, and then its numbers are meant: `layer_add grain amount=0.6`.
- **What `video_read` says can be written back**: a clip is told in the words of the commands, `0:04 3s canoe source=canoe scale=[[0, 1], [2s, 1.3, snap]] (dissolve 0.6s from lake)`.
- **Steps have telling names** (2026-12-28): "Opacity: Lake at dusk", "Split: 3 clips", "Note done: Brighter here", "New file and 2 more" instead of the command's name. What a command took
  away is named in its answer, also clips that went along with a layer, a comp or a source.
- `layer_add` takes `track=`, so an effect layer can go onto one that is there. A lower third (`style=lower`) stands where one belongs, unless a place is said.
- `source_relink lake file=…` says "New file", or "Read again" for the same file written anew; clips that would reach beyond the end of a shorter file show an earlier part or get shorter, and the answer names them.
- `note_add` takes `marks=` (the form of §5) and `box=`; `note_done` takes `answer=`; opening a note again clears it. `subtitles_style at=` moves all subtitles up or down together.

---

## 7. Smoothness

The app plays chat videos today by starting FFmpeg and reading 24 small frames a second from it. That is right for
a chat and wrong for an editor: every seek starts a program again. Measured on the owner's PC: 1.4 to 1.9 s.

**As built (2026-12-28):** one process plays films and timelines alike, so a file that takes a reader down never takes the app along: the player starts again by itself where it was and leaves only that
file out. Copies are made in a second process, one worker for the first look, one for the copy. Both of a small sound finish in the same moment now and then; each writes under a name of its own.
While dragging, the nearest picture that is ready is shown at once and the exact one follows; standing still, first the copy's picture, then after 150 ms the sharp one from the original.
An undo finds the finished pictures of before again.

1. **Editing copies.** Made when a file comes in, on the CPU, below normal priority, with progress on the clip. Long
   side 960 px, every frame a picture of its own, in one file with an index of real timestamps, so phone videos with
   uneven frame rates stay in step. See-through sources keep their transparency. Until the copy is ready the clip
   is already usable from the original, only slower. Exports never use copies.
2. **Memory.** Finished frames are kept (512 MB, about 250 frames). A thin line on the ruler shows what is ready.
3. **Playing.** Sound position decides the frame. The next 12 frames are prepared ahead. A heavy moment drops to half
   size before it drops frames, and says so in the size button.
4. **The timeline is painted, not built from widgets.** One canvas draws only what is in view: thumbnails and waves
   come from ready strips, text is measured once. Clips glide to a new place (180 ms) after a command, undo or an
   agent's edit; under your own mouse they follow exactly, with no easing.
5. **Zoom** keeps the moment under the pointer still and eases over 120 ms. Thumbnails keep their size and fill in.
6. **When the PC is busy** (a render, ComfyUI): nothing waits for the graphics card, as the processor puts the pictures
   together (D7), and the preview gets smaller before anything stutters.
7. **Still means still.** Paused: no timers, no redraws. Hidden pane: the editor process sleeps, and closes after 5 min.

### 7.1 Any number of layers

The owner wants no limit and no waiting. The rule behind it: **the cost follows what is on the screen, not what is in the video.**

1. **Finding what is visible** at a moment is a search in a sorted list, for each kind of layer. 36 or 3,600 layers cost the same when five
   of them are on the screen.
2. **What cannot be seen is not drawn**: under a full picture, outside the frame, at 0% opacity, under a hidden layer.
3. **Same things in one go**: many small pictures of the same kind are drawn with one call.
4. **The timeline paints only the rows in view.** Zoomed out, clips smaller than a pixel become one bar. Kinds can be folded to one row
   that shows what is inside. The strip at the bottom is a ready picture, made again only after a change.
5. **A change copies only what it touches.** Undo and history keep the rest shared, so a step on 20,000 clips stays under 2 ms.
6. **Kept passages.** A heavy moment or comp is drawn once in the background, at preview size, and played from there until something in it
   changes. A thin line on the ruler shows it.
7. **While playing**, when a picture comes too late: first a smaller picture, then simpler blur and grain, never the sound, never the
   buttons. Stopped, the full picture is back at once.
8. **Code clips and effects have a time of their own** (§8.1). One that is too slow is kept as a passage, or named by `video_check`.
9. **It can be seen.** "Speed" in the settings shows the time of a picture and the pictures left out, and has a "Measure" button.
   Off by default.

A stress video (364 layers, 2,099 clips, and the same ten times over) belongs to the tests from VE2 on. The mockup has it as its page
"Layers and comps"; numbers in §20.

### 7.2 Sharp and fluid, whatever is in it (O36)

Measured before (§20, "the heavy one"): at 960×540 everything plays without a gap, but eight blended full-size layers fall to a quarter of their sharpness, and at 1440p most passages do.

1. **The graphics card draws the preview too** (D7). Every thread that draws has a painter of its own and says what is to be done; the card does it. A picture that takes too long there, because something
   else uses the card, is a sign for the processor to take over for a while.
2. **Sharp while it plays.** Where the view is larger than the copies, the originals are read by the card's film chip as long as it keeps up (about 190 pictures of 4K a second on the owner's card), the
   layers that are seen largest first. All others come from the copies.
3. **While dragging** the copies answer: every picture of theirs can be read by itself. The sharp one follows when the mouse stands still.
4. **Copies are made by the film chip** where it can read the file.

---

## 8. Picture

**Order for each clip:** source (at its speed) → grade and look → effects, top to bottom → mask → crop, focus and motion →
opacity and blend → transition. Then tracks from bottom to top, then titles and subtitles, then the frame limit. What is cut off
is cut off last, so its edge stays sharp under a blur; an effect knows only the part that is seen, so a small picture has dark corners of its own.

**How it is made fast** (2026-12-28). The loops over pixels are written once and built for eight values at a time (`wide.rs`); a pixel is read and written as one number; pictures that lie straight are copied row by row
and only turned or resized ones are sampled; what covers everything ends the search for what lies under it; memory is used again. That made it three to eight times as fast as the first version (§20).

**Colour.** 8 bits a colour, as they are stored, for preview and export alike: what is seen is what is written. BT.709 in and out. HDR and
10-bit files are read and shown in normal range at first (16 bits, linear light and HDR mastering are under "Later").

**Effects.** Each has named settings, a range, a default and a picture for the library. As built (`draw/effects.rs`), the first sixteen: glow, blur, sharpen,
grain, vignette, colour split, pixelate, light leak, shake, spotlight, mirror, flip, bars, posterise, wave, green screen. They look like the approved page, with three
differences on purpose: **glow** follows the picture (only what is brighter than most of it shines, so daylight does not burn out) and gives words a
halo; **shake** moves the picture inside its own frame, so no edge ever shows; **grain** is a new pattern for every picture.

| | First set (VE5) | Later sets |
|---|---|---|
| Light and blur | glow, blur, directional blur, sharpen, vignette, light leak | lens flare, depth blur, god rays |
| Film | grain, dust, gate weave, letterbox, halation | full film stocks |
| Style | colour split, pixelate, posterise, halftone, old TV, glitch | line art, painterly |
| Shape | mirror, wave, lens bend, corner pin, camera shake | mesh warp, tilt shift |
| Cut out | green screen, luma key, masks with soft edges | person cut-out (through a tool the user has) |
| Time | freeze, echo, strobe | optical-flow slow motion |
| Repair | noise reduction (picture), stabilise, deflicker | rolling shutter |

**Transitions, first set:** dissolve, dip to black, dip to white, push, slide, wipe, zoom, spin, iris, luma wipe,
glitch, film burn. Dropped on a cut, stretched by its edges, previewed on hover.

**Looks.** 12 of our own, plus any `.cube` file. Amount from 0 to 100%. "Match to…" copies the feel of another shot.

**Text.** Real type: weight, spacing, outline, shadow, plate, gradient, several styles in one title. Hindi, Arabic,
Japanese and emoji must come out right (test files for each). Animations by letter, word or line, with their curve.

**Falling to dust, sparks, smoke** and the like are engine effects (§11), not effects of this list.

**Keyframes.** Every number can have them. Eases: steady, smooth, in, out, hold, spring, or a curve drawn by hand. The
diamond in the settings adds one; the lane under a clip shows and edits them as in After Effects.

### 8.1 Clips, effects and layers written in code

An agent (or the user) can write what no preset has. It then lies on the timeline **like everything else**: it can be moved, cut, faded, put into
a comp, undone, and its numbers are sliders in the settings.

| | What it is written in | What it can do |
|---|---|---|
| **Effect on a clip** | a few lines of shader: `vec3 effect(vec2 p)` | changes this clip: heat haze, old film, prism, frosted edges |
| **Effect layer** | the same lines | changes **everything under it**, from its start to its end, with fades |
| **Code clip** | a small web page (HTML, CSS, JavaScript) that is asked "how do you look at second 3.2?" | charts, maps, counters, moving type, lines that draw themselves, see-through where nothing is |

What an effect may use, and no more: `picture(p)`, `soft(p, size)`, `noise(p)`, `random(p)`, and `time`, `part` (0 to 1 through the clip), `shape` (width
by height). A line `knob heat = 0.5; // 0 to 1` becomes a slider "Heat"; moving it writes the new number back into the code.

**From the agent's text to the timeline:**

1. The agent looks in the library first. What was written once is kept there with its name, picture and knobs ("Made with code").
2. It sends the text. Bhippi checks it **before answering**: does it translate (`naga` for effects), does it stay in its time and size, is it
   the same picture when asked twice, is it not simply black at three moments.
3. Something wrong: the answer names the line of **the agent's own text** in plain words ("Line 4: there is no `nosie`. Did you mean `noise`?"), and
   nothing changes in the video. Right: it is on the timeline, and the answer carries a small picture and the knobs.
4. It is changed later in the settings: sliders for everyone, "Code" for those who want it. While a text is broken the last good version stays
   in the picture, with a line that says so.

**Rules.** Loops have a fixed end of at most 64. An effect gets 4 ms of the graphics card at preview size, a code clip 50 ms a picture `[first
guess, VE5.15 measures]`. A code clip has no network, no files, no clock and no real randomness (`random` starts from the clip's ID), so an
export always looks like the preview. It runs in a process of its own inside the load limit. Its pictures are drawn once into an
editing copy with transparency; from then on it plays like any other clip. A new text draws them again, the old ones stay until then.

**How code clips are drawn** is open and decided by VE5.15: in the browser engine the app already carries (`bhippi-browser`), asked picture by picture
`[unverified: steady capture with transparency]`, or by a small drawing language of our own on the graphics card. On macOS the same
question with WKWebView `[unverified]`.

---

## 9. Sound

- 48 kHz stereo mixing in floats. Per clip: volume, pan, fades with a curve, keys, effects. Per track: volume, mute,
  solo, effects. Then a limiter.
- **Ducking**: the music goes down under a voice by itself, shown as a line on the clip that can be changed by hand.
- **Cleaning**: noise and hum removal (the denoiser in `bhippi-voice/src/dsp` is the start), even speech level.
- **Loudness**: measured the standard way (EBU R128). Targets: Online −14 LUFS, Podcast −16, TV −23; peaks below −1 dB.
- **Beats**: finds the beat and puts markers on it, so cuts can snap to music.
- **The sound button** beside the time: click mutes, hover shows the slider and live level bars. Scrubbing plays short
  slices, which can be switched off.
- **As built** (`mix.rs`, 2026-12-28): 480 samples at a time, as many sounds as wanted. Faster and slower keep the pitch, between a tenth and eight times the speed; beyond that a clip is silent. Backwards works.
  The limiter holds everything under −1 dB without a click. Music goes down 0.3 s before a voice and comes back within 0.6 s. A change while it plays is heard at once, without a gap.
- Decoding with `symphonia`: WAV, FLAC, MP3, OGG today; AAC, ALAC, MP4 and MKV by switching on features it has. Opus:
  through FFmpeg `[unverified]`.

---

## 10. Subtitles

- A track kind of its own at the top, one block per line, as in Premiere Pro. Several tracks for several languages.
- **From speech**: the app's local Whisper or the user's Deepgram key. Needs word times, which the app switches off
  today (`whisper.rs` sets `no_timestamps`). The installed model is English only; other languages need another one.
- **From text**: paste the script, times come from the voice track or an even spread.
- **A list** in the Library: click a line to jump there, type to change it, Enter splits, Backspace at the start joins.
- **Rules checked by `video_check`**: at most 2 lines, about 42 letters a line, about 17 letters a second, at least 1 s
  on screen, never over a cut by a few frames. Phone styles have their own numbers.
- **Styles** from the Kit: Clean, Plate, Word by word (the spoken word lights up), Big for phones.
- Out: burnt into the picture, as `.srt` / `.vtt` beside it, or both.

---

## 11. 3D shots and other drawn sources

- **From Bhippi's engine.** A 3D clip names a scene, a camera (from the scene, or a ready move: orbit, push in, crane,
  handheld), a time range and a quality. `bhippi-player` steps the scene frame by frame, so a shot is the same every
  time. Rendered frames are kept; changing the light renders again only what changed. "Open in Game" jumps to the scene.
- **3D titles and logos**: text or an SVG made solid with a material from the library, lit by a studio light.
- **Engine effects as layers**: particles, smoke and sparks over any clip, with transparency.
- **Blender.** For video shots the agent may choose it (D11). It runs without a window, on the CPU with few samples, as a
  background task. The result comes in as a clip that remembers its `.blend` file, so it can be made again.
- **Drawings** (`*.draw.txt`), pictures, GIFs and picture sequences are sources too.
- **Clips made by AI models** (ComfyUI and others, `media-tools-plan.md` M3 to M6) land in the project's media with the
  words they were made from, so one shot can be made again without touching the cut.

---

## 12. The Kit: nothing from scratch twice

The part the owner called really important. A Kit part is one small text file with a name, tags, a picture, the
settings that may change, and the commands or shader behind it.

| Kind | Examples in the first set |
|---|---|
| Titles | Rise, Track in, Typewriter, Lower third, Chapter card, End card, Credits |
| Subtitle styles | Clean, Plate, Word by word, Big for phones |
| Looks | Ember, Moonlit, Faded, Teal and dusk, Mono, Clear day |
| Transitions | the §8 set with good timings |
| Camera moves | slow push, drift left, punch in, handheld, whip |
| Sounds | whoosh, hit, riser, click, room tone; music beds made in code (no borrowed audio) |
| Layouts | split screen, picture in picture, phone in a frame, before and after |
| Made with code | effects, layers and clips an agent or the user wrote (§8.1), with their picture and knobs. An agent looks here before it writes another |
| Comps | an opening, an end card, a split screen: saved with everything inside |
| **Recipes** | whole starting points: game trailer 30 s, app demo, talking head with subtitles, phone reel, tutorial, slideshow, anime scene |

- **Three shelves, shown as one**: built in, yours (every project), this project.
- **Save to Kit** on any clip, group or whole video: Bhippi asks which settings should stay open (text, colour, length).
- **Your style.** A project can fix its fonts, colours, logo, title and subtitle style once; everything new uses them.
- **For agents**: `video_find` searches the Kit, the project's media (with their notes) and the 3D library in one go. When
  an agent builds a title or effect that is close to a Kit part, the answer says so and names it.
- **It learns what you keep.** Parts used often come first. After a finished video Bhippi may offer: "Save this opening?"

---

## 13. Agents on the timeline

### 13.1 Every video goes through here

One line in every chat's standing guidance says that the editor is there and how to reach it. It is an offer (O31): an agent may work with its own
scripts, FFmpeg or Blender, write the video's text file by hand, use one tool and leave the others, or none. What it makes shows up in the
app either way: in the wall of videos, in Files, and as a clip on the timeline when it is put there. The Video pane opens when the work on a
video **begins** (§13.8), not only when it is done. The tools have to win by being better, not by being ordered:
`nothing_reads_like_a_must` (`bhippi-video-tools`) fails when a hint sounds like an order.

### 13.2 Tools

Few tools, each doing a lot, so the cost stays small. Target: under 1,100 estimated tokens, listed only in chats
whose folder has a video or that used one before; others reach them through `more_tools`.

| Tool | What it does |
|---|---|
| `video_status` | A good start. The videos here, size, length, tracks; **what the user is looking at** (time, selected clips, the frame on their screen); the comp they have open and the notes they drew; who else is working and where; what the checks say; what to do next |
| `video_build` | **A whole first cut in one call**, from a short list: shots, lines, titles, music. Or from words only: it picks fitting shots, times them to the voice or the beat, adds subtitles and levels. `like=file` copies the pace and look of another video. `recipe=` starts from the Kit |
| `video_run` | Runs a list of commands (§6) as one step. `dry_run`. Returns what changed and a small picture of the changed places |
| `video_read` | The timeline in words. A large video comes as an outline first (layers, counts, comps); then `track=`, `from=`, `to=`, `in=`. `since=step` gives only what changed, also by others |
| `video_look` | Pictures made for reading: single frames, a sheet, both sides of every cut, movement (several moments in one picture with arrows), before and after, a note with the user's marks on it, or any other video beside this one |
| `video_hear` | Loudness over time as a picture and numbers, silences, the transcript with times, beats |
| `video_find` | One search over footage **by what is in it** ("canoe, calm, no people"), words spoken, Kit, sounds, 3D library, and clips on the timeline ("the part with the fire") |
| `video_try` | Makes up to 4 versions of one idea at once and lays them side by side; keep one, the rest stay in the history |
| `video_check` | The checks below. `fix=true` repairs what has one right answer. A look before it is called finished; what is meant so can stay |
| `video_export` | `sizes=16:9,9:16,1080x1350 quality=small\|good\|best file=h264\|hevc\|gif fps=24\|25\|30\|50\|60 subtitles=picture\|file\|none`. Starts and returns at once; the agent works on and is told when the files are there |
| `video_docs` | Exact commands and settings, and short craft pages: pacing, cutting on sound, titles, subtitles, levels, phone videos, trailers, tutorials, anime |

**`video_check`** looks for: empty gaps, black or single-frame flashes, missing files, the same shot twice in a row, text
outside the safe area or hard to read on its picture, subtitles too fast or cut off, clipped or silent sound, loudness off
target, pictures blown up past their size, picture and sound out of step.

**As built (2026-12-28), crate `bhippi-video-tools`.** All eleven. The first seven of the list below stand in the list of a chat whose project has a video, or
that worked on one: `video_status, video_find, video_run, video_read, video_look, video_check, video_docs` (1,097 estimated tokens). `video_build, video_hear, video_try,
video_export` are reached through `more_tools`, group "timeline"; all eleven are 1,886. Elsewhere none is listed and one line of guidance says that they exist
(under 60 tokens). A small trial of 20 calls (a first cut from 8 shots with 6 spoken lines, subtitles, music and a title, then changes, looks, checks, three versions
side by side, a second cut for phones) took 21 s in all; the times of each are in §20. A model that cannot see pictures gets words instead.

An answer about a video begins with its file and step, and an edit with what it changed in the text: `videos/Trip.video.json, step 4: 3 commands done (+5 -2).` The chat reads its counts there.
A recording that is silent at its end is cut there by `video_build`; put on by other ways, `video_check fix=true` takes the silent end off (`a_silent_end_can_go`).

### 13.3 How an agent sees

An agent cannot watch a video. So it gets pictures made for reading (labelled sheets, the two sides of each cut, movement drawn
as arrows) and the same facts as numbers. Frames come from the running editor, so nothing is rendered to a file first. Every
`video_run` already returns a small picture of what it changed. It is told to look after every pass, not only at the end.

### 13.4 The pointer you see

- Each command has a natural hand movement: trim is a drag on the edge, a title is a drag from the Library, a grade is a
  slider moving. The pane plays that movement with the agent's pointer, in 250 to 600 ms, along a slight curve.
- **The work never waits for the picture.** The edit is already in the file. If more than 1.5 s of movement piles up,
  the pointer sweeps ("12 subtitles") instead of doing each one.
- The pointer carries a label: name and what it does ("Venus · adding subtitles"). At rest it shrinks to a dot.
- Colours: the one that leads is green, its helpers have the colour of their name (Venus violet, Mars amber, Luna blue, Jupiter pink), the same
  everywhere and every day. Clips an agent holds have its colour as an outline.
- Pane hidden, or Windows' animations switched off: no movement and no cost.
- **Always somewhere that makes sense.** The user looks at another tab: the pointer rests on the tab of the comp it works in, and the tab gets a
  dot. The timeline is hidden: it moves along the thin line under the picture, to the moment it works on. It never opens, closes or
  scrolls anything that the user has set.

**As built (2026-12-28), `desk/mates.rs`.** Each step is turned into one to three movements, or one sweep over everything ("setting the volume of 4 sounds"). What
the hand does is seen at the pointer: a clip or a title carried in from the Library or the edge of the pane, a number being turned with its value and a bar, words being
typed, a look being chosen; a cut is a press with a ring, a trim pulls the edge, what is removed falls to dust under the pointer. What is new stays back until the
pointer is there. Then the name and what was done stand for 1.2 s, the name alone, and after 5 s only a dot. Looking at pictures, listening, reading and checking
are shown too, on the ruler or as a sweep, an export at the Export button. On a tab the pointer becomes the tab's own dot after a moment, so that it covers no tool. With animations off
everybody stands where they work at once. Resting agents cost nothing (0.3 % of a core, as without any), four at work about 16 % in the slow test build.

### 13.5 Several agents, one timeline (or several)

- Edits to different clips never disturb each other. If two want the same clip, the second gets the current state back
  and decides again.
- **Working area.** An agent can say "I am working on the music" (`video_status` shows it, the lane gets a faint tint).
  Others are told and pick something else. It ends with the turn.
- **You always win.** Touch a clip and any agent on it lets go; it is yours until 5 s after your last touch.
- **Follow.** Click an agent's mark and the timeline and preview follow its work. Click again to let go.
- **Versions.** An agent can try its idea on a branch of the video. You see both side by side and keep one, as in git.
- Agents on different videos show as live pointers on those videos' cards in Files.
- **In different comps** they do not meet at all: a comp is a natural working area. An agent stays in its comp when the user opens another
  one. What the user has open is told to it, and is what "this" means.

**As built (2026-12-28).** In the header stands a round mark for everybody who works on this video (at most five, then "+2"; fewer in narrow panes). Its tooltip says what
that one does. When the agent of the chat itself begins, the picture follows it by itself, with "Following Mercury" in the corner, unless something plays or the user has
touched the pane in the last 20 s. Any touch, key or turn of the wheel ends it, and then a click on a mark is needed. `playhead` means for an agent the place where the
user left it, not where following has led. Working areas are plain words ("titles and subtitles"), found again as layers. On the wall of videos a pointer stands on the
picture, as far along as the work is in the video, and "Venus and Mars working" below it with a green dot.

### 13.6 Everything an agent needs to be fast

Written from the agent's side: what costs time when an agent edits with FFmpeg and scripts, and what replaces it here.

| Where the time goes today | Here |
|---|---|
| Pulling frames out of each file to learn what is in it, again in every chat | **Studied once** (D16): one line per shot with its time, what is in it, movement, sharpness, words, sound. Kept with the project, for every chat and every agent |
| Guessing which 3 seconds of a clip are good | Each shot has a **best part** and why (sharp, steady, well lit, nobody blinking `[unverified]`) |
| Writing a long script or filter chain for the first version | `video_build`: one short list, one call |
| Working out times by hand, and again after every change | Ties (D17) and frame-exact commands |
| The same change on 30 clips, 30 times | `where=` |
| Waiting for a render to see one change | `video_look` from the running editor; only the asked frames are made |
| Rendering again from the start after each fix | Nothing is rendered until the export, and an export makes again only the parts that changed `[unverified: needs matching encoder settings]` |
| Finding "the part where the fire is too long" | `video_find` on the timeline, and `video_status` knows what the user has selected |
| Making titles, looks and sounds again in every video | The Kit (§12), and **own commands**: a list that worked becomes one command |
| Cutting speech by listening for pauses | `silence_cut`, `fillers_cut`, `words_cut` work on the transcript |
| Trying one idea after another | `video_try`: four at once, side by side |
| Finding small mistakes at the end | `video_check fix=true` |
| Doing it for a phone, a square and a wide screen | One video, every shape (§15), focus points found by `auto_frame` |
| Copying a style the user likes | `video_build like=file`: cut lengths, transitions, colour, type, loudness are measured and used |
| Waiting while speech is read, copies are made, files are exported | All in the background; the agent works on and is told when it is ready |
| One agent doing everything in a row | Several agents on one timeline (§13.5) |
| Movement and graphics that no preset has | Clips, effects and layers written in code (§8.1), checked before the answer, kept in the Kit |
| Placing 100 small things one by one | One `clip_add` with a grid, a rhythm and a formula |
| Understanding "a bit more there, on the left" | A note drawn on the picture (§14.11): the agent gets the place, the time, the clip and the words |
| Losing the overview in a big timeline | Comps, and an outline from `video_read` |
| Errors that only say "failed" | The place, the reason, what was probably meant, and the fixed line ready to send |

**The facts of a file** are plain text, about one line a shot, so a one-hour recording can be read in a few hundred lines:

```
lake.mp4  0:09.2  1920x1080 30fps  no speech
 1  0:00.0-0:02.1  wide, still      lake at dusk, sun half down     soft start   best 0:01.0-0:02.1
 2  0:02.1-0:09.2  wide, slow push  lake at dusk, birds from left   sharp        best 0:02.6-0:07.4
```

### 13.7 100 times faster: a target that gets measured

The owner's target is 100 times faster than without these tools. It is a target, not a promise, and it is not claimed anywhere until
it has been measured:

- **The same job, twice.** One set of footage, one task ("a 36 s trailer with voice, subtitles, music, a 3D shot, in wide and phone
  shape, then five changes from the user"). Once with these tools, once with only a terminal, FFmpeg and scripts.
- **Counted**: time until the first watchable version, time from each asked change until the agent has seen it, number of calls, tokens, mistakes the
  checks find, and which result the owner likes better without knowing which is which.
- Every phase from VE4 on repeats it, and the table goes to §20.

One piece is known already (§20): getting one frame to look at took 1,367 to 1,931 ms the old way, and under 2 ms from an editing copy.
The thinking time of the model does not get shorter by tools; fewer calls are what saves it.

### 13.8 Panels that open for the work at hand

Today a pane opens at the **end** of a turn that made a game or a phone app, once for each folder (`previews.rs`). The owner wants the right
panel there **while** the work goes on, for every kind of project.

**What decides, in this order:**

1. **What the agent does.** Its first call of a pane's tools (`video_*`, `game_*`, `mobile_*`, `browser_*`; the list exists in `panels.rs`) or the first file of
   that kind it writes opens the pane.
2. **What the user asks for**, when it is plain ("make a trailer from these clips", "build a platformer") and the project fits or is empty. Worked out on this
   computer from the words and the files. No extra model call. Unsure: nothing opens until rule 1 answers.
3. **What the project is**: `videos/*.video.json`, a game file, a phone app. Opening its chat brings back the pane that was open last.

**How it behaves:**

- It shows **what is going on right now**: the first cut growing on the timeline, the game "building" and then running, the phone with the app.
- One panel at a time. It changes only when the work changes, never twice in 10 s, never while the user types, draws, drags or talks.
- The keyboard stays in the chat. The chat keeps its place; its column glides aside in 260 ms, at once with animations off.
- **The user wins.** A panel they close or change stays that way until this work is done. A small dot on its button at the top says "the agent
  is working here", one click brings it.
- Off for good: "Open panels by themselves" in the ··· menu at the top and in Settings. On at first.
- Not in a sub-chat that runs in the background, not in Mission Control, and not over a panel that is popped out on another screen.

**As built (2026-12-28), `app/src/workspace/previews.rs`.** Work belongs to the chat that leads: what its sub-chats do opens panels only while that chat is in front, and the
Video panel shows the video they work at, unless the user has opened another one there. Three things open a panel: a tool of that panel is used, a first video, game or phone app
appears in the folder (looked at every 5 s while files are written, and at the end of the turn), or the user plainly asks for one. The words are read without a model:
"make a trailer from these clips" opens the Video panel, "make a website for my game" and "how do I make a video?" open nothing, and in a folder where a program is built
words alone open nothing unless it holds a video, a game or an app already. The next panel takes the place of the one that opened by itself, never of one the
user opened or clicked into. Where there is no room, only the dot is shown. What the user closes stays closed until the leading chat's next turn.

### 13.9 Quality passes

QP (the quality pass button in the chat, 3, 6 or 12 rounds) has its own plan, `docs/qp-plan.md`. For a video each round uses the tools here: `video_check`,
`video_look cuts`, `video_hear`, then improvements, then the same looks again beside the ones before.

### 13.10 How it is built (2026-12-28)

```
 chat ── MCP ──► bhippi-video-tools ── trait Videos ──► bhippi-video-ui/agents.rs ──► the open video (Cut) ──► the pane
                        │                                (asks the app's own thread)       history, file, pointers
                        └── Glances ──► bhippi.exe --video-look ──► pictures and sound of any version of it
```

- **The tools know no window.** They ask for a video as it is now, and give it commands. Behind that stands the same open video the pane shows, with
  one history; a pane that is closed changes nothing. In tests a plain file stands there.
- **Who an agent is**: its chat (`chat-<number>`), with the name the chat has in the app ("Venus"). Helpers are chats of their own.
- **Which video**: the one that is named; else the one this chat worked on last; else the one the user has open; else the only one. Otherwise the
  answer lists them.
- **What an agent sees never disturbs what the user sees.** Pictures are drawn by `--video-look` from the text of the video, so a version that is only being tried
  out can be looked at as well. Files are read from their editing copies, or themselves while there are none.
  A film that takes the process down is found and left out, and the answer says which one it was.
- **`video_run` is one step**, all or nothing. Files that are named in it are looked into first. It answers with what changed, in the words of `video_read`, what
  others did since the last time, and a small row of pictures.
- **An agent in a folder of its own** (a sub-chat in a worktree) works on the project's video all the same. Files that lie only in its own folder are copied to the same place in the
  project when they are put on the timeline, with another name if one with other content is there.
- **Two on one clip.** The user has touched it in the last 5 seconds, or somebody else has changed it since this agent last read it: nothing is done, and the answer
  is the clip as it is now. Asked again with that knowledge it is done.
- **Pointers are a replay.** Each step tells the timeline who did what, with the video before and after. The timeline keeps what is new back, clip by clip, until the
  pointer is there, at most 1.5 s in all; the file has it from the first moment.

---

## 14. The UI

The mockup is the reference. Sizes come from `bhippi-ui/src/theme.rs`; colours are today's greys.

### 14.1 Principles

1. **Two things on screen**: the picture and the timeline. Library (left) and Settings (right) slide in and out.
2. Icon buttons with tooltips, grouped in raised pills; numbers as label and value (AGENTS.md rule 11).
3. The main timeline stays short: what belongs together goes into a comp (§14.12).
4. Quiet colours by kind, all equally soft, so the thumbnails are the brightest thing. Green only for what is live: the
   playhead while playing, the first agent, the ready line.
5. Everything can be done by mouse, by key, and by asking.

### 14.2 Preview and play bar

- The picture sits in the middle on a darker ground, always as large as fits, any ratio.
- Under it one row in three parts: **time** left (`00:12:08 / 00:36:00`, click to type), **play in the exact centre** with
  previous cut, frame back, frame on and next cut beside it, **sound, loop, guides, draw, shape, timeline on or off, full screen** right.
- Click a title or a layer in the picture to move, scale or turn it there, with centre and edge snapping. Double-click
  text to type. Guides: thirds, centre, safe areas for phone apps.
- While trimming, the picture shows the frame at the edge being moved.
- **As built:** the time can be typed (`12.5`, `0:12`, `1:02:03`, `+2`, `-12f`). What is chosen in the picture has corners to make it larger, a handle over it to turn it, and a ring for the part that is
  always in view; Shift keeps to eighths of a turn, Ctrl lets go of the snapping; what has keyframes gets one here. Subtitles go up and down together. In a narrow pane buttons go one after the other,
  least needed first, so that nothing ever lies on the play button (§14.16).

### 14.3 Timeline

- Top to bottom: Subtitles, Titles, Overlay, Picture, Voice, Music, Effects. More layers of every kind with +, by dropping between two rows,
  or by themselves when a place is taken. Heads: name, and on hover eye or mute, solo, lock; a menu to move, name, fold and remove.
- Tools: select (V), cut (C), ripple (B), slip (Y); snapping (N), voice with its subtitle (Shift+L); marker (M); keyframe lanes (U); the video as
  text (T). Zoom right.
- Clips: rounded, thumbnails on picture, waves on sound, words on text. Name only when there is room. Grips on hover.
- Fades by pulling the top corners. Transitions sit on the cut. The volume line can be bent.
- Snapping to edges, the playhead, markers and beats, with a thin line and the distance.
- **The strip at the bottom** shows the whole video small: drag its window to move, its ends to zoom.
- Right-click: Split, Duplicate, Close the gap, Speed, Unlink sound, Replace, Make a comp, Save to Kit, Ask about this. In a low window the menu
  scrolls and never leaves the screen.
- "Ask about this" puts the clip and its times into the chat, as in the Game pane.
- **As built, beyond this:** the playhead stands in the strip at the bottom too; Ctrl+C and Ctrl+V; "Take its sound out", "Unlink", "Link them"; a click on one of several chosen clips leaves only that one;
  a click on the middle of a transition chooses it, a double click opens its settings; Alt copies while moving; clips can be drawn into a new layer between two others. An undo chooses again what it brought back.
  A layer gets a name by a double click on it, F2 or its menu, and its own one back when the field is left empty. Still open: bending the volume line, snapping to beats (VE7.4), "Save to Kit" (VE6).

### 14.4 Library and Settings

- **Library** (left, eight icons): Media, Text, Subtitles, Effects, Transitions, Sound, 3D, Kit. Tiles are live pictures;
  hover plays them; click adds at the playhead; drag puts them anywhere. Effects and looks have a switch **On the clip | As a layer**, a group
  "Made with code" and "Write your own".
- **What agents can use**: the button with the lightning in the panel's header lists the agent tools with examples that can be changed and run by hand.
- **Settings** (right) appear for what is selected: Motion, Speed, Colour, Effects, Sound, or Text. Drag a number to change
  it, double-click to type, double-click the name to reset, the diamond for a keyframe.
- **As built (2026-12-28):** the library has six groups; 3D and Kit get their button when there is something in them. Media shows films in their own shapes and scrubs through them under the mouse, lists comps, and
  takes files and folders dropped from the desktop. Titles, looks, effects and transitions play on hover, drawn from this video's own pictures. Everything can be clicked or dragged, onto the timeline or onto the
  picture, and shows what it will do before it is let go. Subtitles are a list: Enter splits a line. The settings set one clip or many at once; fades stand under Motion; below 840 px of width one side is open at
  a time, below 620 px it lies over the picture.

### 14.5 History

A git line of what happened: one dot a step, in the colour of who did it, branches for versions. Click a dot to see the
video as it was, then go back to it or undo only that step.
**As built:** a list under a button of the header, newest on top, other versions as lines beside it, later steps dimmed, who and when in the tooltip, Up and Down walk along it. A click goes there; nothing is lost by it.
Undoing one step out of the middle is a command of the history already and gets its button with the agents (VE4.14).

### 14.6 All videos (in Files)

- Files gets filters: All, Code, Pictures, 3D, **Videos**, with **New video** in the same row. Videos shows everything made in the project (or all
  projects) as a wall of pictures in their own shapes, each with a good frame as its poster (not the first, which is often black).
  Moving the mouse over one scrubs through it. The row wraps when the panel is under 600 px.
- Cards show name, length, shape, when, and who is editing it now, with their pointers moving on it.
- Click a video: preview and timeline open. Click a finished file: the viewer opens. New video: pick a shape or a recipe.
- **Finished files** are in `exports`, with "Made in 5.4 s", size and shape. A file that is there is never written over; the new one gets a number.
- The Video pane's own name button opens the same wall, so another video is two clicks away.
- **As built with VE1:** a film button in the head of Files shows and hides the wall, and it comes by itself when nothing else is open there and the
  project has videos.
- **As built with the pane (2026-12-28):** three parts under each other: the videos that can be edited (their picture is a good moment of the video itself, scrubbed under the mouse, with who touched it
  last), "Exported" (finished films and GIFs), "Video files" (everything else). One field finds in all three; the arrows and Enter work from it. **New video** asks only for the shape (eight, or "Let the
  agents make one", which begins a message). A right click opens, renames, copies, shows the folder and deletes; deleting goes to the system's bin after a question. What Files opens with a timeline takes the
  place of the Files panel in the same size, and the name in the Video panel's header leads back to the same wall. Filters for code, pictures and 3D are left out for now: the tree and the search of Files do that.

### 14.7 One video in Files

Large picture, a strip of its frames to scrub on with the wave under it, frame by frame keys, speed, loop. Facts as label
and value (size, rate, length, codec, weight). Buttons: Edit on a timeline, Add to a video, Save this frame, Show in folder,
Ask about this. Files that cannot be read say why and what would help. Sounds get the same view with their wave as the picture. A film that is made anew
while it is open keeps its last picture, says so, and shows the new one as soon as it is whole. The two buttons for a timeline come with the Video pane.

### 14.8 States

Empty (say what you want, drop files, or pick a recipe), making editing copies (a line along the clip that grows, and "Preparing 3 files, 40%" beside
the name), missing file (hatched clip, "Find it"), editor restarting, export running (Background tasks) and finished (Show in folder, Copy, Share to chat).

- **Files are watched**, also while the video is open. One that was written anew, as when an agent renders a shot again, is shown by itself; is it
  shorter now, its clips are fitted. That is a step of "The file" in the history. One that comes back is used again without a word.
- **A file that is gone**: its clips are hatched and keep their names, the picture says which file is missing, and the header how many. "Find it" looks through the
  project first, by name and by what is in it, and takes all it finds in one step. Only for what is not there it asks for the file, and then looks beside that one too.
- **The video's own file**: a mistake in its text, taken away, or cannot be written. Each is said beside the name, and a click helps: shows the line, writes
  it again, tries again. A text with a mistake can be mended or dropped in §14.15; a dropped one is kept beside it as `….broken.json`. When nobody knows a
  version without the mistake (no history), the video opens with its text, the line marked; nothing is written until it was mended.
- **The player** is started again by itself when it stops, and goes on where it was. Stops it several times in a row, a card in the picture says so, with
  "Try again". A film that cannot be read says why, with "Try again" and "Use another file".
- **An export** has a card in the corner, over the desk and over the wall: each file with its own line, how long it still takes, a cross that stops it ("Go on" picks it up again). Ready it says how long it
  took and how large it is, with play, folder and "Show in Files", and goes by itself after a while; while a film is looked at it steps aside. Quitting Bhippi meanwhile asks first.

### 14.9 Keys

| | |
|---|---|
| Playing | Space play · J K L back, stop, on (the same key again: 2, 4, 8 times as fast, without sound) · ← → one frame, with Shift ten · Home End · ↑ ↓ previous and next cut · R loop |
| Tools | V select · C cut · B ripple · Y slip · N snapping · Shift+L voice with its subtitle · U keyframe lanes |
| Cutting | S split here · Q W trim the start, the end to here · Del remove · Shift+Del remove and close the gap · Ctrl+D copy after · I O range · M marker |
| Comps | Ctrl+G make · Ctrl+Shift+G take apart · Ctrl+↓ go in · Ctrl+↑ or Esc go out · F2 on a tab: rename |
| Seeing | Ctrl+wheel, + − zoom · Shift+Z whole video · **H hide or show the timeline** · T the video as text · D draw on the picture · F full screen |
| Rest | Ctrl+Z, Ctrl+Shift+Z · Ctrl+E export · ? this list |

**Space always plays**, also right after a click on a button. Only for someone who walks with Tab do Space and Enter press the button that has the
keyboard, and only then are rings drawn round it. Esc closes every menu, also from a field inside it, and the keyboard goes back to where it was.

### 14.10 The chat beside the video

**It is Bhippi's own chat, not a copy.** The Video pane opens beside the running chat like every other pane; the message box, model picker, modes, queue, helpers and
rewind are the same code. What comes with video work shows in the forms the chat has already:

- Edits are steps with counts, `+10 −5`, which are lines of the video's text file. Pictures from `video_look` are small thumbnails behind the step.
- `video_check` is the "Checked · 4 passed" pill. A finished video is a player in the answer, with a click to open it here.
- A `/` group "Video" (first cut, subtitles, check, export …). The + menu gets "Frame at 0:14" and "Draw on the picture".
- **Rewind** offers "Chat and video", "Only the video", "Only the chat". The way there stays in the history as a branch.

**As built (2026-12-28).**
- Every step says what it does in plain words, whoever the provider is: "Edit `Dusk Camp` +10 −5", "Make a first cut of …", "Look at `0:04, s2`", "Listen to …", "Try 3 versions side by
  side". The counts come from the first line of the tool's answer: the lines of the video's text file that are new and gone. The line that sums a group up reads
  "Edited **Dusk Camp** +20 −10, looked twice, checked it". Opened, a step shows its commands, not the package they came in.
- `video_check` shows what it found at its own step ("Nothing wrong", "2 to look at"). There is no "Checked" pill: nothing waits for a check (O31).
- A changed video stands among the files at the end of the answer; a click opens it on its timeline. Exported films play right in the chat, and are listed there too.
- The `/` list has a group "Video": `/first-cut`, `/shape`, `/looks`, `/subtitles`, `/check-video`, `/export-video`. They are ordinary messages that say what is wanted and leave the way to the
  agent; only the last one opens a window. The + menu has "Frame at 0:14" (that picture goes into the message box with its place in words) and "Draw on the picture".
- Rewind is the one the chat has. "Restore code" brings the video back like any other file; an open one takes that as a step, so the way there stays
  (`both_files_are_put_back_as_they_were`).
- What is being exported stands among the background tasks of the Session panel, with its percentage and a stop.
- Selecting clips and asking "make this warmer" works: the selection, the time and the open comp go along (`video_status`).

### 14.11 Notes: draw on the picture

- **D** or the pencil: the picture stands still, a small bar offers pen, arrow, box, words and four colours. Draw, say what should change, Enter. The agent starts there.
- A note is kept with the clip under it: it moves along when the clip moves. A small mark on the ruler and in the picture shows it; clicking brings it back.
- **What an agent gets**: the picture with the marks, the same marks as numbers (parts of width and height), the clip, the time, the words. When it is done it
  marks the note as done and shows before and after.
- Several notes can wait and go out together. Notes are never in an export.
- **As built (2026-12-28, the pane's part):** pen P, arrow A, box B, words T; Shift makes a box a square and turns an arrow in eighths; Ctrl+Z takes the last mark back. A card beside the drawing asks "What should
  change here?" and never lies on what is drawn; Enter sends, Ctrl+Enter keeps it and draws another. While drawing, the bar for playing gives way to the tools. It works in full screen too.

### 14.12 Comps and their tabs

- A comp is a video inside the video: many layers in **one clip** on the main timeline, with a small picture of the whole inside.
- **Make**: pick clips, Ctrl+G; or "Tidy up", which finds what belongs together. **Open**: double-click, Ctrl+↓. It becomes a **tab** over the timeline, and the
  timeline shows what is inside. The main video is always the first tab and cannot be closed. No comp open: no row of tabs.
- **Tabs** close with their cross or the middle button, and scroll when there are many, with soft edges and a button that lists and finds every comp.
  Tabs get narrower first and cut their names in the middle ("Fire…side 2"); the open one keeps its full name and is always in view.
- The preview shows the comp alone. Wanted in the app, not in the mockup: a switch that shows it in its place in the whole while it is edited.
- Used twice: a change shows in both. "Make it its own" gives one a copy. Taking a comp apart puts its clips back where they were.
- Sound works inside comps, and the comp's clip has one volume for all of it. Transitions work between a comp and a shot.
- Export always takes the whole video, whatever tab is open.

### 14.13 Deleting looks good

A deleted clip, layer or comp **falls to dust**: small pieces of its own picture come loose from right to left, drift up and fade, while the other clips glide together.
In the preview the part that goes does the same. Over in 860 ms, at most 2,600 pieces however much is deleted. The edit itself is done at the first moment:
playing, clicking and Ctrl+Z work at once. Not for undo, for moving into a comp, or for agents' trims; off with animations switched off.
**As built:** the picture falls apart only where it is different without the clip, and only when the clip was under the playhead; is nothing left at all, the whole picture falls. It costs 0.12 ms a frame on the
timeline and 0.34 ms in the picture, and once 18 ms to compare the two pictures (not optimised, 144 pictures a second).

### 14.14 Hiding the timeline

- A button in the play bar and **H**. The timeline slides away, the picture grows into the room, play stays in the middle.
- A **thin line** stays under the picture: one piece for each shot, the played part white, markers as dots. It can be clicked and dragged, so moving through the
  video always works.
- **By itself** when the picture would get less than about 150 px of height, and back when there is room, with 26 px of slack so nothing flickers while a window is
  resized. At the smallest window (900×560) this gives the picture 553 px of width instead of 176.
- **The user wins**: opened or closed by hand it stays so, also after resizing. What needs the timeline (the text, keyframe lanes, opening a comp, dragging something in) brings
  it back. An agent never does.
- While it is hidden nothing of it is painted.

### 14.15 The video as text

T or the `</>` button turns the timeline into its text (§5): one clip a line, colours by kind, the line under the playhead marked. Typing changes the video as soon as a line is
right; a wrong line gets a mark and a plain reason, and the last good version keeps playing. It is the same file the agents read and write.
**As built:** a click into a line puts the playhead and the choice there, and the other way round; lines that others changed have a bar in their colour. "Back to the last good text" drops a mistake. What is typed is one
step after the other in the history.

### 14.16 Small panels

What gives way, in this order: one side panel instead of two (picture area under 840 px) → frame buttons beside play → volume slider → loop and guides → the length → the
timeline (§14.14). The library's buttons stand in up to three columns when it is low. Under 980 px of window the chat and the pane take turns, as in the app
today. Never: a cut button, a word broken in the middle, two things on top of each other. Tested at 1920×1080, 1560×920, 1366×768, 1280×800, 1100×760,
1000×700, 900×560, and in phone widths.

---

## 15. Export

- **Shapes**: 16:9, 9:16, 1:1, 4:5, 4:3, 21:9, 2.39:1, or **type any ratio** (19:6 too) or any size from 16 to 8192 px a side.
- **Several at once**: tick wide, phone and square, get three files. Each shape remembers its own framing: every clip keeps
  its focus point in view, moving if it has to, and titles stay inside the safe area. Set by the agent, changeable by hand.
- **Presets**: YouTube 1080p and 4K, Shorts / Reels / TikTok, Square, Feed, Cinema, GIF, pictures, sound only,
  see-through (for other editors). Under "More": frame rate, codec, quality, "fit under … MB", loudness, subtitles.
- **Codecs**: H.264 everywhere. HEVC and AV1 when the PC offers them. ProRes, WebM and unusual ones when FFmpeg is there. Bhippi
  tries each encoder with a few frames once, and shows only those that work.
- **GIF** is a real one: up to 640 px wide, 15 pictures a second, its own 255 colours, one see-through colour for what stays the same.
- **Subtitles**: in the picture, as an `.srt` beside the file, or none.
- **Always from the originals**, in full quality, in the background. You can keep editing: the export uses the video as it
  was when it started, and always the whole video, whatever comp is open.
- **Stop and go on.** What was finished before a stop, a crash or a restart is kept and used.
- **Never over an old file.** The name is taken: "trailer 16x9 2.mp4".
- **Checked after writing**: the file is opened again; length, frame count, sound length and the first and last frame must match.
- Also: `.otio` for Premiere Pro and others, `.srt`, each track as WAV, or a still.
- **As built (2026-12-28):** a window over the pane (Ctrl+E). Left the shapes, each shown with a picture from the video as it will be cut, any number ticked, any other typed; right Resolution (720p,
  1080p, 4K), Quality (Small, Good, Best, or a limit in MB), File (H.264, HEVC, GIF, and under "More" AV1, WebM, ProRes, lossless, pictures, WAV, M4A, MP3, FLAC, only those that work here), Frame rate,
  Subtitles, Loudness, and Part when a range is marked with I and O. It says the expected weight, what this PC cannot play, and which files are missing, with "Find them". What was chosen is there the next
  time. Finished files lie in `videos/exports`. Presets by the name of a platform are left out: a shape and a resolution say the same in fewer words. Still open: `.otio`, single tracks, a still from here.

### 15.1 Fast

Measured in the mockup (§20): drawing one Full HD picture takes about 1.2 ms on a free graphics card; **the encoder is what everything waits for.** So:

1. **The picture never leaves the card.** The compositor's texture goes straight into the encoder chip (NVENC, AMF, Quick Sync through Media Foundation; VideoToolbox on
   a Mac). In the mockup this alone was twice as fast as going through a canvas. Reading it back to memory first is the slow way (plan B, R2).
2. **Reading ahead.** Originals are decoded by the chip too, a few pictures ahead, so drawing never waits for a file.
3. **Pieces of about 2 seconds**, each starting with a full picture and marked with a fingerprint of everything in it. After a change only the pieces with another
   fingerprint are made again; the rest is copied into the new file. In the mockup an export without a change takes 0.2 s.
4. **Untouched stretches are copied**, not encoded, when an original already has the right format, size and rate.
5. **Several shapes in one go** share reading, sound and everything that looks the same.
6. **Sound is mixed once**, ahead of the pictures (0.2 s for 36 s in the mockup), and is the same in every shape.
7. **Ahead of time, only if wanted**: while nobody works, finished pieces of the shape used last are prepared in the background. Off at first, because of the weak power
   supply, and never while something else uses the card.
8. **What the chip refuses** gets a second try with other settings before the slow way in software. Seen in the mockup: NVIDIA's chip refused pictures larger than Full HD at 60 a
   second as asked by the browser, and took them when told "30 a second, half the bits": 13 ms a picture instead of 105 ms.

A quiet mode for the export (one piece at a time, below normal priority) starts by itself while the user plays or drags.

**As built (`bhippi-film/src/export`):** the processor puts the pictures together (D7) and the encoder takes them from memory, so the way of point 1 is not needed: the numbers in §20 are the same as the
mockup's. Reading, drawing and packing are three rows of threads that hand pictures on; files that show the same moments share the reading and the drawing. A piece is about two seconds and ends where a clip
begins if there is a cut close by, so pieces behind a changed clip stay good. Each encoder has three ways to be asked, then Windows' own, then FFmpeg. The process is started again when it dies, the third
time without the chip. Point 4 (copying untouched stretches) and point 7 (ahead of time) are open.

### 15.2 Faster (O37)

The 4K stress test showed three brakes: a film was opened again whenever a clip had grown by 5%; two clips of one film did not share what was read because they wanted it at slightly different sizes, so
the reader jumped back and forth and unpacked about nineteen times as many pictures as are seen; and the processor needed up to a second for a heavy picture. So:

1. **Sizes are counted**: a film's picture is kept as large as it is, half as large, a quarter …, and whoever needs it smaller takes the next larger one.
2. **It is known ahead who needs a picture**: it is read once, as large as anybody needs it in the next moments.
3. **The film chip unpacks, the card draws, the encoder chip packs, and the picture never leaves the card** (§15.1 point 1, now built). Without a card everything goes the old way.
4. **Backwards** a film is read in stretches of 24 pictures.

### 15.3 Any format (O38)

Out: MP4, MOV, MKV, AVI, WebM, TS and others as the case, H.264, HEVC, AV1, VP9, ProRes and others in it; MP3, M4A, WAV, FLAC, OGG, Opus, AIFF; GIF, animated WebP and PNG; single pictures as PNG or JPEG.
In: everything the system or FFmpeg can read, known by its ending and looked at by its content.

**Colours**: files are written as BT.709 in the limited range players expect, and marked so. The mockup's files are full range, as browsers make them.

---

## 16. Budgets (first targets; measured values go to §20)

| Item | Target |
|---|---|
| Scrubbing at 960×540: mouse to picture | p95 ≤ 16 ms |
| Playing 1080p30, 3 picture layers and 2 effects | 0 dropped frames in 60 s on a quiet PC |
| Painting the timeline, 500 clips | ≤ 4 ms a frame, 60 fps while zooming |
| Opening a video of 100 clips, copies ready | first picture < 500 ms |
| A command, from call to file | < 20 ms for one, < 150 ms for a list of 100 |
| Editing copies, 1080p, 6 threads | at least 3× real time |
| Sound against picture | never more than 1 frame apart |
| Agent's pointer behind its work | ≤ 1.5 s |
| Paused or hidden | 0% CPU and GPU, no redraws |
| Editor process memory | ≤ 1.5 GB |
| Export 1080p30, CPU only | at least real time for plain cuts |
| Tool texts for agents | ≤ 1,100 estimated tokens, 0 in chats without video |
| `video_look`: one frame, a sheet of 12 | < 0.1 s, < 0.5 s |
| `video_build`: a 36 s first cut from studied files | < 1 s to the finished timeline |
| `video_run where=…` on 500 clips | < 0.2 s |
| Studying a file, without the descriptions | at least 5× real time on the CPU `[unverified]` |
| The whole job against no tools (§13.7) | target 100×, measured |
| 300 layers, 2,000 clips: one picture of the preview, 960×540 | p95 ≤ 8 ms |
| The same with ten times as many layers | at most 1.2 times as long |
| One change in a video with 20,000 clips, undo too | ≤ 5 ms |
| Painting the timeline with 3,600 layers | ≤ 4 ms, only rows in view |
| Playing 300 layers for 60 s on a quiet PC | 0 pictures left out |
| An agent's effect: from its text to the picture on the timeline | ≤ 0.3 s; a wrong one is refused in the same call |
| Opening a comp as a tab | first picture ≤ 100 ms |
| Export 1080p30 with the encoder chip, 36 s of layers, titles and effects | at least 6× as fast as it plays (the mockup: 5.9 to 6.9×) |
| Export again without a change; after one changed shot | ≤ 1 s; only its pieces |
| Deleting, any amount | the edit ≤ 20 ms; the dust ≤ 4 ms a picture and over in 0.9 s |
| Hiding the timeline | 260 ms, 60 fps, nothing measured twice |

---

## 17. Tests

- **Rules hold under anything**: 10,000 random commands per run; after each one the §5 rules hold, and undoing all of them
  gives back the exact first file.
- **The right frame**: test clips carry their frame number as a bar pattern. Read it back after scrubbing, playing, every speed,
  every transition edge and an export. Off by one is a failure. Files with uneven frame rates included.
- **In step**: a clip that flashes and beeps every second; the gap is measured in the export and in playback.
- **Looks**: each effect, transition and title against a stored small picture, with a tolerance.
- **Several writers**: three scripted agents and a scripted user on one video; no lost edit, no broken file, the user wins.
- **Broken files**: cut short, wrong ending, huge sizes, no sound, sound only. Never a crash, always a reason.
- **Smoke screens**: `video-empty`, `video-edit`, `video-agents`, `video-subtitles`, `video-phone`, `video-export`, `video-comps`, `video-note`,
  `video-code`, `video-text`, `video-no-timeline`, `files-videos`, `files-video`. Each looked at.
- **Agents**: with the demo agent on all provider paths first; one real run per provider after the owner's yes.
- **With and without** (§13.7): the same job with these tools and with only a terminal, counted the same way.
- **Many layers**: the stress video of §7.1, at once and ten times over; the budgets of §16; nothing covered that should be seen, nothing drawn that cannot be seen.
- **Code from agents**: 60 good and 60 broken effects and clips (endless loops, no output, wrong names, far too slow, trying to reach the network or a file).
  Broken ones never change the video, never freeze the preview, and the answer names the right line. The export looks like the preview.
- **Comps**: 1,000 random packs and unpacks; the picture and the sound of the whole are the same before and after; a comp never contains itself.
- **Panels that open**: scripted chats for a game, a video, a phone app, a website and plain questions; what the user closed stays closed; the keyboard stays in the chat.
- **Exports**: pictures of the file against the preview, sound to the sample, every shape, stop and go on, one changed shot, no free space, the chip refusing.
- **Every window size** of §14.16 for every screen: nothing cut off, nothing on top of each other. Pictures are looked at, not only counted.
- **Storm**: a seeded run of thousands of random clicks, drags, keys, scrolls and typed words over the whole pane, at every window size, while
  agents edit. Nothing may panic, hang or leave a frame wrong. In the mockup this found four faults that no planned test had found: a stroke
  without a point, a field left while its clip was already gone, Ctrl+Z in the middle of a demonstration, a circle a hair below size zero.
- **A round that finds nothing.** Every phase ends with a full round of all of this. Something turned up: fix it and go round again, until a round is clean (O30).

---

## 18. Phases and tasks

### 18.0 One glance

| Phase | What you get at the end | Size | Done |
|---|---|---|---|
| VE0 | Measurements: is every plan here fast enough? | S | 0 / 8 |
| VE1 | **Look at videos** in Files, the wall of videos, smooth scrubbing | M | 9 / 10 |
| VE2 | **Edit by hand**: the Video pane with preview, sound and timeline, any number of layers, comps | XL | 3 / 21 |
| VE3 | **Export**, first version, and fast | M | 0 / 11 |
| VE4 | **Agents edit**, fast, with pointers, several at once; notes; panels that open | XL | 1 / 23 |
| VE5 | Titles, subtitles, transitions, colour, effects, keyframes, cutting by words, things made in code | XL | 0 / 18 |
| VE6 | The Kit and recipes | M | 0 / 7 |
| VE7 | Sound: ducking, cleaning, loudness, beats | M | 0 / 6 |
| VE8 | 3D shots, Blender, AI clips, the director's films | L | 0 / 7 |
| VE9 | Every shape, other editors, macOS, guide | M | 0 / 7 |
| VE10 | Faster, sharper, any format; saves itself; small copies | L | 0 / 12 |

Each phase can be used by itself. VE1 to VE4 are the heart; after VE4 the owner can already ask for a video and watch it being cut.

### 18.1 VE0 — Measurements

- [ ] **VE0.1** Media Foundation reader: open H.264, HEVC, AV1 and VP9 files, exact frame at a time, with and without hardware. Which need a Store extension.
- [ ] **VE0.2** Editing copy format: write and read one, time per frame, size for 5 real clips (phone, screen recording, game, anime, film).
- [ ] **VE0.3** Encoders on this PC through Media Foundation: which exist, which really run (test when the GPU is free: it was fully busy on 2026-12-26).
- [ ] **VE0.4** GPUI: painting 960×540 and 1920×1080 frames at 60 fps from shared memory; memory stays flat over 10 minutes.
- [ ] **VE0.5** GPUI: a canvas timeline with 500 clips, 2,000 thumbnails and waves, zooming at 60 fps.
- [ ] **VE0.6** Compositor: 3 layers, 2 effects, at both sizes. (Decided: the processor does it, D7. First numbers in §20; once more when the PC is quiet.)
- [ ] **VE0.7** Sound clock: steady position from `cpal`, start under 50 ms, still in step after 10 minutes.
- [ ] **VE0.8** Results in §20, budgets in §16 corrected, decisions changed where the numbers say so.

### 18.2 VE1 — Look at videos

- [x] **VE1.1** `bhippi-film`: one reader interface with Media Foundation, FFmpeg as a program, and stills behind it; facts of a file; clear errors.
  (2026-12-27, `cargo test -p bhippi-film`, 41 passed, among them `every_picture_in_its_order`, `any_moment_gives_its_picture`, `a_film_that_was_cut`, `a_phone_held_upright_is_upright`,
  `sound_is_where_it_belongs`, `what_is_wrong_is_said`. Every test film carries the number of each picture in its picture, and tones at known times.)
- [x] **VE1.2** The process `bhippi.exe --video` inside the load limit: start, stop, crash and restart, frames through `bhippi-frames`.
  (2026-12-27, `it_hears_everything_and_gets_up_again`, `it_is_given_up_when_it_dies_and_dies`, `it_ends_when_nobody_needs_it`, `a_film_that_kills_the_player`, `words_come_through`,
  `frames_arrive_whole_and_only_once`, `frames_never_tear_under_load`.)
- [x] **VE1.3** Editing copies in the background: queue, progress, limit, cleaning, never on C unless the project is. (No pause: they run below everything else, and one that
  nobody wants any more is left.)
  (2026-12-27, `copies_one_after_the_other`, `every_picture_is_in_the_copy_at_its_time`, `large_ones_become_small_and_stay_as_they_look`, `stopped_and_broken_ones_leave_nothing`,
  `copies_follow_their_film_and_make_room`, `long_films_get_smaller_pictures`, `copies_stay_with_their_project`.)
- [x] **VE1.4** Thumbnails and waves as strips, from the copy, kept in the cache.
  (2026-12-27, `a_look_at_every_film`, `a_black_picture_is_no_poster`, `sound_can_be_played_from_anywhere`, `pictures_fill_the_row_and_keep_their_shape`.)
- [x] **VE1.5** Sound playing with the picture; volume, mute, speed.
  (2026-12-27, `it_shows_what_is_heard`, `any_moment_at_once`, `every_speed_and_backwards`, `faster_and_slower_sound_the_same`, `it_stays_in_time`, `it_begins_and_ends_softly`,
  `a_part_over_and_over`, `loudness_comes_back`.)
- [x] **VE1.6** The viewer in Files (`ShownView::Film`) and the side view, as §14.7.
  (2026-12-27, screens `files-video`, `files-video-tree`, `files-sound`, `files-video-side` looked at in dark and light; `a_film_fills_its_room_in_its_own_shape`,
  `every_picture_has_its_own_place`, `a_question_names_the_file_and_the_moment`, `a_picture_is_saved_beside_others`, `a_film_in_use_can_be_written_anew`.)
- [x] **VE1.7** The wall of videos in Files, as §14.6: own shapes, hover to scrub, search, sort.
  (2026-12-27, screen `files-videos` looked at; `it_finds_videos_and_nothing_else`, `rows_are_filled_from_side_to_side`, `only_what_is_in_view_is_drawn`, `cards_and_viewer_agree`.)
- [x] **VE1.8** New icons (`Film`, `CutInTwo`, `Ripple`, `Slip`, `Diamond`, `Wave`, `Subtitles`, `Ratio`, `Magnet` exists as `SnapMagnet`) in the app's line style.
  (2026-12-27, 25 of them in `icons.rs`, the ones for the timeline too.)
- [x] **VE1.9** Smoke screens `files-videos`, `files-video`; the frame and sync tests of §17.
  (2026-12-27, five screens with scripted hands, `bhippi-hands`; `every_picture_in_its_order`, `any_moment_gives_its_picture`, `it_follows_what_is_heard`, `without_sound_it_goes_by_itself`.)
- [ ] **VE1.10** User guide page. **Done when** the owner scrubs a 4K phone video in Files and calls it smooth.
  (The page is written: `docs/USER-GUIDE.md`, "Videos and sounds". The owner's look is open.)

### 18.3 VE2 — Edit by hand

- [x] **VE2.1** `bhippi-video`: the file, its rules, load, save, versions of the format.
  (2026-12-27, `cargo test -p bhippi-video`, 109 passed: `the_plans_example_reads_and_writes_the_same`, `mistakes_name_their_line`, `small_things_are_put_right_and_said`,
  `saved_and_opened_by_chance`. Every random part ran 200 times over with other numbers, in the release build: no fault left.)
- [x] **VE2.2** The commands for video, sources, tracks, clips, markers, motion and sound basics, with errors and dry run.
  (59 commands, `every_command_is_there_once_and_explained`, `all_or_nothing_and_said_where`, `it_says_what_it_did`, `ten_thousand_commands_by_chance`; how they differ from the first table: §6 "As built".)
- [x] **VE2.3** History, undo per person, crash recovery, changes from outside.
  (`everybody_takes_back_their_own_last_step`, `three_writers_by_chance`, `as_if_one_had_never_been_there`, `undoing_ten_thousand_commands`, `nothing_is_lost_when_it_is_stopped_in_between`,
  `somebody_changes_the_file`, `a_mistake_in_the_text_changes_nothing`.)
- [x] **VE2.4** The compositor: layers, motion, opacity, crop; frame cache and the ready line.
  (What is seen at a moment is decided in the document, `seen.rs`, for preview, exports and agents alike: from the top down, until a picture fills everything; fades, transitions,
  comps; and a mark that stays the same as long as a moment looks the same. `the_short_way_shows_the_same`, `the_same_picture_as_before`, `from_one_picture_to_the_next`, `through_comps`.
  Drawing is done (`bhippi-film/src/draw`, 51 tests): clips at their places, colours and looks, all sixteen effects, all ten transitions, titles and subtitles, effect layers, comps; compared picture by
  picture with the approved page. `effects_on_everything`, `a_green_screen_shows_what_is_behind`, `a_word_with_light_around_it`. 2026-12-28: finished pictures are kept and found again,
  twelve ahead are made ready, and the line on the ruler shows it: `any_moment_and_what_is_ready`, `it_changes_while_it_plays`, `late_is_better_than_never`, `smaller_before_any_is_left_out`,
  `whatever_is_done_by_chance`; numbers in §20.)
- [x] **VE2.5** The mixer: clips, tracks, fades, mute, solo, level bars.
  (What is heard at a moment, and how loud, is decided in the document, `heard.rs`: `what_sounds_and_how_loud`, `fades_and_ways_between`, `faster_slower_and_backwards`, `through_comps`,
  `music_steps_back_for_a_voice`, `hundreds_of_sounds_at_once_take_no_time`. The mixer itself, 2026-12-27: `every_sample_in_its_place`, `whatever_is_asked_in_whatever_order`, `never_too_loud`,
  `faster_and_slower_and_backwards`, `a_speed_that_changes`, `another_version_while_it_plays`, `two_hundred_at_once` (ten seconds of 210 sounds in 0.83 s, not optimised). Level bars: `bars_show_what_is_heard`.)
- [ ] **VE2.6** The Video pane in the panel system: `PaneTab::Video`, top bar, pop-out, saved with the project.
- [x] **VE2.7** Preview and play bar (§14.2).
  (2026-12-28, looked at in the trial window in both themes and many sizes: `a_picture_is_never_pulled_out_of_shape`, `nothing_lies_on_the_play_button`, `every_time_can_be_typed_back`, `one_piece_for_every_shot`,
  `small_differences_are_made_up_for_softly`, `any_shape_can_be_typed`.)
- [x] **VE2.8** Timeline painting: tracks, ruler, thumbnails, waves, playhead, the strip at the bottom.
  (2026-12-27: `everything_is_found_where_it_is_seen`, `numbers_never_touch`, `pictures_stay_when_a_clip_gets_another_start`, `far_out_of_view_nothing_is_done`, `a_close_one_stands_in_until_the_right_one_is_there`,
  `thousands_become_a_few_bars`; compared with the approved page side by side.)
- [x] **VE2.9** Timeline hands: select, move, trim, cut, ripple, slip, snap, link, several clips, right-click, scrolling.
  (`a_clip_goes_where_it_is_pulled`, `onto_another_layer_or_a_new_one`, `ends_are_pulled`, `linked_clips_go_along`, `fades_and_markers`, `a_keyframe_keeps_what_it_is`, `it_sticks_to_the_closest`,
  `what_is_under_the_mouse_stays_there`; every tool tried with scripted hands. What is open: §14.3.)
- [x] **VE2.10** Moving things in the picture itself.
  (`a_picture_lies_where_it_is_drawn`, `a_title_is_pulled_to_the_middle`, `a_corner_makes_it_larger`, `a_handle_over_it_turns_it`, `what_has_keyframes_gets_one_here`, `another_part_of_a_wide_picture_is_seen`,
  `subtitles_go_up_and_down_together`; tried with scripted hands in 16:9 and 9:16.)
- [ ] **VE2.11** Library: Media (drop files, folders, from Files and chat). Settings: Motion, Speed, Sound.
  (Built and tried, 2026-12-28, with the groups of VE5.11 too: `a_click_puts_it_at_the_needle_and_covers_nothing`, `effects_go_onto_a_clip_or_over_all`, `a_way_goes_onto_the_nearest_cut`,
  `every_tile_shows_something_of_its_own`, `every_number_can_be_set_by_its_command`, `what_is_typed_is_understood`. Open: dragging in from Files and the chat, with the pane in the app.)
- [x] **VE2.12** Keys (§14.9) and the list behind `?`.
  (2026-12-28: `keys_as_a_mac_writes_them`; every key pressed with scripted hands, Ctrl+E too.)
- [ ] **VE2.13** States of §14.8; smoke screens `video-empty`, `video-edit`.
  Built 2026-12-28, all but the export states (with the export sheet) and the two smoke screens (with the pane in the app). Tried in the trial window with real
  files: three missing files found in the project with one click (one step, "New file and 2 more"), and beside a file picked outside of it; a film deleted, put
  back, replaced by a shorter one (its clip got shorter, step "Read again: Lake at dusk") and by one with other colours while the video was open; a file that is
  no film; the player stopped four times in a row, then "Try again"; a text with a mistake and no history. Tests: `it_is_the_film_that_would_be_seen`, the two of
  `cut::lost`, `a_file_counts_as_new_once_nobody_writes_to_it`, `a_mistake_in_a_text_that_nobody_knows`, `two_that_finish_at_the_same_time` (a fault found on
  the way: a small sound's look and its copy could finish in the same moment and get into each other's way).
- [ ] **VE2.14** The random-command test and the budgets.
  (The document's part is done: `ten_thousand_commands_by_chance` and the budgets of `budgets.rs`, numbers in §20. The player's: `whatever_is_done_by_chance`, 60 rounds without a fault. The timeline's comes with VE2.21.)
- [x] **VE2.15** Any number of layers (§7.1): adding, naming, moving, folding; the sorted search, rows in view only, shared history; the stress video as a test.
  (Done in the document: `layers_by_command`, `twenty_thousand_clips_stay_quick`, `the_stress_video_stays_quick`. In the timeline, 2026-12-28: folding, moving, adding and removing layers, rows in view only:
  `thousands_of_layers_are_laid_out_at_once`, `many_scroll_and_stay_readable`, `empty_layers_step_back_where_it_is_tight`. Naming one by hand: `a_layer_gets_a_name_and_loses_it_again`, tried with a double
  click, F2 and the menu.)
- [x] **VE2.16** Comps in the file and in the commands (§5, §6): make, tidy up, take apart, own copy, rename, remove; sound and transitions through them.
  (Done in the document: `comps_from_commands`, `comps_and_undo`, `comps_lie_in_one_another_only_so_deep`, and `packing_and…`: packing and unpacking by chance changes neither what is seen nor how loud it is.
  Heard and seen, 2026-12-27: `through_comps` (seen, heard), `comps_open_like_tabs`.)
- [ ] **VE2.17** Tabs for open comps (§14.12): narrow, scroll, list, close, rename, keys. Smoke `video-comps`.
  (Built and tried: `the_same_moment_in_a_comp_and_back`, `a_clip_that_shows_a_part_faster`, `long_names_keep_their_end`, `a_comp_says_what_is_in_it`. The smoke screen comes with the pane in the app.)
- [x] **VE2.18** Falling to dust (§14.13), on the timeline and in the preview, off with animations off.
  (2026-12-28: `it_is_over_in_time_and_never_too_much`, `the_right_side_goes_first_and_up`, `nothing_is_missing_until_it_comes_loose`, `only_what_is_gone_falls_apart`, `a_whole_picture_is_not_too_much`,
  `what_is_seen_decides_how_small_the_pieces_are`, `only_what_somebody_deletes_counts_as_deleted`; looked at step by step, one clip and all at once, standing and playing, light and dark.)
- [ ] **VE2.19** Hiding the timeline (§14.14): button, H, by itself, the thin line. Smoke `video-no-timeline`.
  (Built and tried: `it_goes_away_by_itself_when_there_is_no_room`, `what_somebody_wants_wins`, `its_height_leaves_room_for_the_picture`, `one_piece_for_every_shot`. The smoke screen comes with the pane in the app.)
- [x] **VE2.20** The video as text (§14.15), both ways.
  (The document's part is done: `the_plans_example_reads_and_writes_the_same`, `from_one_text_to_the_other`, `a_mistake_in_the_text_changes_nothing`, `somebody_changes_the_file`. The view,
  2026-12-28: `lines_that_follow_each_other_are_one`, `what_is_below_moves_along`, `only_what_is_different_moves`, `it_says_what_stands_on_which_line`, `what_is_typed_is_a_step_of_the_one_who_typed`,
  `a_text_with_a_mistake_can_be_mended_or_dropped`, `a_file_that_nothing_is_said_about_is_looked_into`; typed into with scripted hands, also while others changed the same video.)
- [ ] **VE2.21** Every size of §14.16. **Done when** a 2-minute video with 60 clips can be cut without a stutter, and the stress video plays.

### 18.4 VE3 — Export, first version

- [x] **VE3.1** `bhippi.exe --video-export`: originals, full quality, below normal priority, pause and stop.
  (2026-12-28, `cargo test -p bhippi-film --lib -- export`, 77 passed: `exports_are_made_one_after_the_other_by_another_process`, `it_waits_stops_and_goes_on`, `a_process_that_dies_once_goes_on_by_itself`,
  `a_film_that_kills_it_is_said_by_name_and_the_next_one_is_made`, `a_program_that_cannot_be_started_is_said`.)
- [x] **VE3.2** H.264 and AAC in MP4 through Media Foundation; try each encoder once.
  (`each_way_an_encoder_is_used_gives_the_same_pictures`, `it_says_what_can_be_made_here`, `a_system_without_encoders_exports_through_ffmpeg`. HEVC too, by the chip.)
- [x] **VE3.3** The export sheet: shapes, any size, rate, quality, expected weight.
  (`the_video_itself_is_chosen_at_first`, `every_shape_comes_in_every_size`, `a_shape_shows_what_the_file_will_show`, `a_limit_is_written_as_it_was_typed`; `it_weighs_about_what_was_said_before`,
  `it_fits_where_it_has_to`; used with scripted hands in both themes and down to 420 px of width.)
- [x] **VE3.4** Several shapes at once; framing by focus point.
  (`several_files_of_one_run_are_all_right`, `another_shape_keeps_the_focus_point`.)
- [x] **VE3.5** FFmpeg as a program for other formats when it is there.
  (`others_go_through_ffmpeg`: WebM, ProRes, lossless, MP3, FLAC.)
- [ ] **VE3.6** Checked after writing; progress in Background tasks; a card in the chat when done.
  (Every file is opened again before it gets its name, `export/check.rs`: number of pictures, first and last one, length of the sound. Open: Background tasks and the chat, with the pane in the app.)
- [ ] **VE3.7** Frame, sync and size tests on real exports. Smoke `video-export`.
  (`every_picture_is_there_once_and_in_order`, `it_begins_and_ends_with_its_sound`, `a_part_is_exactly_that_part`, `odd_sizes_and_rates_work`, `it_is_as_loud_as_it_is_wanted`, `ten_videos_nobody_thought_of`.)
- [x] **VE3.8** Straight from the card into the encoder chip, decoding by the chip with reading ahead; the second try when it refuses. Speed on the owner's PC in §20.
  (Built the other way round, because of D7: the processor puts pictures together and the chip takes them from memory, several pieces side by side; §15.1 "As built". 36 s of Full HD in 6.3 s. Three ways of
  asking a chip, then Windows' own encoder, then FFmpeg.)
- [ ] **VE3.9** Pieces with fingerprints: stop and go on, only what changed, untouched stretches copied.
  (`a_stopped_export_goes_on_where_it_was`, `only_what_changed_is_made_again`, `what_comes_again_is_made_once`. Open: copying untouched stretches of an original without packing them again.)
- [x] **VE3.10** GIF, `.srt`, names that never write over a file, finished files in Files with "Made in …".
  (`subtitles_are_in_the_picture_beside_it_or_nowhere`, `nothing_is_ever_written_over`, `what_moves_and_what_stays_comes_back`; "Exported" on the wall, the time on the card.)
- [ ] **VE3.11** Several shapes in one run; quiet mode while the user works; preparing ahead as a setting that is off.
  (The first two are built: both shapes of the trial in 9.0 s instead of 11.9. Preparing ahead is open.)

### 18.5 VE4 — Agents edit

- [x] **VE4.1** The tools of §13.2 on the MCP server, listed only where they are needed; token test.
  (2026-12-28: eleven tools in `bhippi-video-tools`, seven of them listed where a project has a video, the rest through `more_tools`: `every_tool_suits_every_provider`, `they_cost_little`,
  `they_are_listed_where_there_is_a_video`, `which_video_is_meant`, `in_plan_mode_nothing_is_changed`, `files_from_elsewhere_stay_there`, `what_a_helper_made_elsewhere_comes_along`.)
- [x] **VE4.2** `video_look` and `video_hear`: sheets, cuts, movement, before and after; numbers that a model reads well.
  (2026-12-28: `a_whole_job`, `a_model_without_eyes_gets_words`, `moments_come_as_they_are_asked_for`, `what_is_heard_comes_as_a_file`; one look 0.2 s, both sides of seven cuts 1.3 s.)
- [x] **VE4.3** Studying files: shots, movement, sharpness, light, words, beats, loudness, best parts; kept as facts.
  (2026-12-28: `a_cut_is_more_than_movement_and_no_flash`, `the_best_part_is_sharp_and_steady`, `it_is_known_where_the_camera_goes`, `what_is_in_a_film_is_found`, `a_shot_is_told_in_a_few_words`,
  `what_was_seen_stays_with_the_shot`; beats and loudness in `cuts_lie_between_the_lines_and_on_the_bars`, `levels_are_brought_to_each_other`. 0.3 to 0.5 s for a clip of 8 s. Words that are spoken come
  with VE5.5; a soft dissolve inside a finished film is not seen as a new shot.)
- [ ] **VE4.4** Descriptions of shots by the user's own model, once a file, cost shown first; search works without them too.
- [ ] **VE4.5** `video_find` over footage, words, Kit, sounds, 3D and the timeline.
- [ ] **VE4.6** `video_build` from a list, from words only, from a recipe, and `like=` another video.
- [x] **VE4.7** `where=`, ties and formulas in every command; the same error help as everywhere.
  (`setting_one_or_many`, `ties_hold_when_things_move`, `ties_never_make_a_ring`, `a_tie_is_stronger_than_a_cut`, `words_without_a_name`, `all_or_nothing_and_said_where`, `one_line_for_five_hundred_clips`.)
- [x] **VE4.8** `video_try`: versions side by side as branches.
  (2026-12-28: `versions_side_by_side`: up to four in one picture, `keep=2` does the second. They are tried out and leave no branch behind; the steps before stay in the history either way.)
- [x] **VE4.9** `video_check` with every check of §13.2 and `fix=true`. No rule that "done" needs it (O31).
  (2026-12-28: `a_good_video_passes`, `a_gap_is_closed_with_more_of_a_shot`, `words_outside_come_in`, `what_only_somebody_can_decide_stays`, `a_file_that_is_gone_is_said`; 2.5 s for a cut of 18 s.)
- [ ] **VE4.10** Own commands: save a list with settings, use it, see it in the Kit.
- [x] **VE4.11** `video_docs`: every command from the code itself, and the craft pages.
  (2026-12-28: `everything_that_is_named_is_there`, `the_pages_name_only_commands_there_are`, `nothing_reads_like_a_must`; ten pages on the craft.)
- [x] **VE4.12** Pointers: movement for each command, catching up, labels, colours, off when hidden.
  (2026-12-28: `a_clip_is_carried_to_another_place`, `an_end_is_pulled`, `numbers_are_knobs_and_words_are_typed`, `many_things_are_one_sweep`, `many_movements_are_faster_not_longer`,
  `it_rests_and_costs_nothing`; looked at in the trial window and in the app. Four agents: 0.3 % of one core while they rest, 16 % while they work.)
- [x] **VE4.13** Several at once: same clip, working areas, the user wins, follow.
  (2026-12-28: `nobody_works_over_somebody_elses_head`, `two_with_the_same_letter_are_told_apart`, `plain_words_name_layers`, `a_card_shows_where_in_the_video_somebody_is`; four agents in one video,
  looked at.)
- [ ] **VE4.14** The history view as a git line; undo one agent's steps; versions as branches.
  (The view is built, 2026-12-28: `one_version_runs_straight_down`, `another_version_has_a_line_of_its_own`, `lines_beside_each_other_never_cross`, `thousands_of_steps_are_laid_out_at_once`. Open: the button that undoes one agent's steps.)
- [ ] **VE4.15** Guidance line for every provider; the pane opens when a video was made (`previews.rs`).
- [ ] **VE4.16** Three scripted agents and a scripted user on one video (§17). Smoke `video-agents`.
- [ ] **VE4.17** The with-and-without job of §13.7, first numbers in §20.
- [x] **VE4.18** Commands for many at once: lists, grids, rhythms, `motion_add`, formulas; `in=` for comps; outline and parts in `video_read`.
  (Done in the document: `many_at_once`, `setting_one_or_many`, `comps_from_commands`, budgets in §20. The tool `video_read`: `a_whole_job`, `it_knows_what_the_user_means`.)
- [ ] **VE4.19** Video work in the app's own chat (§14.10): counts, thumbnails, the checked pill, the `/` group, the + menu, Rewind for chat, video or both.
- [ ] **VE4.20** Notes on the picture (§14.11): drawing, keeping, moving with the clip, handing over, done. Smoke `video-note`.
  (Drawing, keeping, moving with the clip and done are built, 2026-12-28: `a_card_never_lies_on_what_is_drawn`, `a_mark_reaches_to_the_mouse`, `moments_as_one_speaks_of_them`. Open: handing over to the chat, with the pane in the app.)
- [ ] **VE4.21** Panels that open for the work at hand (§13.8), for games, phone apps, web pages and videos; the setting; the tests.
- [x] **VE4.22** Pointers when another comp is open or the timeline is hidden (§13.4).
  (2026-12-28: `another_tab_is_no_jump`, `it_happens_in_the_comp`; on the thin line and in the tabs, looked at.)
- [ ] **VE4.23** **Done when** the owner asks for a trailer in chat and watches three agents make it.

### 18.6 VE5 — Titles, subtitles, transitions, colour, effects, keyframes

- [ ] **VE5.1** Text layout and drawing: styles, several scripts, emoji.
- [ ] **VE5.2** Text animation by letter, word and line.
- [ ] **VE5.3** Shapes, plates, lines, drawn-on strokes.
- [ ] **VE5.4** Subtitle tracks, list, import and export.
- [ ] **VE5.5** Subtitles from speech, with word times.
- [ ] **VE5.6** Transitions, first set.
- [ ] **VE5.7** Grade, looks, `.cube` files, matching.
- [ ] **VE5.8** Effects, first set, with masks and green screen.
- [ ] **VE5.9** Keyframes, eases, lanes and the curve.
- [ ] **VE5.10** Speed: steady, ramps, freeze, reverse, pitch kept.
- [ ] **VE5.11** Library tiles that play on hover. Settings for all of it.
- [ ] **VE5.12** `words_cut`, `fillers_cut`, `silence_cut`, `beat_cut`, `auto_color`, `auto_level`, `sync_sound`.
- [ ] **VE5.13** `effect_write`, `effect_set`, `code_read`: shaders written by an agent, checked with `naga` before the answer, limited in size and time, knobs as
  sliders that write back into the code, the last good version stays (§8.1).
- [ ] **VE5.14** A stored picture for each effect, transition and title. Smoke `video-subtitles`.
- [ ] **VE5.15** Which way draws code clips (§8.1): the app's browser engine picture by picture, or our own; time per picture, see-through, the same twice. On Windows and Mac.
- [ ] **VE5.16** `clip_write`: code clips with knobs, in a process of their own, no network and no files; drawn once into an editing copy.
- [ ] **VE5.17** Effect layers: over everything under them, fades, own rows by themselves. "On the clip | As a layer" in the library. Smoke `video-code`.
- [ ] **VE5.18** The 120 good and broken pieces of code of §17.

### 18.7 VE6 — The Kit

- [ ] **VE6.1** The part file, its settings, versions and picture.
- [ ] **VE6.2** Three shelves; Save to Kit; share as one file.
- [ ] **VE6.3** The first set of §12, each looked at in wide and phone shape.
- [ ] **VE6.4** The project's own style: fonts, colours, logo.
- [ ] **VE6.5** `video_find`, and "this exists already" in answers.
- [ ] **VE6.6** Seven recipes, each making a complete, good-looking first cut from the user's own media.
- [ ] **VE6.7** Measured: how many steps and tokens an agent needs for the same trailer with and without the Kit.

### 18.8 VE7 — Sound

- [ ] **VE7.1** Ducking and volume lines.
- [ ] **VE7.2** Cleaning and speech level.
- [ ] **VE7.3** Loudness targets and the limiter.
- [ ] **VE7.4** Beats and markers.
- [ ] **VE7.5** Narration from text, recording from the mic.
- [ ] **VE7.6** Sound effects and music beds made in code.

### 18.9 VE8 — 3D and other sources

- [ ] **VE8.1** Shots from engine scenes, with cached frames.
- [ ] **VE8.2** Camera moves and 3D settings in the pane.
- [ ] **VE8.3** 3D titles and logos.
- [ ] **VE8.4** Engine particles as see-through layers.
- [ ] **VE8.5** Blender shots as background tasks.
- [ ] **VE8.6** AI clips with their words and "make this one again".
- [ ] **VE8.7** Open a `/director` `film.json` as a timeline: shots, voices, music, hits, subtitles.

### 18.10 VE9 — Finish

- [ ] **VE9.1** Framing that follows a subject; every shape in one video.
- [ ] **VE9.2** `.otio`, SRT, WAV stems, checked in Premiere Pro or Resolve.
- [ ] **VE9.3** macOS: VideoToolbox, IOSurface frames, CoreAudio.
- [ ] **VE9.4** Phone mode: watch, comment, approve.
- [ ] **VE9.5** Light theme, small windows, screen readers.
- [ ] **VE9.6** User guide and a two-minute tour.
- [ ] **VE9.7** All budgets measured on a quiet PC.

**Later** (each gets its own section first): several cameras in sync, node compositing, camera tracking, HDR, optical-flow slow
motion, person cut-out, live recording of the screen into a timeline, opening a HyperFrames page as a code clip, stems and comps as files to share.

---

### 18.11 VE10 — Faster, sharper, any format (2026-12-28)

- [ ] **VE10.1** Code wraps at the edge everywhere: chat, Changes, side view, editor, the video as text. Nothing scrolls sideways unless it is asked to.
- [ ] **VE10.2** Everything saves itself: every change, half-typed text with a mistake in it too; a file emptied by a power cut is written again from its history.
- [ ] **VE10.3** Small copies: pictures and sound. What nobody used for two weeks goes; the wall says how much there is and can clear it.
- [ ] **VE10.4** No test, demo or measuring run makes a sound.
- [ ] **VE10.5** The graphics card draws all of it: every effect, transition, blend, title and subtitle, the same as the processor.
- [ ] **VE10.6** The player draws with it, and falls back to the processor when it is missing, fails or is busy.
- [ ] **VE10.7** Sharp while it plays: originals by the film chip where the view is larger than the copies.
- [ ] **VE10.8** Copies made by the film chip.
- [ ] **VE10.9** Export on the card from film to file; nothing is unpacked twice.
- [ ] **VE10.10** Formats out (§15.3), in the export window and in `video_export`.
- [ ] **VE10.11** Formats in (§15.3): recognised everywhere a file can be chosen, shown, dropped or named.
- [ ] **VE10.12** The 4K stress test: eight films of 3840×2160 at 60 Mbit/s, 213 clips on 75 layers, 60 s; playing, dragging, sharpness and export measured before and after (§20).

---

## 19. Risks and unknowns

| # | Risk or unknown | What we do |
|---|---|---|
| R1 | On Windows GPUI cannot show a GPU picture directly (`paint_surface` is macOS only), so frames go through memory | Preview is drawn at the pane's real size, not at 1080p; VE0.4 measures it; plan B is a shared texture in `vendor/gpui` |
| R2 | NVIDIA's driver may not offer its H.264 encoder through Media Foundation (one outside report) | On the owner's PC Edge does encode H.264 in hardware (§20), so the chip works from a program; which way Edge takes is not known. VE0.3. Otherwise the CPU encoder, or FFmpeg's NVENC as a separate program |
| R3 | HEVC and AV1 may need free or paid Store extensions `[unverified]` | Say so on the file, offer FFmpeg if it is there |
| R4 | FFmpeg is on the owner's PC but not on every user's | Common formats work without it; the rest shows a one-click offer to get it (asks first) |
| R5 | The preview can stutter while ComfyUI or a render uses the whole GPU, as on 2026-12-26 (195 of 200 W) | The CPU path of §7, point 6 |
| R6 | Agents that edit quickly could make the screen restless | Catch-up sweeps, one pointer per agent, "calm" setting that only outlines |
| R7 | The scope is large | Phases that are useful alone; the first four before any extra |
| R8 | `workspace.rs` and `panels.rs` are edited by other sessions | Work in a worktree, small commits, merge often |
| R9 | Whisper word times and other languages | `[unverified]` in the version the app uses; VE5.5 checks |
| R10 | Fonts in titles may not be free to embed | Only installed fonts and our own; exports contain pictures, not fonts |
| R11 | Describing footage needs a model that can see, and costs the user's tokens | Once per file, the smallest model that can see, cost shown first, can be switched off. Without it, search uses words, sound, colour and movement |
| R12 | 100× may not be reached for the whole job, because the model's own thinking takes time | §13.7 measures it; the parts are counted one by one, and the number is said as it is |
| R13 | Drawing web pages picture by picture: is a steady, see-through picture at an exact time possible in WebView2 and WKWebView? `[unverified]` | VE5.15 decides; plan B is our own small drawing language, plan C a headless Edge or Chrome that is already on the PC |
| R14 | Code from an agent can be slow or never end | Checked before the answer, time limit, own process, loops with a fixed end, the last good version stays (§8.1) |
| R15 | An encoder chip refuses a size or speed, or the card is full | Second try, then software, and the sheet says which way it went. Full HD on a card that ComfyUI kept at 100% still took 6.8 s in the mockup; 4K took 65 s |
| R16 | GPUI painting thousands of rows and thousands of small pictures | Only rows in view, ready strips; VE0.5 and VE2.15 measure it before anything is built on it |
| R17 | A panel that opens at the wrong moment is worse than none | Rules in §13.8, the user's choice wins, one switch turns it off |

---

## 20. Measurements

Owner's PC: Ryzen 9 5950X, RTX 3080, 64 GB, Windows 11, FFmpeg 9.1. **The PC was busy**: another program held the GPU at 100% and
195 of 200 W, so real numbers are likely better. Test clip: 10 s of 1080p30 H.264 with heavy moving noise (133 MB), a key frame every 2 s.

| Date | What | Result |
|---|---|---|
| 2026-12-26 | The app's way today: start FFmpeg, seek, one 960×540 frame (5 places) | 1,367 to 1,931 ms |
| 2026-12-26 | Editing copy, 960×540 JPEG frames: making it, 6 threads | 3.0 s for 10 s of video (3.3× real time), 11.3 MB |
| 2026-12-26 | Reading all 300 frames of that copy, 1 thread | 467 ms with program start: under 1.6 ms a frame |
| 2026-12-26 | The same as H.264 with only key frames | 2.8 s to make, 13.6 MB, under 2 ms a frame |
| 2026-12-26 | Reading the original: 1 thread, 8 threads, GPU with copy back | 11.1 s, 2.2 s, 4.5 s for 10 s of video |

What it says: one thread cannot even play this original, but shows any frame of the copy at once. Copies are the way (D5).

**The document** (`bhippi-video`, 2026-12-27, release build, the owner's PC while it compiled other things; `budgets.rs`). A video with 354 layers and 20,604 clips, and the stress video of §7.1:

| What | Result |
|---|---|
| One change; undoing it; undoing it under a later step of somebody else | 0.07 ms; under 0.01 ms; 3.5 ms |
| One clip more; what is there at a moment; the outline for agents | 2.3 ms; 0.46 ms; 2.6 ms |
| `clip_set where=…` on 500 clips; a list of 100 commands; one command | 0.26 ms; 0.84 ms; 0.09 ms |
| Stress video: one change inside a comp; all of it as text, and back | 0.28 ms; 3.4 ms, 10.1 ms |

**Reading films through Windows** (VE0.1, 2026-12-27, Media Foundation on the processor, the PC busy). Every picture carried its number: none was wrong, in order and after 25 jumps to random moments in each file.

| File | One picture in order | A jump, slowest | Opening |
|---|---|---|---|
| H.264 1080p30 | 2.5 ms | 148 ms, 395 ms | 3 to 385 ms |
| H.264 1080p60 (screen recording, MKV) | 2.0 ms | 251 ms, 493 ms | |
| H.264 720p | 0.9 to 2.4 ms | 255 ms, 522 ms | |
| VP9 720p | 5.6 ms | 303 ms, 653 ms | |
| HEVC, AV1 | not without the Store extensions (error 0xC00D5212): FFmpeg reads them | | |

What it says: playing originals is no problem, jumping in them is. Scrubbing needs the copies.

**Working on one picture** (2026-12-27, `bhippi-film`, one thread, `examples/parts.rs` and a loop over made-up pictures). The first version worked with fractions, one value at a time, and took new memory for every
picture. Now whole numbers go through eight at a time (`wide.rs`, AVX2 where the processor has it) and memory is used again (`pool.rs`): Windows needs 0.3 to 1.1 ms to hand out 2 MB, more than painting them takes.

| What | Before | Now |
|---|---|---|
| Full HD to 960×540, brightness and colours apart | 3.3 ms | 0.19 ms |
| 720p to 960×540 | 5.3 ms | 1.4 ms |
| 960×540 painted: colours for the screen | 11.0 ms | 0.18 ms |
| 960×540 written for a copy (99 kB); read again | 5.7 ms; 0.9 ms | 2.5 ms; 1.4 ms |

**Making editing copies** (VE0.2, not finished: made-up clips, the PC busy with two other builds; `examples/copy.rs`, 3 threads).

| Clip | Copy | One picture | Reading one and painting it, anywhere |
|---|---|---|---|
| H.264 1080p30, 10 s | 63 kB a picture | 8.5 to 9.7 ms, nearly all of it Windows' reader (2.5 ms when the PC is quiet) | 2.6 ms, slowest 4.5 |
| VP9 720p30 | 51 kB | 4.0 ms | 2.2 ms, slowest 3.8 |
| AV1 720p30 (FFmpeg) | 48 kB | 7.2 ms | 2.3 ms, slowest 6.4 |
| HEVC 4K30 from a phone (FFmpeg, which makes it small itself) | 92 kB | 72 ms, now 20 ms | 2.4 ms, slowest 4.3 |
| Sound: 10 s | 11.5 MB a minute, half for one channel | 64 ms (157 times as fast as it plays) | a tenth of a second in 0.02 ms; the whole wave for a 2,000 px wide clip in 0.04 ms |

**Putting pictures together** (2026-12-27, `bhippi-film`, `examples/look.rs`, one thread of the processor, other builds running beside it).

| Moment | Size | One picture |
|---|---|---|
| One clip | 1920×1080 | 1.5 to 2.6 ms |
| A title and a second picture over it; a dissolve; a look over everything | 1920×1080 | 5 to 7 ms; 6 to 9 ms; 5.5 to 7 ms |
| A second picture that is smaller, turned and mixed | 1920×1080 | 17 to 24 ms |
| One of the sixteen effects; one of the ten transitions; the zoom | 640×360 | 4 to 8.5 ms; 7 to 11 ms; 13 to 21 ms |
| Glow; a title that glows; a small turned picture with dark corners and glow | 960×540 | 6.2 ms; 8.4 ms; 3.9 ms |
| Anything that did not change since the picture before | any | 0.05 ms |
| What is seen at a moment, without optimising | | 0.17 ms |

**The player** (2026-12-27, the owner's speakers): opened in 103 ms, the first sound after 21.5 ms, and over ten seconds the picture's clock stayed within 0 to 9.5 ms of what was heard.

**Drawing after it was made faster** (2026-12-27, `bhippi-film` as in the app, one thread, the PC quiet; middle of many pictures).

| What | Before | Now |
|---|---|---|
| A copy painted at 1280×720; 1600×900; 1920×1080 | 4.7; 7.4; 11.2 ms | 1.2; 1.6; 2.1 ms |
| At 960×540: glow; blur; grain; vignette | 19.2; 8.0; 5.2; 4.3 ms | 6.7; 2.3; 1.5; 1.1 ms |
| Colour split; light leak; shake; spotlight; posterise | 27.4; 5.8; 12.5; 4.5; 8.5 ms | 8.0; 1.1; 2.2; 1.8; 1.5 ms |
| Wave; green screen | 20.1; 8.2 ms | 9.4; 2.8 ms |
| Zoom; glitch; burn; dissolve; whip | 107.6; 10.9; 13.3; 4.3; 12.7 ms | 35.0; 3.0; 4.5; 3.6; 11.5 ms |

**Playing the trial project in real time** (2026-12-27, 36 s with 33 clips; the time from one picture's turn to its being ready: middle, 99 of 100, worst; there are 33 ms for each).

| Size | Before | Now |
|---|---|---|
| Cuts, 1280×720 | | 4.4, 11.8, 14.0 ms, none left out |
| Cuts, 1600×900 | 12.7, 56.9, 74.2 ms | 4.5, 16.6, 25.0 ms, none left out |
| Cuts, 1920×1080 | 36.6, 136.8, 147.2 ms | 8.0, 17.0, 17.5 ms, none left out |
| Effects and transitions on top of each other, 1600×900 | 62, 364, 403 ms, 4 left out | 11.4, 30.2, 48.3 ms, none left out |

What the window costs while it plays (not optimised, 1040×830, 144 pictures a second): 32 % of one of the processor's 32 threads, the player 10 %. Standing still: 1.2 % and 0 %.

**Exports** (2026-12-28, `bhippi-film` as in the app, the trial project: 36 s, 33 clips from 960×540 films, titles, transitions, effects; middle and best of several runs).

| What | Result |
|---|---|
| Full HD, the chip; Windows' own encoder | 6.6, 6.3 s; 9.3, 9.2 s |
| 1080×1920, the chip; Windows' own encoder | 5.7, 5.7 s; 8.6, 8.5 s |
| Both shapes in one run | 9.1, 9.0 s |
| Full HD again without a change; after one changed shot (3 of 17 pieces) | 0.80, 0.72 s; 2.5, 2.4 s |
| From Full HD originals | 10.2 s (18.1 before reading was made faster) |
| 24 s out of twelve 4K films | 12.1 s (33.6 before) |
| 4K, the PC busy with other builds | 47 s |
| GIF 480×270, 15 a second, 12 MB | 2.8 to 3.6 s |
| Memory of the process: chip; Windows' own encoder; 4K | 1.2; 1.6; 1.65 GB |

What works here: H.264 by the chip (up to 4096 px a side) and by Windows, HEVC only by the chip (up to 8192 px; Windows cannot play it here without its Store extension, which the window says), no AV1
encoder (FFmpeg has one). The budget for the chip, 6 times as fast as it plays, is just missed: 5.4 times in the middle, 5.8 at best.

**Measured in the mockup** (2026-12-26, Edge 159, the page's own engine in WebGL2, the owner's PC). They show what the design can do, not what the app does yet.

| What | Result |
|---|---|
| 364 layers with 2,099 clips, picture 617×347: one picture of the preview | 5.4 ms, slowest 17.8 ms (there are 33 ms for each) |
| Ten times as many: 3,631 layers with 20,990 clips | 5.4 ms, slowest 13.6 ms |
| One change in those videos; painting the timeline | 1.5 and 1.2 ms; 1.7 and 0.6 ms |
| Playing them at 30 a second | full sharpness, 6 pictures left out in the first 6 s, then none |
| Export of the 36 s film, card quiet: Full HD, 24 MB | 5.2 to 6.1 s: **5.9 to 6.9 times as fast as it plays** |
| 1080×1920; 2560×1080; 4K (55 MB) | 11.9 s; 12.6 s; 18.7 s |
| The same Full HD export again without a change | 0.18 s |
| The first export after opening the page, sound not made yet | 14.5 to 19 s, so sound is now prepared when the export sheet opens |
| Card fully used by ComfyUI (100%, 196 W): Full HD; 2560×1080; 4K | 6.8 s; 10.5 s; 64.7 s |
| 2560×1080 at 60 a second: chip after the second try; software | 13.3 ms; 104.5 ms a picture |
| Files opened with ffprobe and ffmpeg | right number of pictures, no errors, the same picture as the preview, sound in step to the sample, −17.9 LUFS, peak −3.2 dB |
| Everything in the big video deleted at once: longest step while it falls | 40 to 63 ms in a busy test browser |
| Hidden timeline at 900×560 | the picture is 553 px wide instead of 176 |

---

**The 4K stress test, final code** (2026-12-29, release build, PC quiet, card at most 200 W; `D:/BhippiBuild/film/heavy`: eight
films of 3840×2160, 213 clips on 75 layers, 60 s):

| Export, from nothing | Before the card drew | Now |
|---|---|---|
| 1920×1080 | 1,052.95 s | 90.30 s |
| 3840×2160 | 1,129.87 s | 96.24 s |

A limit on what open films may take (made for the player) had made the export slow again, 1,239.96 s: films that were still
needed were closed and opened again. An export may now take a part of the PC's memory for them (`HEAVY_PART` in `stock.rs`).

Playing, pictures shown of 174 in six seconds: 960×540: 164 to 172 everywhere. 1920×1080: 171 or 172 in five of six parts,
**153 where eight full-size layers lie on each other, and shown less sharp there (35 %)**. 2560×1440: 172 in four parts, 92 in
that one and 149 at 50 to 56 s. **Open:** the passage with eight large layers does not play smoothly from Full HD up.

The tests of `bhippi-film` with all 32 threads side by side overload the PC (a speed test and two others failed now and then);
with `-- --test-threads=10` all 291 pass in the same time.

## 21. Parts and licences

| Part | Choice | Licence and note |
|---|---|---|
| System codecs | `windows` 0.62.2, Media Foundation (reader, writer and device manager calls are in the installed crate) | MIT/Apache |
| GPU | `wgpu` 31.0.1 | MIT/Apache; Direct3D 12 textures can be brought in (`wgpu-hal`), plan B for R1 |
| Sound | films through the system, sound files (WAV, FLAC, MP3, OGG) with `symphonia` 0.6, the rest through FFmpeg; our own resampler; `cpal`, `rtrb` | MPL-2.0 unmodified; MIT/Apache |
| Copies | reading: `zune-jpeg` 0.5.17 or newer with `zune-core` (in the tree through `image`; newer ones give brightness and colours as they are); writing: our own (`jpeg.rs`) | MIT/Apache/Zlib |
| Text | `fontdb`, `rustybuzz`, `unicode-bidi`, `zeno`, `tiny-skia` | MIT/Apache, BSD for `tiny-skia` |
| Transitions | our own; ideas or ports from GL Transitions only file by file | mostly MIT, some BSD: check each file's header and credit it |
| Interchange | our own small writer for OpenTimelineIO's JSON | open specification |
| FFmpeg | separate program only, never linked, never inside the installer without the owner's yes | the common Windows builds are GPL |

New crates get a row in the engine plan's §15 first.

---

## 22. macOS

Portable: `bhippi-video`, the compositor, the mixer, the timeline. New per system: reader and writer (AVFoundation / VideoToolbox), frames
(IOSurface with GPUI's `surface()`, no copying), the load limit. Each gets a row in `docs/mac-plan.md` §10 when built.

---

## 23. Choices made for the owner (say if you want another)

| # | Question | Chosen until you say otherwise |
|---|---|---|
| Q1 | Ship FFmpeg with Bhippi? | No. Use it when it is installed, offer to get it when a file needs it |
| Q2 | May agents use Blender by themselves? | Yes, but only for video shots |
| Q3 | Where do videos live? | In the project's `videos` folder; chats without a project use `My videos` |
| Q4 | How many pointers at once? | Up to 5, as with helpers |
| Q5 | What comes first? | Looking at videos, then editing by hand, export, then agents |
| Q6 | Describe footage with your own AI account? | Yes, once per file, with the cost shown before the first time |
| Q7 | Open panels by themselves? | Yes, with one switch to turn it off (§13.8) |
| Q8 | May code clips use the internet? | No. What they need is downloaded into the project first, by the agent, as for every other file |
| Q9 | Prepare exports while the PC is idle? | Off. The power supply is weak, and an export is short anyway |
| Q10 | When does the timeline hide by itself? | When the picture would be under about 150 px high. By hand always wins |

---

## 24. Change log and sources

| Date | Change |
|---|---|
| 2026-12-26 | First version, with the mockup |
| 2026-12-26 | O20: everything an agent needs to be fast (D15 to D17, §6, §13.2, §13.6, §13.7, VE4) |
| 2026-12-26 | O21 to O30: the real chat beside it, notes on the picture, panels that open, things made in code (with the comparison to HyperFrames, §1.4), any number of layers, comps with tabs, fast export, dust, hiding the timeline (D18 to D25, §7.1, §8.1, §13.8, §14.9 to §14.16, §15.1) |
| 2026-12-26 | Measurements from the working mockup (§20); 20 new tasks, one box a line everywhere |
| 2026-12-26 | From testing the mockup: no setting is ignored, three ways to name a cut (§6), Space and Esc (§14.9). The crate is `bhippi-film`, because the media tools use `bhippi-media` (§3) |
| 2026-12-26 | Last round over the mockup, headless Edge: 45 test runs with 985 checks and 17 storms (§17), none bad, no errors |
| 2026-12-27 | **Go-ahead.** The document crate (`bhippi-video`, VE2.1 to VE2.3, VE2.14 to VE2.16) is built first, before VE0: it needs neither a quiet PC nor the graphics card, and another chat is building at the same time. The file got simpler (§5): one level instead of `motion` and `grade`, the same words as the commands, layers named by kind and number in one list, a clip carries the sound of its file |
| 2026-12-27 | The document crate is finished (VE2.1 to VE2.3, VE4.7). `bhippi-film` begun: films through Windows and FFmpeg with the exact picture at any time (VE1.1), sound in its place, editing copies. Films' sound goes through the system instead of `symphonia` (§21): one reader for picture and sound knows the file's own times |
| 2026-12-27 | Looking at videos is built (VE1.2 to VE1.9, §4.3). **D7 changed:** the processor puts pictures together, not the graphics card, so the preview never waits for ComfyUI, and preview and export are the same sums; with it the order of steps and the colours of §8. All effects, transitions, titles and subtitles draw (VE2.4) |
| 2026-12-28 | The editor stands in a trial window: timeline, picture, library, settings, history, notes, dust, comps in tabs, the video as text, missing and broken files (VE2.4, VE2.5, VE2.7 to VE2.20 as ticked). Drawing is three to eight times as fast |

Sources (read 2026-12-26): [Supporting Direct3D 11 video decoding in Media Foundation](https://learn.microsoft.com/en-us/windows/win32/medfound/supporting-direct3d-11-video-decoding-in-media-foundation) ·
[HEVC encoder in Media Foundation](https://learn.microsoft.com/en-us/windows/win32/medfound/h-265---hevc-video-encoder) ·
[OpenTimelineIO file format](https://opentimelineio.readthedocs.io/en/v0.15/tutorials/otio-file-format-specification.html) ·
[Adobe: OTIO in Premiere Pro 25.6](https://developer.adobe.com/audio-video-firefly-services/guides/otio) ·
[GL Transitions](https://tympanus.net/codrops/discover/gl-transitions/) ·
[mediaway-encoder notes on NVIDIA and Media Foundation](https://docs.rs/crate/mediaway-encoder/0.1.3/source/docs/windows/roadmap.md) (R2) ·
HyperFrames: [repository](https://github.com/heygen-com/hyperframes), [site](https://hyperframes.heygen.com/), [GSAP guide](https://hyperframes.heygen.com/guides/gsap-animation),
[core package](https://hyperframes.heygen.com/packages/core), [questions and answers](https://hyperframes.heygen.com/faq) (§1.4).
