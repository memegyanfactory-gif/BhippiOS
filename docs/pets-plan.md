# Pets plan

Requested 2026-11-26. A pixel-art companion that lives on screen, reacts to
what Bhippi is doing, knows where Bhippi's panels are, and can be picked up
and dropped anywhere.

## Settings › Pet

- **Show pet** (off by default), **Where it roams**: inside Bhippi's window /
  the whole screen (all monitors), **Size** 50–200 %, **Reacts to work**
  (on), **Sounds** (off; no audio in the first version).
- **Pick a pet**: a grid of the 20 below, each tile playing its idle loop,
  plus **Your own**: import a sprite sheet (PNG strip per animation, or one
  sheet + a small JSON listing frames), so any character can be added by the
  user for their own use.
- **Character**: each pet has a default personality (calm, playful, proud,
  lazy, hyper) that sets how often it moves, sleeps or shows off; the user can
  change it.

## The 20 pets (all original pixel art drawn for Bhippi)

Animals: Shiba dog · Tabby cat · Dolphin · Penguin · Lion · Elephant · Fox ·
Panda · Owl · Baby dragon.

Heroes and anime-style characters, drawn as **Bhippi's own characters**, not
copies of existing ones (the real Marvel, Solo Leveling and Rick and Morty
characters are owned by their studios; their exact costumes and faces are not
reproduced; the user can import those themselves through Your own):
- **Webline**: a red-and-blue wall-crawler. Climbs panel edges and the screen
  sides, shoots a web line to a panel corner and swings across, hangs upside
  down when idle.
- **Ironclad**: an armoured flier. Hovers with boot jets, flies between
  panels, charges a palm beam when a build or test passes.
- **Brute**: a huge green strongman. Stomps (the panel it lands on shakes a
  little), smashes the ground when a task fails, flexes when one succeeds.
- **Shade Hunter**: a dark-coated anime hunter. Summons small shadow soldiers
  that march along the bottom while chats are working, kneels when idle.
- **Ronin**: a swordsman. Slashes when a chat finishes, meditates when idle.
- **Mecha**: a small pilot robot. Transforms into a car to drive along the
  taskbar, scans panels with a visor beam.
- **Professor Rift**: a wild-haired scientist. Opens green portals to jump
  between panels or screen corners, mutters (speech bubble) about errors.
- **Nephew**: Professor Rift's nervous sidekick. Panics when something fails,
  cheers when it works; follows the Professor if both are on.
- **Bhippi Bot**: the house mascot built from the Branch B logo.
- **Pixel Knight**: guards the composer while you type, raises its shield on
  errors.
- **Nightcape** (added 2026-11-27): a hooded night watcher in charcoal and
  indigo with a long violet-lined cape, a gold visor slit and a gold crescent.
  Fires a grapple line to a ledge, zips up, perches on the corner, then
  glides down on the open cape into a hero landing.

## Scripted moves and carrying (2026-11-27)

A pet lists the engine's scripted moves it does under `"moves"` in
`pet.json` (`wall_climb`, `web_swing`, `flight`, `glide`, `grapple`,
`smash_leap`, dashes, `portal_hop`, `arc_jumps`), and how it hangs and lands
under `"carry"` (`flip`, `hovers`, `hard_land`, `smash_land`). The Tabby
climbs walls (clings, slips, pulls up over ledges, kicks off); Webline
wall-runs, crawls the top edge, web-swings and lands like a hero; Ironclad
takes off on jets, loops, beams and lands on one knee and a fist; Brute
leaps and smashes down, leaving a fading crack in the "glass". Picked-up
pets hang on a pendulum below the pointer, throws keep the swing's speed.
Every pet stays inside the monitors' work areas (never under the taskbar or
past the top edge).

## Animations (per pet)

idle (breathing, blinking) · walk · run · sit · sleep (Zz) · jump / fall ·
dragged (dangling) · landed · happy · sad · alert · plus 1–2 signature moves
(web swing, jet flight, smash, summon, portal, transform, slash). 4–8 frames
each at 8–12 fps, 32×32 px sprites drawn on a pixel grid and scaled with
nearest-neighbour so they stay crisp. Movement between frames is smoothed
(sub-pixel positions, easing, gravity and bounce physics) so motion is fluid.

## Awareness and reactions

- Reads the same app snapshot the Orchestrator uses (`app_state`): open
  panels and their rectangles, chats and their states, focused element.
- Walks on panel top edges, sits on the composer, peeks over the side column,
  avoids covering the text cursor, never blocks clicks (the window passes
  clicks through except on the pet itself).
- Reacts: a chat starts → alert, then trots to that chat's panel; working →
  signature "busy" loop nearby; needs you → jumps and points at the chat;
  done → happy move; failed → sad / angry move; you type → sits and watches;
  no activity for 5 min → sleeps.
- **Pick up and drop**: press on the pet, drag (it dangles and wiggles), let
  go; it falls with gravity onto the nearest edge below and lands.
- Click: a short reaction; double-click: its signature move; right-click:
  menu (Sleep, Hide pet, Change pet, Settings).

## How it works

- A borderless, transparent, always-on-top, click-through overlay window over
  Bhippi or over the whole screen, hidden from screen captures (like the
  computer-use frame). Only the pet's own pixels take clicks.
- Rendering is cheap: one small sprite plus effects, redrawn only while
  something moves, 30 fps cap while moving, 0 fps while still, paused when
  the screen is locked or a full-screen game runs. Power-safe.
- A `bhippi-pets` crate: sprite sheets (generated from text grids by a Python
  script, like the project icons), a behaviour state machine per personality,
  physics, and the app-awareness bridge.

## Order

After restyle step 4 (panels), one helper: engine + overlay + settings + the
10 animals; then a second helper: the 10 characters and their signature moves.
About 3–4 hours of helper time, then checked in the restyle's final check.

## Sprite format (shared by the art and the engine)

- Each pet lives in `crates/bhippi-pets/assets/pets/<id>/` (id: lowercase,
  e.g. `shiba`, `webline`).
- `pet.json`: `{ "id", "name", "kind": "animal"|"character", "personality":
  "calm"|"playful"|"proud"|"lazy"|"hyper", "size": [w, h] (frame size in px,
  32×32 for most, up to 48×48 for big ones), "anchor": [x, y] (feet point),
  "animations": { "<name>": { "file": "<name>.png", "frames": N, "fps": F,
  "loop": true|false } }, "signature": ["<anim>", ...], "effects": { ... } }`.
- `<name>.png`: one horizontal strip of N frames, transparent background,
  pixel art at 1× (the engine scales with nearest-neighbour).
- Required animations: `idle`, `walk`, `run`, `sit`, `sleep`, `jump`, `fall`,
  `dragged`, `land`, `happy`, `sad`, `alert`, plus the pet's signature ones
  (`web_shoot`, `web_swing`, `climb`, `hang`, `fly`, `beam`, `smash`, `flex`,
  `summon`, `portal`, `slash`, `meditate`, `transform`, `drive`, `scan`,
  `panic`, `cheer`, `shield`, `swim`, `roar`, `trumpet`, `fire`, …).
- Effects (web line, beam, portal, shadow soldier, fire breath) are their own
  small strips listed under `effects` and drawn by the engine.
- Art is generated from text grids by `crates/bhippi-pets/art/make_pets.py`
  (same outline-and-palette approach as the project icons), so it can be
  re-run and tweaked.

## Smart pet (BOSS, 2026-12-21)

The pet should feel like a small, smart Orchestrator that lives on screen:
always visible, aware of every chat, able to stand on what is in the chats,
and able to say things in words, not only glyphs.

How it gets there, using what exists (no new windows, no network, no AI
calls; everything it says is computed from the app's own state):

- **Always on top.** The overlay claimed "topmost" once, so any window that
  claimed it later (the Orchestrator bubble, other apps' always-on-top
  windows) covered it. It now re-claims its place once a second: above
  everything when roaming the screen; above Bhippi's own windows while
  Bhippi is in front when it lives inside Bhippi.
- **Speech bubbles with words.** `Engine::say(text, secs)` shows a rounded
  pixel-style bubble with up to three wrapped lines above the pet, drawn
  into the existing effects window. Text is shaped and rasterised by
  `swash` (already in the workspace) with the engine's embedded Inter.
- **What it knows.** The app tells it each chat's name, state and the first
  line of its latest reply (the same facts the Orchestrator reads). On a
  change it speaks: "Mars finished: Fixed the login redirect", "Venus needs
  you: allow a command", "Saturn hit an error". A click asks for a summary:
  "2 working (Mars, Venus) · Saturn needs you · 4 done".
- **Standing on chat text and buttons.** Chat messages, the composer and
  widget cards record where they are drawn (like panels already do). They
  become ledges the pet can stand on, climb and hop between.
- **More animation presets, built from existing strips and new glyphs:**
  celebrate (jump, spin, sparkles and a check) when a task finishes; think
  (sits near a working chat with "…") while chats run; point at a chat that
  needs you; hop along the messages of the focused chat; wave when clicked.

- [x] SP1 Keep the pet above other windows (both roam modes). `Runtime::keep_on_top` re-claims its place once a second (overlay.rs); builds and runs (`overlay_demo dragon 30 talk`). The overlay is excluded from screen capture by design, so there is no screenshot of it over other windows [unverified on screen].
- [x] SP2 Speech bubbles with text (`say`), wrapped, timed, never off screen. Tests `it_says_things_in_a_bubble_inside_the_screen_then_stops`, speech.rs tests; picture `pet_shots` → pet-say.png. Glyphs under the words are hidden.
- [x] SP3 Chat-aware lines and a status summary on click: lines come from Bhippi's notifications (done, needs you, update ready); failed chats only get the glyph reaction. Test `the_pet_sums_up_the_chats_and_reports_news`.
- [x] SP4 Ledges from chat messages, the composer and widget cards; the pet stands and hops on them (drops through the panel top onto a ledge). Tests `idle_pets_tour_the_chat_messages`, `ledges_stay_inside_their_chat_panel`; picture pet-ledge.png.
- [x] SP5 New presets: celebrate, think, point, ledge hops; new `Dots` and `Check` glyphs (wave became the petting set, LP2). Test `a_finished_chat_gets_a_check_and_a_celebration`.
- [x] SP6 Evidence: engine tests above; frames rendered by `cargo run -p bhippi-pets --example pet_shots -- dragon <dir>` (pet-say.png, pet-ledge.png, pet-petting.png).


### Living pet: layout, petting and learning (BOSS, 2026-12-21)

- **Layout always current.** Panels and message ledges are measured while
  painting, but the pet was told in the *next* render, so the last change
  (a tab closed, one tab made full size, Settings opened, a chat scrolled)
  could stay unseen until something else redrew. Now the shell's last
  painted element compares this frame's measured panels and marks with the
  last frame's and asks for one more frame when they differ, so the pet
  always gets the final layout (no work while nothing moves). Settings is a
  panel too: the pet walks on it instead of losing every surface.
- **Petting.** A click picks one of 10 petting reactions (purr, hop with a
  heart, backflip, twirl, double hop, shy, zoomies, surprised, three hearts,
  show-off), never the same twice running. Quick clicks build up: 3 in a
  row and it is overjoyed (sparkles and a flip), 7 and it is dizzy.
- **Learning the user (`Bond`, saved in Bhippi's settings).** It counts pats,
  play (drags, throws, double clicks), finished tasks and pats after them,
  and which petting reactions get another click soon after. It then:
  picks reactions the user likes more often; after a finished task waits for
  a pat (heart, sits facing the user) if the user usually gives one, and
  keeps the celebration short if the user never does; explores and shows off
  more for a user who plays with it; shows idle hearts when affection is
  high (affection grows with pats, fades slowly without them).
- **Words only when they help.** A click says the chats' summary only when it
  has not said it in the last minute; other clicks are just petting.

- [x] LP1 Layout re-sync after paint (tab switch, full-size tab, Settings, scrolling); cached views keep their panels and marks. Tests `layout_changes_reach_the_pet_and_cached_panels_hold`, `a_group_drawn_again_replaces_its_old_marks_and_cached_ones_stay`.
- [x] LP2 Ten petting reactions, no repeats, click streaks (overjoyed, dizzy); a heart at once when patted mid-air. Tests `petting_varies_and_never_repeats_itself`, `quick_pats_make_it_overjoyed_then_dizzy`; picture pet-petting.png.
- [x] LP3 `Bond`: learns liked reactions, pats after tasks, play; saved as `pet.bond` and restored. Tests in bond.rs, `a_reaction_clicked_again_is_liked_more`, `the_bond_is_saved_and_read_back`.
- [x] LP4 Behaviour from `Bond`: waits for a pat, shorter celebration, more ledge tours for a playful user, idle hearts when fond. Test `it_learns_whether_tasks_earn_a_pat`.
- [x] LP5 Summary on click at most once a minute (settings_pet.rs `summed_up`) [unverified in the running app].
