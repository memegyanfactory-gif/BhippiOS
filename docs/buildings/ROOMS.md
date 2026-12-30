# Rooms and furniture

Kits in `crates/bhippi-building/kits/`: `f_*` is one piece, `room_<kind>` furnishes a room of any size and is taken by itself for a room of that kind.
All of it is made of the names in the palette, so a style changes it: cloth, cloth2, oak, walnut, cabinet, worktop, linen, enamel, shade, book, book2, book3, plant, rug, metal, iron, brass, pot. Only bread has a colour of its own (`#b57c3c`).

## What a room kit is told and how it decides

`w d h seed floor floors`, `sill_front sill_right sill_back sill_left` (9: no window), `door` and `door_front door_right door_back door_left` (99: no door), `stairs_x stairs_z stairs_w stairs_d`. A second and a third door in one wall go into `door2_front ...` and `door3_front ...` (99 when there is none); the kits already keep them free.
The kit turns itself so that its first door is on its right. For each wall it looks for the longest stretch between doors and stairs, and puts there only what is lower than the wall's lowest window. Doors keep 0.9 m or more. What is too large for the room gets smaller or stays away.
`places` holds free spots for loot. Everything a player would open is a moving node: Cupboards, Drawers, Fridge, Oven, Wardrobe, Lockers.
Values of its own go into `rooms.vars` or into the room's `kit.with`.

## Rooms

| Kit | State | Its own values | Seen in |
|---|---|---|---|
| room_living | done | hearth 1, sofa cloth, chairs cloth2, wood oak, lamp 0 | 4.5x4.85 fireplace, 3.8x3.6 television |
| room_kitchen | done | front cabinet, wood oak, chair 0, table 1 | 4.5x4.2, all doors open |
| room_dining | done | wood walnut, chair 2, cl cloth, lamp 3, laid 1, hearth 0 | 4.4x4.0 |
| room_bedroom | done | bed -1, kind 0, cl cloth, cover cloth2, wood oak, front cabinet, lamp 0 | 4.4x4.2, all doors open |
| room_bath | done | front oak, washer 1, feet 0 | 2.6x2.9 |
| room_hall | done | wood walnut, lamp 2, coats 1 | 2.6x5.6 with three doors |
| room_shop | done | goods 3, wood oak, front oak, lamp 1 | 6x5 grocer, 5x5.6 clothes, 4.6x4.6 bread, 5x5 flowers |
| room_cafe | done | wood oak, cl cloth, front cabinet, lamp 1, chair 3 | 7x5.4 |
| room_office | done | top oak, cl cloth, cab cabinet, lamp 4 | 8x6.4 |
| room_child | open |  |  |
| room_toilet | open |  |  |
| room_study | open |  |  |
| room_attic | open |  |  |
| room_garage | open |  |  |
| room_restaurant | open |  |  |
| room_bar | open |  |  |
| room_boss | open |  |  |
| room_meeting | open |  |  |
| room_reception | open |  |  |
| room_class | open |  |  |
| room_library | open |  |  |
| room_hospital | open |  |  |
| room_surgery | open |  |  |
| room_hotel | open |  |  |
| room_lobby | open |  |  |
| room_gym | open |  |  |
| room_church | open |  |  |
| room_museum | open |  |  |
| room_workshop | open |  |  |
| room_store | open |  |  |
| room_barn | open |  |  |
| room_stable | open |  |  |
| room_tavern | open |  |  |
| room_greathall | open |  |  |
| room_armoury | open |  |  |
| room_tatami | open |  |  |
| room_cell | open |  |  |
| room_firebay | open |  |  |
| room_theatre | open |  |  |
| room_laundry | open |  |  |
| room_corridor | open |  |  |
| room_locker | open |  |  |
| room_server | open |  |  |
| room_bunk | open |  |  |

## Pieces

Origin: what stands at a wall has the middle of its back there and looks to +z; what stands free has its middle there; what hangs on a wall the middle of its back; lamps the ceiling. The about line of each says so. Those with (opens) have moving doors or drawers when they stand among `nodes`, and are shut among `parts`.

| Kit | What it is | Values |
|---|---|---|
| f_armchair | An armchair with a wooden frame and loose cushions; back at the origin | w 0.76, d 0.82, m cloth2, wood oak, pillow 0 |
| f_basin | A wash basin with its mirror, back at the origin. w up to 0.55: on a foot, wider: on a cabinet, from 1.15 with two basins. mirror 0: none (a window is there) | w 0.8, d 0.47, h 0.86, mirror 1, m oak, top enamel, knob brass, lamp 1 |
| f_basket | A woven basket, open; a blanket in it | w 0.34, h 0.24, m shade, in linen |
| f_bath | A bath along a wall: its long side at the origin, x from -w/2 to w/2, taps at the left end. kind 0: with a panel, 1: free on feet; screen: a glass pane at the tap end | w 1.7, d 0.76, h 0.57, kind 0, screen 1, panel cabinet, towel 1, shower 1 |
| f_bed | A bed with its head at the origin, the foot to +z. w 0.9 to 1.8 wide. kind 0: an upholstered head, 1: a wooden frame with slats; made: how neatly it is made; throw: a blanket over its foot | w 1.6, l 2.02, kind 0, m cloth, wood oak, linen linen, cover cloth2, throw 1, top 0.5 |
| f_bench | An upholstered bench along a wall, back at the origin, w long | w 2.4, d 0.58, h 0.95, m cloth, wood walnut |
| f_bin | A waste bin with paper in it, its middle at the origin | r 0.14, h 0.3, m iron, full 1 |
| f_bookcase | A bookcase against a wall: back at the origin. Books by chance, some shelves with other things | w 0.9, h 2.05, d 0.3, m oak, things 1, doors 0 |
| f_books | A row of books standing on the origin's height, backs to +z, from -w/2 to w/2. lean: the last one leans | w 0.6, d 0.21, h 0.3 |
| f_bowl | A bowl, with fruit if asked | r 0.14, h 0.075, m pot, fruit 1 |
| f_bucket | A zinc bucket with a bunch of flowers; col 0 to 4: their colour, by chance below 0 | h 0.3, r 0.125, col -1, n0 9, up 0.32 |
| f_cabinet | A steel cabinet, back at the origin. kind 0: drawers for files, 1: shelves with binders, 2: a low one with two sliding doors | w 0.8, h 1.3, d 0.45, kind 0, m cabinet, top 1 |
| f_cakes | Cakes, rolls and sandwiches on plates and trays for a glass case: the origin is the shelf's middle | w 0.9, d 0.4, kind 0 |
| f_chair | A chair, the middle of its seat over the origin, it looks to +z. kind 0: wood with slats, 1: a moulded shell on wooden legs, 2: upholstered, 3: bistro, bent wood | kind 0, m oak, m2 cloth, shell enamel, w 0.43 |
| f_chair_office | An office chair on castors; the origin is the floor under it, it looks to +z | m plastic, cloth cloth, mesh 1, arms 1 |
| f_chest (opens) | A chest of drawers (or a bedside table), back at the origin: rows of drawers, columns by its width; top 1: a lamp, a book and a small thing on it, 2: a mirror with bottles. Its drawers open | w 0.9, h 0.84, d 0.44, m oak, front $m, knob brass, open 0, top 0, leg 0.1 |
| f_clock | A clock on a wall: the middle of its back at the origin | r 0.15, m iron |
| f_clothes | Clothes on hangers under a rail along x: the origin is the rail's middle; w: how long the rail is, l: how long the clothes, full: how many of the places are taken | w 1.0, l 0.85, full 0.9, rail metal, step 0.075 |
| f_coathooks | A board with hooks on a wall, coats, a scarf, a hat, a bag on it: the origin on the wall at the board's height | w 0.9, m oak, full 0.75 |
| f_cooler | A water cooler with its bottle, back at the origin |  |
| f_counter | A shop counter, its middle at the origin, the customer at +z. glass: a part of it (0 to 1, from the left) is a glass case with goods; till: where the till stands (share of the width from the middle) | w 2.2, d 0.62, h 0.95, m oak, front cabinet, top worktop, glass 0.5, kind 0, till 0.28 |
| f_crate | A wooden crate, its middle at the origin; fill 1 apples, 2 greens and carrots, 3 potatoes, 4 bottles, 0 empty; tilt it with rot | w 0.5, h 0.24, d 0.34, m oak, fill 1 |
| f_curtains | A pair of curtains on a rod: the origin is on the wall, on the floor, under the middle of the window; w: width of the window, top: height of the rod, foot: where they end, open: how far they are drawn back | w 1.2, top 2.25, foot 0.02, open 0.7, m curtain, rod brass, tie 0 |
| f_desk | A desk: whoever works sits at +z and looks to -z; the middle of its top over the origin. drawers 1: a cabinet on the right, -1 on the left; screens: how many; divider: a felt screen at its back; things: papers, a mug, a plant, a phone | w 1.6, d 0.8, h 0.74, top oak, m iron, drawers 1, screens 1, divider 0, things 1, kind 0, lamp 0 |
| f_dummy | A tailor's dummy in a dress or a coat, its foot's middle at the origin | m cloth, kind 0, skin linen |
| f_espresso | An espresso machine with two groups, cups on it; whoever makes the coffee stands at +z; back at the origin | m metal |
| f_fireplace | A fireplace with its chimney breast, back at the origin; h: height of the room. fire 1: embers glow | w 1.5, h 2.6, d 0.36, wall inner, m stone, brick chimney, fire 1, shelf 1, ow 0.72, oh 0.74 |
| f_folded | A pile of folded clothes or towels on the origin's height | w 0.3, d 0.26, n 4, white 0 |
| f_fridge (opens) | A tall fridge with a freezer below, back at the origin; notes on its door; both doors open | w 0.6, h 1.86, d 0.64, m enamel, knob metal, notes 1 |
| f_goods | Goods on a shelf: the origin is the shelf's middle, the front is +z. kind 0 bread, 1 books, 2 clothes, 3 grocer's jars, tins and boxes, 4 plants in pots, 5 bottles, 6 toys and gifts | w 0.9, d 0.32, h 0.34, kind 3 |
| f_grinder | A coffee grinder, back at the origin |  |
| f_kettle | A kettle | m metal, h 0.22 |
| f_kitchen (opens) | A kitchen run along a wall, back at the origin, from -w/2 to w/2: base units, worktop, sink, hob over an oven, wall units with an extractor (only if wall is 1), things on the worktop. sink and hob: which unit they stand in, counted from the left; -1 none. Its doors, drawers and the oven open | w 3.0, h 2.6, d 0.62, wall 1, sink -9, hob -9, m cabinet, m2 $m, top worktop, knob brass, tile inner_wet, wash 0, wy 1.46 |
| f_kitchen_things | What stands on a worktop, along x from -w/2 to w/2, its back towards -z: boards, jars, a pot of spoons, a kettle, a bread bin, a plant | w 1.2 |
| f_lamp_ceiling | A lamp under a ceiling: the origin is the ceiling, it hangs down by `drop`. kind 0: a drum of cloth, 1: a pendant of enamel, 2: an opal globe, 3: five arms with small shades, 4: a flat panel for offices (w x d), 5: spots on a rail (w long), 6: a flush dish | kind 0, drop 0.55, r 0.24, m brass, shade shade, w 0.6, d 0.6, col book2 |
| f_lamp_floor | A standing lamp, its foot's middle at the origin. kind 0: a straight pole with a drum shade, 1: three wooden legs, 2: an arc over a table (it reaches along +x by `reach`) | h 1.6, kind 0, m iron, wood oak, shade shade, reach 1.05 |
| f_lamp_table | A table lamp. kind 0: a turned foot with a shade, 1: a desk lamp with an arm (it looks to +z) | kind 0, m brass, foot book2, shade shade, h 0.46 |
| f_leaf | One leaf: grows from the origin along +z, `l` long and `w` wide, it sinks by `sag` at its tip | l 0.3, w 0.12, sag 0.2, m plant, fold 0.25 |
| f_menuboard | A blackboard with a menu on a wall: the middle of its back at the origin. stand 1: it stands on the floor as a folding board | w 1.1, h 0.8, m oak |
| f_mirror | A mirror on a wall: the middle of its back at the origin. round 1: a round one | w 0.6, h 0.9, m brass, round 0 |
| f_monitor | A screen for a desk, its foot's middle at the origin, it looks to +z; show 0 to 3: what is on it, -1: off | w 0.56, show 0, m plastic |
| f_mug | A mug with something in it | m enamel, r 0.04, h 0.092, in rail |
| f_pan | A pan with its lid or without, the handle to +x | r 0.11, h 0.1, m metal, lid 1 |
| f_picture | A picture in a frame on a wall: the middle of its back at the origin, it looks to +z. kind 0: a landscape, 1: shapes, 2: a plant on paper, 3: a portrait; by chance if below 0 | w 0.6, h 0.45, frame walnut, kind -1, mat 1 |
| f_pillow | A cushion: lies flat, its middle at the origin, pinched at its corners | w 0.45, d 0.45, t 0.15, m cloth2, k 8 |
| f_plant | A plant in a pot, its middle at the origin. kind 0: a rubber plant with large leaves, 1: upright blades, 2: a fern, 3: a little tree; h: how high all of it is | h 1.2, kind 0, r 0.16, ph 0.28, pot pot, m plant |
| f_pot | A small plant in a pot | h 0.3, m plant, r 0.062 |
| f_printer | A large copier, back at the origin | m enamel |
| f_rack | Shop shelves against a wall, back at the origin: goods as in f_goods; low: a cupboard at its foot; crown: a board with a light on top; two 1: goods to both sides (then its middle is at the origin) | w 1.0, h 2.1, d 0.38, kind 3, m oak, back $m, low 1, crown 1 |
| f_radiator | A radiator on a wall or feet, back at the origin; columns by its width | w 1.0, h 0.6, m enamel, y 0.1 |
| f_rail | A clothes rail against a wall with a shelf of folded clothes above it, back at the origin | w 1.4, h 2.0, d 0.42, m iron, wood oak |
| f_rug | A rug, its middle at the origin, with fringes at its short ends | w 2.3, d 1.6, m rug, fringe 1 |
| f_setting | A place laid on a table: the diner sits at +z; the origin on the table top | glass 1, cup 0, plate 1 |
| f_shoerack | A low rack with shoes, back at the origin; a seat cushion on top if seat | w 0.8, d 0.32, h 0.46, m oak, seat 1 |
| f_shower | A shower in a corner: back at the origin, glass in front and on the right side | w 0.9, d 0.9, h 2.0, side 1 |
| f_sofa | A sofa against a wall: back at the origin, seat to +z. n seats by its width; pillows and a blanket lie about | w 2.1, d 0.92, h 0.82, arm 0.17, m cloth, m2 cloth2, leg walnut, pillows 1, throw 0 |
| f_stack | Books lying on each other | n 4, w 0.22, d 0.3 |
| f_stand | A stepped stand for a shop, back at the origin: kind 0 crates with fruit and greens, 1 buckets with flowers, 2 baskets with bread | w 1.5, d 0.95, h 0.8, kind 0, m oak |
| f_stool | A stool, its middle at the origin. high: a bar stool with a footrest | h 0.45, m oak, iron iron, high 0, r 0.165 |
| f_table | A dining table, its middle at the origin: a plank top on four tapered legs | w 1.8, d 0.9, h 0.745, m oak, leg $m, t 0.034 |
| f_table_coffee | A low table, its middle at the origin; books, a bowl, a mug on it | w 1.1, d 0.6, h 0.42, m oak, things 1, shelf 1 |
| f_table_goods | A table in a shop with piles of goods as in f_goods, its middle at the origin | w 1.3, d 0.75, h 0.78, kind 1, m oak |
| f_table_round | A round table on one foot, its middle at the origin. kind 0: iron foot, 1: turned wood | r 0.35, h 0.74, m oak, foot iron, kind 0 |
| f_throw | A blanket laid over an edge: over a sofa's arm or a chair's back. Its fold runs along z at the origin's height, `l` hangs down on both sides, `t` is how thick the arm is | w 0.62, l 0.42, l2 0.3, t 0.18, m cloth2, m2 linen |
| f_till | A till with a customer's display and a card reader: it is served from -z, the customer stands at +z |  |
| f_towels | A towel rail on a wall with towels: the middle of its foot on the wall at the origin's height | w 0.55, h 0.9, m chrome, c cloth, ladder 1 |
| f_tv | A television on a low board, back at the origin; w: how wide the board is | w 1.7, d 0.4, h 0.46, tv 1.25, m walnut, front cabinet |
| f_umbrellas | An umbrella stand, its middle at the origin | m iron |
| f_vase | A vase with twigs or flowers | h 0.26, r 0.075, m linen, kind 0 |
| f_wardrobe (opens) | A wardrobe with clothes in it, back at the origin; doors by its width, they open. open: this door is left away (-1: none) | w 1.8, h 2.15, d 0.6, m oak, door cabinet, knob brass, open -1 |
| f_washer | A washing machine, back at the origin; a basket with laundry on it if top | w 0.6, h 0.85, d 0.58, m enamel, top 1 |
| f_wc | A lavatory with its cistern, back at the origin; roll: a paper holder and a brush beside it (1 on its left, -1 on its right) | m enamel, seat enamel, roll 1 |
| f_whiteboard | A white board on a wall with notes: the middle of its back at the origin | w 1.6, h 1.0 |
