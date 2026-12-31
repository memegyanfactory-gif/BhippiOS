# The fleet: every vehicle of the library

STATUS: WORKING, gently

The owner on 31 December 2026: "Carry on gently" and "continue everything and push commit and then push to git and make sure
to install it here on my local PC when everything is done". So: **one build or test at a time over ALL chats**, two jobs,
the lowest priority, a third of the processor: `bash scripts/gentle/gentle.sh <log> <cargo arguments>` does all of
it, `python scripts/gentle/now.py` shows what runs. No script that starts a build again by itself, no heavy work on the
graphics card. (On 30 December, 20:20, a helper's own build on all 32 threads beside two other chats' work brought the PC
to its knees: "my system is crashing pause everything".)

The joined version is `D:/BhippiBuild/merge-main`, branch `merge/vehicles-main`. This chat finishes and tests the library
there; the chat "Splash screen redesign" then runs all checks once, pushes, publishes and installs.

NEXT: everything that is on the page, with its numbers, stands in `PIECES.md` (written by
`python docs/vehicles/viewer/pieces.py`; run it after packing).

**The library goes into the software** (owner, 2026-12-30 19:08: "tell other season the splash screen one so it can learn
and add all the things that u added in library and improved so it can be inside the software ... so AI can use them and if
needed edit it or change it properly then push commit and install to latest version"). Who does what:

- The chat "Splash screen redesign": two more variants of `Maker` (buildings, plants), the shelves of the Library panel,
  the six old items replaced by ours, `engine_docs` and tips for every AI, and the proof in use.
- Here: `main` joined with `feat/vehicles` (`D:/BhippiBuild/merge-main`, branch `merge/vehicles-main`), the lists and small
  pictures of the shelves (`python tools/library/pieces.py`), materials drawn by our engine with tools for every AI, all
  checks on the joined version, then push, publish and install.

The material library is finished on the page: 486 materials in 19 kinds, made of 136 surfaces, 15 of them from
photographs; mixer, laying on any piece, maps for other programs. How it works: `docs/materials/GUIDE.md`; plan: G3.55.
No more materials (owner, 18:32), and no piece changes its material or texture (18:38).
Owner, 19:34: a user clicks Download on a model and it comes from our website, so the program stays light: engine plan G3.56 (a: only what is near is made; b: `xtask pieces` writes the web folder; c: Download in the panel; d: the owner still has to name the host).
Codex's three cars are deleted (owner, 19:28: "do not use any codex models they are bad"); no model of theirs anywhere.

Set aside, done only when the owner asks again: aircraft, spacecraft and ships made again with the mended maker (they are
fine as they are); ten vehicles without a place in the world; painted bands that smear on the nearest light copies; bare
paving in the town; beds, stairs and furniture in the 27 buildings (32 single pieces stand in the section Furniture). No
more buildings: the 27 stay. Drafts nobody has looked at yet (16 street pieces, rounder kerbs for 15 roads) lie in
`D:/BhippiBuild/drafts/street-2026-12-30`.

Knobs are settled: `{ n, key, min, max, step, of? }`. The ten props of the other chat (`tools/library/props/basics.py`) are
settings of our building maker and belong on the page and in the world.

The owner's order of 29 December 2026: finish the first 15 cars completely, then tanks, planes, fighter jets, rockets,
spaceships, UFOs, flying cars, pickups, garbage trucks, minivans, scooters, bikes, jet skis, boats, cruise ships and 3 to
5 warships up to the biggest one where helicopters land, and helicopters. "With same precision and same detailing from
inside and outside both. It should have everything." 300 to 400 pieces in total, properly categorized, all of them on
the page (`docs/vehicles/index.html`; `python docs/vehicles/serve.py` shows it at http://localhost:8731).

## After a new Windows (the owner formats this PC, 31 December 2026)

Everything that makes the pieces is in git: settings files, makers, the page, its scripts. Not in git, because it can be made
again: the page's data (`docs/vehicles/data`, 6 GB). Build the makers (`cargo build --release -p bhippi-vehicle --example
vehicles`, the same for `buildings` and `plants`), run each over its settings files with `--viewer docs/vehicles/data`, then
`python docs/vehicles/viewer/pack.py --thumbs`, `python docs/materials/pack.py` and `python docs/vehicles/viewer/pieces.py`. The
finished models themselves are at https://bhippi.com/library.json. What the chat had not finished, and the scripts it
checked with: branch `drafts/vehicles-2026-12-31`.

## How to go on with this work

- Worktree `D:\Projects\Bhippi OS\.claude\worktrees\vehicles`, branch `feat/vehicles`. Commit small and often, only your
  own paths: the PC restarts by itself. At most 5 helpers, `CARGO_BUILD_JOBS=3` each, no heavy work on the graphics
  card, no sound, nothing published or installed, no questions while the owner sleeps.
- The maker: `crates/bhippi-vehicle`. One `vehicles/<id>.vehicle.json` is one vehicle. The build disk is a slow hard
  disk: everyone builds in one folder without debug data, `CARGO_TARGET_DIR=D:/BhippiBuild/vehicles-fast
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo build -p bhippi-vehicle --example vehicles`.
- **The owner's bar** (29 December 2026): they like the cars as they are, and every other piece must reach the cars'
  quality, inside and outside, before it goes on the page. Quality before number.
- **No "Bhippi" on or in the models**, so that people can use them freely: not on tyres, liveries, badges, plates or
  screens, and not in the files (`extras.dynamic`, no `generator`). Neutral words of our own, no real makers either.
- What a file must hold: `CONTRACT.md`. What a settings file may say: `SETTINGS.md`. Paint and wear: `SHADING.md`.
- **A piece is done** when all of this holds: its shut lines are even (`--gauge`: no folds, next to nothing uneven); no
  part floats, sticks out or cuts through another; the inside is modelled wherever one can look or walk in; every lamp
  works (day, beam, tail, brake, reverse, indicators); what moves has its own node; it is 100% quads and within its
  budget; somebody has looked at it from all sides, close up and inside, and compared it with photos of real ones; it
  is packed for the page with a picture, a category and its facts.
- Tick `[x]` only then. `[~]` is built but not finished.

## Categories

The page filters by them and the library's shelves use the same ones (`category` in the settings file):

| `category` | On the page | Order numbers |
|---|---|---|
| `sports` | Race and sports cars | 1000 |
| `cars` | Sedans and everyday cars | 2000 |
| `offroad` | SUVs and off-roaders | 3000 |
| `trucks` | Trucks, vans and buses | 4000 |
| `bikes` | Bikes and scooters | 5000 |
| `army` | Tanks and army | 6000 |
| `planes` | Planes | 7000 |
| `jets` | Fighter jets | 8000 |
| `helicopters` | Helicopters | 9000 |
| `space` | Rockets, spaceships and UFOs | 10000 |
| `flying` | Flying cars | 11000 |
| `boats` | Boats and jet skis | 12000 |
| `ships` | Ships and warships | 13000 |
| `machines` | Work machines | 14000 |

`kind` says it more exactly ("Garbage truck") and is searched too.

## Wave 1: the first fifteen (finish these first)

| Id | Name | Category | State |
|---|---|---|---|
| supercar | Vyra R | sports | [x] 227,059 quads; looked at from all sides, close up, inside and with every lamp by night |
| hypercar | Halcyon LMX | sports | [x] 204,195 quads; looked at from all sides, close up, inside and with every lamp by night |
| gt-coupe | Marlowe GT | sports | [x] 234,443 quads; looked at from all sides, close up, inside and with every lamp by night; exhausts, doors' lines and door handles mended |
| race-gt | Torrent Cup | sports | [x] 226,678 quads; looked at from all sides, close up, in its cage and by night |
| formula | Monoposto One | sports | [x] 126,216 quads; looked at from all sides, close up, from the driver's seat (halo, wheel with its display) and by night |
| muscle | Ironside | sports | [x] 234,156 quads; looked at from all sides, close up, inside and by night; the owner's marked spots (front lamp, side window, door line, spoiler corner) mended |
| sedan-lux | Regent | cars | [x] 270,244 quads; looked at from all sides, close up, from all seats and by night |
| sedan-sport | Nocturne S | cars | [x] 239,008 quads; looked at from all sides, close up, from all seats and by night |
| hatch-rally | Pepper | sports | [x] 243,068 quads; looked at from all sides, close up, inside and by night; its four bonnet lamps switch on |
| suv-lux | Altara | offroad | [x] 289,216 quads, 0 folds, looked at from all sides and inside, every lamp by night |
| suv-box | Bastion | offroad | [x] 270,371 quads, 0 folds, looked at from all sides and inside, every lamp by night |
| offroad-4x4 | Burro 4x4 | offroad | [x] all four wheels, winch, open cabin, wear of a trail car: looked at from all sides and inside |
| pickup | Boulder HD | trucks | [x] 294,305 quads, 0 folds, looked at from all sides and inside, every lamp by night |
| semi | Longhaul 18 | trucks | [x] 380,451 quads, 0 folds, 9 mm uneven, looked at from all sides, cab and sleeper inside, every lamp |
| truck-6x6 | Mastodon 6x6 | trucks | [x] 445,214 quads, 0 folds, 0 mm uneven, looked at from all sides, cab and home inside, every lamp by night |

## Wave 2: one of everything the owner named

Named in the order they were asked for. Each is a base that later pieces are built from.

| Id | What | Category | State |
|---|---|---|---|
| tank-main | Modern main battle tank | army | [x] Aurochs 120: 367,135 quads; looked at from all sides, in the hull and the turret, at night; turret, gun, hatches move |
| tank-medium | Tank of the 1940s | army | [x] Hobnail 75: 308,452 quads; looked at from all sides, inside, at night; turret, gun, hatches move |
| airliner | Twin-engine airliner, cabin and cockpit | planes | [x] Halden 180: 426,200 quads, 0 mm uneven, looked at from all sides, open, gear up and inside |
| prop-trainer | Single propeller plane | planes | [x] Ostrel T2: 179,600 quads, 0 mm uneven, looked at from all sides, open, gear up and inside |
| jet-stealth | Twin-engine stealth fighter | jets | [x] Umbra S2: 214,700 quads, 32 mm of 52 m uneven (inside the intakes, not to be seen), looked at from all sides, bays with missiles open, gear up, engines on, cockpit |
| jet-delta | Single-engine delta fighter with canards | jets | [x] Corvane D: 216,800 quads, 0 mm uneven, looked at from all sides, open, gear up and inside |
| rocket-orbital | Launch rocket with stages, engines, capsule | space | [x] Talaria 2: 274,184 quads, 202.7 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, near, in the capsule, at night; engines swivel, boosters, stages, craft, capsule and tower come apart, hatch opens |
| rocket-booster | Booster that lands again, legs and grid fins | space | [x] Fulmar R1: 93,497 quads, 72.2 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, engines from below, engine bay and open top inside, sunny, cloudy, at sunset; moves: nine engines, four legs with telescopes, four lattice fins twice each, bay door |
| starfighter | Spaceship, one pilot | space | [x] Estoc 7: 274,369 quads, 116.1 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, near, in the cockpit, at night; canopy, folding wings, gear, bays and flaps move |
| starfreighter | Spaceship with bridge, hold and ramp | space | [x] Drayman K-90: 243,095 quads, 468 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, from below, pilot's seat, bridge, hold from both ends, sunny and at night; moves: ramp with its end, engine pods tilt, fans, turret, dish, five legs, side door, engine covers |
| ufo-saucer | UFO with dome, inside | space | [x] Visitor 47: 151,834 quads, 0 mm uneven, 0 folds; looked at from above, below, near, three places in the round room, at night with drive and rim lit; moves: rim turns with its lamps, legs, steps |
| flying-car | Flying car on ducted fans | flying | [x] Swallowtail Four: 97,114 quads, 0 mm uneven, 0 folds; looked at from all sides, near, driver's seat and behind, sunny and at night with all lamps; moves: canopy, fans tilt and turn, tail rudders, wheels, charging port |
| garbage-truck | Garbage truck, rear loader with moving hopper | trucks | [x] Magpie 26: 388,079 quads, 0 folds, 0 mm uneven; seen from all sides, near, in the cab and at night; tailgate, press, blade and bin lift move |
| minivan | Minivan, three rows | trucks | [x] Homeward 8: 298,945 quads; looked at from all sides, three rows of seats, at night |
| pickup-crew | Heavy double-cab pickup | trucks | [x] Drover 4500: 318,858 quads; looked at from all sides, front and rear seats, bed, at night |
| scooter-city | Motor scooter | bikes | [x] Lisetta 125: 143,442 quads; looked at from all sides, near, from the saddle, at night; steering and both wheels turn |
| scooter-kick | Electric kick scooter | bikes | [x] Flit 1: 73,224 quads; looked at from all sides, near, at night |
| bike-super | Superbike | bikes | [x] Vireo RR: 198,503 quads, all four-sided; 0 folds; seen from all sides, near, in the saddle and at night (beam, high beam, indicators, tail, brake, plate lamp); fairing with its inner side; steering and both wheels turn; packed |
| bike-cruiser | Cruiser | bikes | [x] Sundown 1700: 197,525 quads, all four-sided; 0 folds; V-twin with fins, pushrods and belt drive, wire wheels, leather saddles; seen from all sides, near, in the saddle and at night (three head lamps, indicators, tail, brake); steering and both wheels turn; packed |
| bike-dirt | Dirt bike | bikes | [x] Skirr 450: 142,619 quads; looked at from all sides, near, from the saddle, at night |
| bicycle-road | Road bicycle | bikes | [x] Tarn SL: 108,747 quads; looked at from all sides, near, from the saddle, at night |
| jetski | Jet ski: motorboat and bike in one | boats | [x] Mako RX 300: 55,671 quads; looked at from all sides, near, from the saddle, on the water |
| speedboat | Open speedboat | boats | [x] Skylark 24: 172,332 quads; looked at from all sides, near, at the wheel, in the cabin, at night |
| yacht | Motor yacht with cabins | boats | [x] Calypso 88: 523,112 quads; looked at from all sides, on deck, on the bridge, in saloon and cabins, at night |
| cruise-ship | Cruise ship | ships | [x] Aurora Serenade: 1,066,199 quads; looked at from all sides, on deck, at the pools, on the bridge, on a balcony, at night with its windows lit |
| battleship-heavy | The heaviest battleship: triple turrets, helipad aft | ships || [x] Sovereign: looked at from all sides, on deck and on its bridge; packed, numbers in `PIECES.md` |
| carrier | Aircraft carrier: deck, island, lifts, helipads | ships || [x] Meridian: looked at from all sides, on deck and on its bridge; packed, numbers in `PIECES.md` |
| destroyer | Destroyer with helipad and hangar | ships || [x] Halberd: looked at from all sides, on deck and on its bridge; packed, numbers in `PIECES.md` |
| frigate | Frigate with helipad | ships || [x] Kestrel: looked at from all sides, on deck and on its bridge; packed, numbers in `PIECES.md` |
| helicopter-attack | Attack helicopter | helicopters | [x] Tarrok A4: 251,800 quads, 0 mm uneven, looked at from all sides, open and inside |
| helicopter-rescue | Rescue helicopter with cabin and winch | helicopters | [x] Merrow R5: 285,800 quads, 20 mm of 112 m uneven, looked at from all sides, all doors open, gear up, at night and inside |

## Wave 3: the families, up to 300 to 400 pieces

A base gets relatives through `from` in the settings file: they share what is the same and differ in body, purpose and
fittings, never only in colour. Counted with waves 1 and 2. A piece of this list is done when it stands in `PIECES.md`.

- **sports (32)**: roadster, targa, spider, track-day car, Le Mans prototype, touring car, stock car, rally-raid car,
  drift coupe, time-attack car, dragster, land-speed car, hill-climb car, electric hypercar, grand tourer of the 1960s,
  roadster of the 1960s, wedge of the 1980s, racer of the 1930s, junior formula, oval racer, kart, hot rod, kei sports
  car, wide-body coupe, muscle convertible, lightweight club racer.
- **cars (30)**: compact hatchback, city car, kei car, estate, sports estate, shooting brake, limousine, stretch
  limousine, electric sedan, four-seat coupe, four-seat convertible, taxi, police sedan, unmarked police car, cars of
  the 1950s, 1960s, 1970s and 1980s, bubble car, hearse, driving-school car, delivery hatchback, robotaxi, lowrider.
- **offroad (26)**: crossover, coupe SUV, electric SUV, two-door 4x4, open safari 4x4, expedition 4x4 with roof tent,
  police SUV, mountain-rescue SUV, 6x6 off-roader, rock crawler, sand rail, dune buggy, side-by-side, quad, snowmobile,
  amphibious 4x4, desert racer, military 4x4, beach car.
- **trucks (58)**: single-cab, lifted, classic and utility pickups, tow truck, cargo van, high-roof van, camper van, food
  truck, ice-cream van, ambulance, police van, parcel van, cash van, motorhome, minibus, city bus, articulated bus,
  double-decker, school bus, coach, sleeper bus; box truck, flatbed, dump truck, concrete mixer, tanker, car carrier,
  logging truck, container truck, refrigerated truck, livestock truck, street sweeper, snow plough, water truck, fire
  engine, ladder truck, heavy wrecker, aerial lift, crane truck, side-loader garbage truck, skip truck, cab-over
  tractor, classic long-nose tractor, electric tractor; trailers: box, curtain, tanker, flatbed, lowboy, container.
- **bikes (36)**: naked bike, cafe racer, scrambler, chopper, bobber, tourer, adventure bike, supermoto, trial bike,
  electric motorcycle, police motorcycle, sidecar outfit, race replica, classic twin, moped, maxi scooter, three-wheel
  scooter, trike, auto rickshaw, cargo trike, mountain bike, city bike, BMX, folding bike, cargo bike, e-bike, tandem,
  time-trial bike, penny-farthing, child's bike, monowheel, light bike of the future.
- **army (34)**: heavy tank, light tank, tank destroyer, tank of 1917, infantry fighting vehicle, 8x8 carrier, tracked
  carrier, self-propelled howitzer, rocket launcher truck, air-defence vehicle, missile truck, armoured car, mine-proof
  truck, half-track, scout car of the 1940s, patrol 4x4, 6x6 army truck, tank transporter, bridge layer, recovery tank,
  amphibious carrier, command vehicle, radar truck, field ambulance, fuel truck, scout robot, hover tank, walker.
- **planes (34)**: wide-body airliner, double-deck airliner, regional jet, turboprop, business jet, cargo plane, big
  freighter, bush plane, seaplane, flying boat, biplane, triplane, aerobatic plane, glider, crop duster, water bomber,
  supersonic airliner, airliner of the 1930s, mail plane, ultralight, fighters and bombers of the 1940s, tanker plane,
  radar plane, racing plane, quadcopter drone, fixed-wing drone.
- **jets (22)**: air-superiority twin, multirole single, swing-wing, attack jet, trainer, jump jet, carrier jet, stealth
  single, stealth bomber, strategic bomber, spy plane, jets of the 1950s, interceptor, combat drone, sixth generation.
- **helicopters (20)**: light, news, police, medevac, transport, tandem rotor, heavy crane, naval, coaxial, scout,
  stealth, tilt rotor, firefighting, VIP, autogyro, two-seater of the 1950s, delivery drone.
- **space (40)**: moon rocket, heavy launcher, small launcher, space plane, capsule, lander, moon rover, Mars rover,
  station, satellites, telescope; interceptor, bomber, gunship, dropship, shuttle, corvette, cruiser, capital ship,
  miner, explorer, racer, escape pod, probe; mothership, cigar, triangle, sphere, alien fighter, alien walker.
- **flying (14)**: air taxi, police flying car, sports flying car, flying van, roadable plane, hover bike, hover board,
  racing pod, cargo drone, jet pack.
- **boats (34)**: stand-up and touring jet skis, RIB, fishing boat, trawler, sailing yacht, catamaran, superyacht,
  sailing dinghy, rowing boat, canoe, kayak, gondola, pontoon boat, airboat, tugboat, lifeboat, police boat, fire boat,
  hovercraft, hydrofoil, houseboat, offshore racer, hydroplane, pedal boat, longship, junk, galleon, submersible.
- **ships (28)**: battleship of 1916, fast battleship, missile cruiser, stealth destroyer, corvette, helicopter carrier,
  landing ship, patrol ship, minehunter, attack submarine, missile submarine, submarine of the 1940s, hospital ship;
  ferry, container ship, bulk carrier, oil tanker, gas carrier, icebreaker, research ship, ocean liner of 1912, paddle
  steamer, tall ship, car carrier, heavy-lift ship.
- **machines (24)**: excavator, mini excavator, bulldozer, wheel loader, backhoe, grader, roller, paver, dumper, mining
  truck, mobile crane, crawler crane, forklift, telehandler, tractor, combine, sprayer, skid steer, airport tug, golf
  cart, ride-on mower, drilling rig.

## Space and flying pieces

| Id | What | Category | State |
|---|---|---|---|
| rocket-small | Small carbon launcher | space | [x] Wren 1: 69,775 quads, 23.3 m of shut lines, 0 mm uneven, 0 folds; looked at whole, base, engines from below, fairing open over six satellites, stages apart, tower leaning, at night; moves: nine engines, upper stage, fairing halves, tower |
| rocket-heavy | Heavy launcher with three cores | space | [x] Albatross 9: 269,192 quads, 226.0 m of shut lines, 0 mm uneven, 0 folds; looked at whole, base, engines, fairing open over the satellite, boosters and stages apart, tower leaning, at night; moves: 27 engines, boosters, fins, hold-down arms, upper stage and engine, fairing halves, tower |
| rocket-moon | Three-stage moon rocket | space | [x] Tarn 5: 335,059 quads, 74.3 m of shut lines, 0 mm uneven, 0 folds; looked at whole, base, engines, spacecraft, white room, capsule from three seats, stages and petals apart, arms swung away, at night; moves: engines, three separations, petals, seven tower arms, hatch; the largest rocket of the lane with its platform and tower, 670,118 triangles (over the 550,000 of a vehicle); the tower stands on the platform |
| satellite-comms | Communications satellite | space | [x] Heron 3: 38,686 quads, looked at from all sides, from above and below, in the sun and at night; moves: solar wings turn and fold panel by panel, reflectors |
| satellite-earth | Weather and earth observer | space | [x] Skua W: 31,134 quads, looked at from all sides, from above and below, in the sun; moves: sounder goes round, dish, telescope cover, solar wing turns and folds |
| telescope-space | Space telescope | space | [x] Argus: 58,820 quads, 76.7 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, into the tube with its mirrors, the instrument bay, at night; moves: aperture door, bay door, solar wings turn and fold, dishes |
| probe-deep | Deep space probe | space | [x] Petrel 2: 30,874 quads, looked at from all sides, from above and below, at night; moves: instrument platform turns, cameras look round |
| rover-moon | Open car for the moon | space | [x] Pebble: 40,285 quads, 0 folds; looked at from all sides, a wheel near, from both seats, sunny and at night with its lamps; moves: all four wheels steer and turn, camera, dish |
| rover-mars | Six-wheeled Mars rover | space | [x] Sandpiper: 37,692 quads, 0 folds; looked at from all sides, near, sunny and at night; moves: corner wheels steer, wheels turn, head, dish, arm with three joints and its turret of tools |
| lander-moon | Moon lander | space | [x] Moth 1: 60,780 quads, 14.5 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, the front near, three places inside by day and at night; moves: upper half lifts off, hatch, dish, radar |
| capsule | Crew capsule with service part | space | [x] Kestrel C2: 101,756 quads, 44.1 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, near, from the couches, sunny and at night; moves: capsule comes off, nose cap, solar wings, engine |
| telescope-mirror | Telescope with a folding mirror | space | [x] Loom: 119,907 quads, 0 folds; looked at from all sides, the mirrors near, from behind, folded and open; moves: mirror wings, second mirror and its strut, solar wing, dish |
| gunship | Gunship | space | [x] Hammer 21: 188,008 quads, 181 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, pilot's seat, behind the pilots, hold with its door guns, sunny and at night with drives; moves: chin gun, turret, door guns, side doors, flaps, rudders, legs |
| racer-space | Racing ship | space | [x] Firefinch 88: 119,034 quads, 75 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, near, pilot's seat, sunny and at night with burning engines; moves: canopy, engines swing, fans, tail fins, skids, engine covers |
| dropship | Dropship | space | [x] Anvil 04: 270,781 quads, 0 mm uneven, 0 folds, 541,562 triangles; looked at from all sides, bridge, hold both ways, sunny and at night with the hold lit; moves: ramp, four engines tilt, fans, turret, side doors, rudders, legs |
| shuttle-space | Passenger shuttle | space | [x] Swiftline 11: 157,101 quads, 0 mm uneven, 0 folds; looked at from all sides, flight deck, cabin, passenger's seat, sunny and at night; moves: door, steps, engines tilt, fans, rudder, legs |
| interceptor | Interceptor | space | [x] Hoop 3: 68,248 quads, 0 mm uneven, 0 folds; looked at from all sides, near, pilot's seat, sunny and at night with the engine; moves: canopy, eight ring flaps, three legs |
| pod-work | Work pod | space | [x] Bobbin 05: 50,063 quads, 0 mm uneven, 0 folds; looked at from all sides, operator's seat, at night with four floods; moves: two arms with elbows and wrists, gripper, hatch |
| miner | Mining ship | space | [x] Mole 7: 175,338 quads, 0 mm uneven, 0 folds; looked at from all sides, driver's seat, behind the seat, sunny and at night with floods and engines; moves: drill boom, head and bit, grab arm, forearm and three fingers, four engines tilt, cab doors, legs |
| pod-escape | Escape pod | space | [x] Lifeboat 9: 65,122 quads, 77.9 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, from the bench, the console and the hatch, at night; moves: hatch |
| alien-fighter | Alien fighter | space | [x] Skarab: 52,880 quads, 0 mm uneven, 0 folds; looked at from all sides, pilot's nest, at night with its green drive; moves: wings beat, shell over the nest, six legs fold |
| alien-sphere | Alien sphere | space | [x] Moonstone: 136,876 quads, 184.4 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, below, at the great eye, the round hall, at night; moves: two rings turn, three legs, the lift |
| alien-triangle | Alien triangle | space | [x] Quiet Delta: 129,664 quads, 223.4 m of shut lines, 0 mm uneven, 0 folds; looked at from above, below, three places inside, at night with its lamps on the ground; moves: legs, ramp |
| alien-cigar | Alien cigar ship | space | [x] Long Night: 241,244 quads, 337.8 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, bow table, long hall, from the door, at night with lit windows; moves: door, steps, legs |
| alien-walker | Alien walker | space | [x] Heron on Stilts: 70,474 quads, 66.7 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, near, behind the eye and in the nest, at night; moves: hips and knees of three legs, both arms with their hands |
| yacht-space | Space yacht | space | [x] Soprano: 141,920 quads, 216.5 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, saloon, pilot's seat, from the sofa, bedroom, sunny and at night with the ring drive; moves: rudder, flaps, ailerons, stairs, legs |
| corvette | Corvette | space | [x] Lancet F 217: 238,030 quads, 847.1 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, below, captain's chair, pilot's seat, from the door, sunny and at night; moves: main gun, three turrets, missile hatches, airlocks, radar, dish, seven legs |
| bomber-space | Space bomber | space | [x] Night Heron: 143,979 quads, 209 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, above, into the open bay from below, pilot's seat and behind the crew, sunny and at night with the drives; moves: bay doors (seen shut), bomb drum, tail turret, flaps, legs |
| explorer | Exploration ship | space | [x] Far Look: 203,487 quads, 157 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, near at head, tanks and drives, pilot's seat, bridge, mess, sunny and at night; moves: the wheel turns, dish, radiators fold, airlock |
| station | Space station | space | [x] Perihelion: 416,122 quads, 531 m of shut lines, 0 mm uneven, 0 folds; looked at from all sides, near, in the dome, the laboratory, the greenhouse, sunny, sunset and at night; moves: solar wings turn and fold, radiators fold, robot arm in four joints with somebody in a suit, round wings, airlock, store hatch; 842,000 triangles (largest size) |
| satellite-nav | Navigation satellite | space | [x] Plover G: 32,958 quads, no shut lines (boxes under foil); looked at from all sides, its table of spirals, near, at sunset; moves: solar wings turn and fold, small dish, rods fold |
| space-plane | Space plane | space | [x] Tern 3: 161,702 quads, 0 mm uneven, 0 folds; hold doors and arm seen moving; looked at from outside, near, in the cockpit, in the open hold with its satellite and at night |
| cruiser-space | Space cruiser | space | [x] Bulwark C 041: 272,301 quads, 196.8 m of shut lines, 0 mm uneven, 0 folds, 544,602 triangles; looked at from outside, near at tower, windows and words, on the bridge from every seat and at night |
| carrier-space | Space carrier | space | [x] Continent: 360,821 quads, 721,642 triangles (one of the largest ships); the two hulls hang in nodes, so their shut lines are not in the measurement; looked at from all sides, near, on the bridge, in the hangar and at night |
| alien-mothership | Alien mothership | space | [x] Seven Leaves: 324,001 quads, 648,002 triangles (one of the largest ships), no shut lines that open; leaves seen closed and open; looked at from outside, near, in its hall from three places and at night |
| air-taxi | Air taxi with eight rotors | flying | [x] Halcyon: 139,642 quads, 0 mm uneven, 0 folds; looked at from all sides, near, in the cockpit and cabin, sunny and at night; doors, tilting rotors and spinning seen |
| hover-bike | Hover bike | flying | [x] Dragonfly: 30,963 quads, no shut lines; looked at from all sides, near, from the saddle, sunny and at night |
| flying-quad | One-seat multicopter | flying | [x] Mayfly: 36,587 quads, no shut lines; arms seen out and folded; looked at from all sides, near, from the seat, sunny and at night |
| jetpack | Jet pack with two fans | flying | [x] Grasshopper: 36,310 quads, no shut lines; looked at from all four sides, near, with the straps on, sunny and at night |
| flying-police | Flying police car | flying | [x] Kestrel 07: 125,648 quads, 94 mm uneven in 70 m (at the ends of four seams), 0 folds; looked at from all sides, near, from the driver's seat and from behind the mesh, sunny and at night |
| flying-ambulance | Flying ambulance | flying | [x] Sister Ann: 131,673 quads, 23 mm uneven in 87 m, 0 folds; looked at from all sides, near, from the pilot's seat, beside the patient and on the stretcher, sunny and at night |
| flying-van | Flying parcel van | flying | [x] Woodpecker 6: 116,053 quads, 23 mm uneven in 84 m, 0 folds; looked at from all sides, near, from below, from the driver's seat and in the hold from both ends, sunny and at night |
| hover-board | Hover board | flying | [x] Skimmer: 51,250 quads, no shut lines; looked at from all sides, near, from below, standing on it, sunny and at night with the coils alight |
| racing-pod | Flying race pod | flying | [x] Whiplash 8: 64,766 quads, 0 mm uneven, 0 folds; looked at from all sides, near, from the seat with the glass open and shut, sunny and at night |
| drone-cargo | Heavy freight drone | flying | [x] Stevedore H8: 107,565 quads, 0 mm uneven, 0 folds; looked at from all sides, near, from below, inside the container with its doors open and shut, sunny and at night |
| flying-sport | Flying sports car | flying | [x] Nightjar S: 83,533 quads, 0 mm uneven, 0 folds; looked at from all sides, near, from both seats, the doors open, from below, sunny and at night; moves: gull wing doors, front lid with luggage, rear wing, feet fold |
| flying-retro | Flying car of the 1950s | flying | [x] Cloudette 58: 82,500 quads, 35 m of shut lines, 191 mm of them slightly uneven (0.7 mm at the glass bubble's foot), 0 folds; looked at from all sides, near, from below (frame and pipes), from the front and back bench, doors, bubble and trunk open, sunny and at night; moves: glass bubble, doors with their chrome, trunk lid with luggage |
