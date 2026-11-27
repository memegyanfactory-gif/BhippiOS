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
