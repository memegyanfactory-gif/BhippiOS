# Maya controls reference

How Autodesk Maya's viewport behaves, for Bhippi's scene viewport and model editor. Researched 2026-12-17, against
the Maya 2025 help unless a version is named. No Maya was run for this.

## How far to trust each line

| Tag | Meaning |
|---|---|
| (none) or **A** | Stated in Autodesk's help, page linked in the section |
| **I** | Measured or read from a picture on an Autodesk help page. Colours are from compressed images: treat as +/- 5 per channel |
| **K** | From [Maya Workflow Kit for Blender](https://github.com/5hyuns/maya-workflow-kit-for-blender), an independent GPL re-implementation that targets Maya 2026. Facts only; do not copy its code. It is secondary, but its create menu equals the owner's picture and its component menu and colours equal Autodesk's pictures, item for item |
| **[unverified]** | No source found. From general knowledge, or a suggestion |

Autodesk pages below are written `B:GUID` and `M:GUID`; the full address is
`https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID.htm` and `.../Maya-Modeling/files/GUID.htm`.

---

## 1. Default hotkeys

Sources: [All Maya hotkeys 2025](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-KeyboardShortcuts/files/GUID-30CACC9D-8FBE-4B85-8A8F-C5ADF32DDD4E.htm),
[2009](https://download.autodesk.com/us/Maya/2009help/files/PC_Maya_Hotkeys.htm),
[Modeling Toolkit hotkeys](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Modeling/files/GUID-DAD42E62-3E23-4A00-93E9-4F4A193F3057.htm),
[View hotkeys](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-8D330D02-98DC-441F-872E-4648BC23DCFF.htm).
K rows: the kit's Maya 2026 table, `src/allset/keymap/hotkey_data.py`. On macOS Alt = Option; Ctrl stays Control for most keys.

### Tools

| Key | Tap | Hold |
|---|---|---|
| Q | Select tool | + LMB: select marking menu |
| W / E / R | Move / Rotate / Scale | + LMB: that tool's marking menu |
| T | Show Manipulator tool (the tailored handles of the last node, light, camera, extrude) | |
| Ctrl+T | Universal Manipulator (bounding box; objects only) | |
| Y | Last tool that is not Q/W/E/R (Multi-Cut, Quad Draw...) | |
| D or Insert | Toggle pivot editing | D held: pivot editing until release |
| J | | Step snapping while held |
| Shift+J | | Relative step snapping while held |
| `+` or `=` / `-` | Manipulator bigger / smaller | |
| ` (backtick) | Toggle tweak mode | Tweak mode until release |
| B | Toggle soft selection | + LMB drag: radius from its current size. + MMB drag: radius from 0 |
| Enter / Esc | Complete / cancel the tool (Esc: K) | |
| Tab | Swap marquee and drag select. In the in-view editor: next value | Temporary drag select after a marquee |

### View

| Key | Action |
|---|---|
| F / Shift+F | Frame selection in this view / in all views. Nothing selected: same as frame all |
| A / Shift+A | Frame all in this view / in all views. A held + LMB: history marking menu |
| Ctrl+F, Ctrl+Shift+F | Frame selection with children. K says Ctrl+F became Search in 2026 |
| Space tap | Toggle the panel under the pointer between four view and full |
| Space hold | Hotbox |
| Shift+Space / Ctrl+Space | Enlarge the view under the pointer / the same and hide the rest of the UI |
| `[` / `]` | Undo / redo view change (camera history is separate from scene undo). Also Alt+Z / Alt+Y |
| Home (K), Alt+Home (A) | Default view. Autodesk's own pages disagree on which |
| Alt+B | Cycle the background colour |
| `{` / `}` | Previous / next panel layout |
| Shift+M, Ctrl+Shift+M, Ctrl+M | Show or hide panel menus, panel toolbar, main menu |
| Alt+X | Walk tool |
| Alt+5 | Wireframe on shaded. K; Autodesk words it "switch between wireframe and shaded" |
| no default key | Grid on/off. The Alt+G that search engines show is not in the official table |

### Shading and smoothness

| Key | Action |
|---|---|
| 4 | Wireframe |
| 5 | Shaded, no textures |
| 6 | Shaded and textured |
| 7 | Use all lights. An extra switch on the lighting, not a fourth exclusive mode |
| 1 / 2 / 3 | Mesh as it is / cage plus smoothed / smoothed preview. Acts on the **selected object**, not the view |
| PgUp / PgDn | Smooth preview level up / down |

### Selection and components

| Key | Action |
|---|---|
| F8 | Object mode / component mode, with a short message in the view (picture: B:GUID-5C5F2B9B-BE16-4C49-B72B-70EA7CB4C688) |
| F9 / F10 / F11 / F12 | Vertex / edge / face / UV |
| F7 or Ctrl+Tab | Multi-component |
| Alt+F9 | Vertex face |
| Ctrl+F9 / F10 / F11 / F12 | Convert selection to vertices / edges / faces / UVs |
| `>` / `<` | Grow / shrink selection (needs Shift on US keyboards) |
| Ctrl+`>` / Ctrl+`<` | Grow / shrink along the loop (K) |
| Arrow keys | Pick walk: parent, child, sibling for objects. Components: Left/Right on an edge selects its loop, then steps to the parallel loop |
| Ctrl+Shift+A, Alt+D, Ctrl+Shift+I | Select all, select none, invert (K) |
| Ctrl+1 | Isolate selected in this panel. Shift+L in 2009 and 2016; Ctrl+1 from 2022 at the latest |

### Display

| Key | Action |
|---|---|
| H | Toggle visibility and keep the selection |
| Ctrl+H / Shift+H | Hide selection / show selection |
| Ctrl+Shift+H | Show last hidden |
| Alt+H | Hide unselected |

### Snapping: active only while held

| Key | Action |
|---|---|
| X | Grid |
| C | Curve (edges count [unverified]) |
| V | Point: vertex, CV or pivot |
| J | Step. Defaults 1 unit, 15 degrees, 1 for scale (Show Manipulator page, B:GUID-E368AEA1-6B14-46BF-B329-8C966565C989) |
| Shift+X, Shift+C, Shift+V | The same snaps (K) |

### Editing and modelling

| Key | Action |
|---|---|
| Z or Ctrl+Z / Shift+Z or Ctrl+Y | Undo / redo (plain Z: K) |
| G | Repeat the last action |
| Shift+G | Repeat it at the pointer position |
| Ctrl+D | Duplicate in place |
| Shift+D | Duplicate with transform: repeats the offset made since the last duplicate |
| Ctrl+Shift+D | Duplicate Special |
| Ctrl+G | Group |
| P / Shift+P | Parent to the **last** selected / unparent |
| Delete, Backspace | Delete. In component mode with nothing selected it deletes the **highlighted** component (M:GUID-70583D4F-EAB5-440D-B72D-C87D295FFB7D) |
| Ctrl+Delete, Ctrl+Backspace | Delete edges together with their spare vertices (K) |
| Ctrl+E | Extrude |
| Ctrl+B | Bevel (K for 2026; in 2009 it was a Paint Effects key) |
| Ctrl+X / C / V | **Cut / copy / paste.** Not Multi-Cut |
| Ctrl+Shift+X | Multi-Cut (2022 and later) |
| Ctrl+Shift+Q | Quad Draw (2022 and later) |
| Alt+arrows | Nudge by one pixel |
| S, Shift+W / E / R | Set key on all / translate / rotate / scale |

**Version notes.** The 2009 table already has Q W E R T Y, G, A F, 1-7, X C V J, P and F8-F12 as today: those are safe muscle
memory. Multi-Cut, Quad Draw and Ctrl+1 isolate keys are newer. Plain Shift+X is not a modelling key.

---

## 2. Mouse

Sources: [camera moves](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-941480C1-9BDA-4DB3-8EA8-113A0D6FAF1F.htm),
[camera tools](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-DDE25A30-0D59-4F92-8150-98DD12EF39DE.htm),
[tumble options](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-A3305185-DFBD-42BF-8A70-59208C2C9887.htm),
[dolly options](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-A2851E8C-A4EE-4546-B383-27D9CB530AB8.htm),
[selecting](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-5C5F2B9B-BE16-4C49-B72B-70EA7CB4C688.htm),
[selection preferences](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Customizing/files/GUID-8C8BA1F4-59EE-4A02-BFE7-9193C0D6F5BE.htm),
[moving](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-ABF1A141-7860-4234-889B-00278F20B9A3.htm).

### Camera

| Input | Action |
|---|---|
| Alt+LMB drag | Tumble about the camera's **centre of interest** (default). Framing sets that point |
| Alt+MMB drag | Track |
| Alt+RMB drag, or Alt+LMB+MMB | Dolly. Speed scales with the distance to the centre of interest [unverified] |
| Shift with tumble or track | Constrain to horizontal or vertical |
| Ctrl+Alt+LMB box | Box dolly: left to right goes in, right to left goes out |
| Wheel | Dolly in steps [unverified in the help]. Wheel up is in. Toward the view centre by default; toward the pointer only with "Towards center" off |
| Tumble in an ortho view | Locked by default: nothing happens |

Selecting an object does **not** move the camera, nor its tumble point: following the selection is an option that needs Tumble Pivot mode.

### Clicking and dragging with LMB

| Input | Action |
|---|---|
| Click | Replace the selection. Click on nothing clears it [unverified] |
| Shift+click | **Toggle** |
| Ctrl+click | Remove |
| Ctrl+Shift+click | Add, never removes |
| Drag from empty space | Marquee, with the same modifiers. Anything touched counts [unverified] |
| Alt pressed during a marquee | Move the marquee box |
| Drag on a manipulator handle | Transform along that handle |
| Drag on an object that is not under a handle | **Marquee, by default.** The preference "Click drag select" (off by default) makes one click-drag select and move |
| Last object selected | The key object: its own highlight colour, its pivot is used for the group |

### Dragging with MMB

| Input | Action |
|---|---|
| MMB drag **anywhere** | Uses the active (yellow) handle. The pointer need not be near it |
| MMB drag with the centre active | Free move in the view plane |
| Shift+MMB, no handle selected | Constrain to the direction you start dragging |
| MMB click with a snap on | Jump to the snap target |
| Ctrl+MMB, components | Move: along normals. Rotate: each around its own X. Scale: own YZ |
| Ctrl+click an arrow or scale box | Activate the matching plane handle |

### Modifiers on a manipulator drag

| Input | Object mode | Component mode |
|---|---|---|
| Shift + drag | Duplicate and move the copy | Extrude (smart extrude) |
| Ctrl+Shift + drag | | Slide along edges |
| Hold X / C / V / J | Snap | Snap |

A snap with an arrow dragged stops at the target's position **along that axis only**
([snapping](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-E6E866EE-EEE8-4974-A3E7-9AD6ADBB9BCD.htm)).

### Loops, rings and paths

| Input | Result |
|---|---|
| Double click an edge | Whole edge loop ([page](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Modeling/files/GUID-EB713BC6-3402-4BE6-8475-BB9FF53439AA.htm)) |
| Edge, then Shift+double click another on that loop | Only the edges between |
| Edge, then Shift+double click a **parallel** edge | Edge ring, whole if adjacent, part if further away (M:GUID-814BADD4-9D5A-4B01-ACB1-CBAD8D1026E4) |
| Face, then Shift+double click an **adjacent** face | Whole face loop in that direction (M:GUID-5F653F7D-DF69-4277-A423-2BE46DC1A5E8) |
| Face, then Shift+double click a face further along | Only the faces between |
| Vertex, same two gestures | Vertex loop, or the part between (M:GUID-C8C48B82-85C3-427E-8CE5-E99942FACE0D) |
| Double click a face or vertex alone | Selects the whole shell [unverified]. It is **not** a loop |

Loop rule: at a vertex with 4 edges continue with the opposite edge, stop otherwise. Ring rule: across a quad continue with the
opposite edge, stop at any other face.

### Component selection behaviour

| Topic | Behaviour |
|---|---|
| Marquee through the model | **Yes by default**: hidden components behind are selected too |
| Camera based selection | Option: only what the camera sees. "Auto" = on in shaded, off in wireframe and X-ray (B:GUID-72C0C337-FBA7-4009-9D91-57D0587A17BA) |
| Highlight nearest | On by default: the closest component lights up before the click |
| Select dead space | 4 px: how far outside the mesh outline a component can still be picked |
| Tweak dead space | 120 px, same idea while in tweak mode |
| Multi-component | The component nearest the pointer decides its type. A marquee with nothing selected takes vertices; otherwise the type already selected, vertex before edge before face |
| Switching type | Each type keeps its own selection, and gets it back when you return |
| Drag select style | Paints over components without a brush size |

### Tweak mode and soft selection

| Topic | Behaviour |
|---|---|
| Tweak | Drag a component directly, with no manipulator: MMB in the plain mode, LMB in the Toolkit's Tweak/Marquee style, where a drag starting in empty space is a marquee. Pages: B:GUID-4E480668-4BF3-4E27-823B-41DB4C61C19A, M:GUID-7EC09146-E5E8-449E-83D7-BFE7C780C32D |
| Soft select colour | Gradient over the area of influence, shown on hover before any click. Yellow at the centre through red to black [unverified] |
| Falloff | Volume (sphere), Surface (along the mesh), Global, Object |

---

## 3. Marking menus

Sources: [Marking menus 2025](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-8BA1A3AA-4C44-4779-8B22-0AAE3627E8EB.htm)
for the contents. Autodesk prints positions only for the RMB component menu, as a picture. Other positions: **K**
(`src/allset/marking/menus.py`). `>` = submenu, `[]` = has an option box.

### Behaviour

| Topic | Value |
|---|---|
| Choose | Press, drag in a direction, release. Distance and exact hit do not matter. A fast flick works before the menu is drawn |
| Click without moving | Menu stays open, click an item |
| Submenu | Opens in place, at the item, as a new ring |
| Option box | Small square at the right end; releasing on it opens the options |
| Ring (K, at 100 % UI scale) | Centre to item 55 px, item 21 px high, text padding 25 px, rows below 20 px high, first row 21 px under the ring |
| Dead zone (K) | 10 to 12 px |
| Delay before drawing (K) | 150 ms, the kit's own choice, not a documented Maya value |
| Submenu dwell (K) | 100 ms at rest, the kit's own choice. A flick past a submenu item picks inside it without stopping |
| Colours (I) | Item `#525252`, highlight `#5285A6`, black hairline border, light text, a grey line from a small centre circle to the pointer |

### 3.1 Shift+RMB, nothing selected: create

Positions are from the owner's picture and equal K.

| NW | N | NE |
|---|---|---|
| Plane [] | Create Polygon Tool [] | Disc [] |
| **W** Cylinder [] | | **E** Sphere [] |
| **SW** Cone [] | **S** Cube [] | **SE** Torus [] |

List: Platonic Solid [], Pyramid [], Prism [], Pipe [], Helix [], Gear [], Soccer Ball [] | Super Ellipse [], Spherical Harmonics [],
Ultra Shape [], Type, SVG, Quad Draw Tool [] | Interactive Creation (check), Exit On Completion (check) | Polygon Display All >.

Polygon Display All: backface culling on / off for all | geometry borders, texture borders | face normals, vertex normals |
face centres, hidden triangles, vertices | reset.

### 3.2 Shift+RMB, mesh selected in object mode (K)

| NW | N | NE |
|---|---|---|
| Sculpt Tool [] | Target Weld Tool [] | Fill Holes |
| **W** Multi-Cut [] | | **E** Append to Polygon Tool [] |
| **SW** Insert Edge Loop Tool [] | **S** Extrude | **SE** Soften/Harden Edges > |

List: Offset Edge Loop Tool [], Smooth [], Unsmooth [], Subdiv Proxy [], Crease Tool [] | Project Curve on Mesh [], Split Mesh with
Projected Curve [] | Mirror [], Mapping > | Triangulate, Quadrangulate [], Reduce [], Remesh [], Retopologize [] | Transfer Vertex
Order | Separate, Combine [], Booleans > | Cleanup..., Connect Tool [], Quad Draw Tool [] | Polygon Display >.

### 3.3 Shift+RMB, vertices (K)

| NW | N | NE |
|---|---|---|
| Paint Select Vertices | Merge Vertices > | Average Vertices |
| **W** Multi-Cut [] | | **E** Chamfer Vertex [] |
| **SW** Delete Vertex | **S** Extrude Vertex [] | **SE** Vertex Normals > |

Merge Vertices >: N To Center, NE Merge Vertices [], S Target Weld Tool [].
Vertex Normals >: NE Average [], E Vertex Normal Edit Tool, SE Set to Face [], S Toggle Display.
List: Crease Tool [], Connect Components [], Detach Components, Transform Component [], Connect Tool [] | Circularize Vertices [],
Reorder Vertices | Apply Color [] | Polygon Display >.

### 3.4 Shift+RMB, edges (K)

| NW | N | NE |
|---|---|---|
| Paint Select Edges | Merge/Collapse Edges > | Flip/Spin Edge > |
| **W** Multi-Cut [] | | **E** Bevel Edge [] |
| **SW** Delete Edge | **S** Extrude Edge [] | **SE** Soften/Harden Edges > |

Merge/Collapse >: N Merge To Center, NE Merge Border Edges [], E Collapse Edge, S Target Weld Tool [].
Flip/Spin >: N Flip Triangle Edge, E Spin Forward, W Spin Backward.
Soften/Harden >: NE Soften Edge, E Soften/Harden [], SE Harden Edge, S Toggle Soft Edge Display.
List: Crease Tool [], Offset Edge Loop Tool [], Insert Edge Loop Tool [], Slide Edge Tool [], Circularize Components [], Edit Edge
Flow [], Smart Bevel | Add Divisions To Edge [], Bridge [], Fill Hole | Connect Components [], Detach Components, Transform
Component [], Connect Tool [] | Polygon Display >.

### 3.5 Shift+RMB, faces (K)

| NW | N | NE |
|---|---|---|
| Paint Select Faces | Merge Faces To Center | Poke Face [] |
| **W** Multi-Cut [] | | **E** Bevel Face [] |
| **SW** Wedge Face [] | **S** Extrude Face [] | **SE** Face Normals > |

Face Normals >: NE Reverse Propagate, E Reverse Normals [], SE Conform, S Toggle Display.
List: Smart Extrude, Smart Bevel, Smooth Faces [], Assign Invisible Faces [], Add Divisions To Faces [], Circularize Components [],
Connect Components [], Detach Components, Triangulate Faces, Quadrangulate Faces [], Reduce Faces [], Remesh [], Bridge Faces [] |
Mirror [], Extract Faces [], Duplicate Face [], Transform Component [], Connect Tool [], Target Weld Tool [] | Mapping > | Polygon Display >.

**The pattern to learn:** in the vertex, edge and face menus S = extrude, W = Multi-Cut, E = bevel or chamfer, N = merge, SE = normals,
NW = paint select.

### 3.6 RMB on a mesh: component modes (A, I)

Confirmed by [this Autodesk picture](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/images/GUID-411DFA9A-FC6F-4485-8083-5E6A6B831EA6.png).

| NW | N | NE |
|---|---|---|
| empty | Edge | Object Mode |
| **W** Vertex | | **E** UV > |
| **SW** Vertex Face | **S** Face | **SE** Multi |

List: object name..., Select, Select All, Deselect All, Select Hierarchy, Invert Selection | Select Similar [] | Make Live | DG Traversal >,
Inputs >, Outputs >, Paint >, Metadata >, Actions > (template, unparent, bounding box), UV Sets >, Color Sets > | Scene Assembly > |
Material Attributes..., Assign New Material..., Assign Favorite Material >, Assign Existing Material >.

It targets the object **under the pointer**, selected or not [unverified]. RMB on empty space (K): N Complete Tool, S Select All.

### 3.7 Ctrl+RMB: convert selection

Commands: [Convert Selection](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-DCE04BA9-A2CF-44AA-8045-FFF2392B6796.htm).
Positions: K.

| NW | N | NE |
|---|---|---|
| Shrink Selection > | To Edges > | Grow Selection > |
| **W** To Vertices > | | **E** To UVs > |
| **SW** Edge Ring Utilities > | **S** To Faces > | **SE** Edge Loop Utilities > |

Every item is a submenu, and the plain action sits **in the same direction**, so one long flick does it.

| Submenu | Contents |
|---|---|
| N To Edges | N To Edges, NE Edge Perimeter, NW Contiguous Edges, S Contained Edges |
| W To Vertices | W To Vertices, NW Vertex Perimeter |
| S To Faces | S To Faces, SE Face Perimeter, N Contained Faces |
| E To UVs | E To UVs, NE UV Perimeter |
| SE Edge Loop | SE To Edge Loop, NE Loop and Delete, SW Loop and Duplicate |
| SW Edge Ring | SW To Edge Ring, SE Ring and Split, NW Ring and Collapse |
| NE Grow, NW Shrink | NE Grow or NW Shrink, N Along Loop |

List: To Face Path, To UV Shell, To Shell, To Shell Border | Select Border Edge Tool | Selection Boundary | Selection Constraints.

### 3.8 Q / W / E / R held + LMB: tool menus

Also on Ctrl+Shift+RMB while the tool is active. Contents A, positions K.

| | Q Select | W Move | E Rotate | R Scale |
|---|---|---|---|---|
| N | Symmetry > | Symmetry > | Symmetry > | Symmetry > |
| NE | | Component | Component | Component |
| E | Lasso | Snap > | Gimbal | Snap Scale |
| SE | | Keep Spacing | Discrete Rotate | Relative |
| S | Select > | Select > | Select > | Select > |
| SW | | Axis > | Custom > | Axis > |
| W | Paint Select | World | World | World |
| NW | | Object | Object | Object |

Lists: Selection Constraints >, Transform Constraints > (Off, Edge Slide, Surface Slide, Along Normals) | Shift Extrude, Shift
Duplicate (checks) | Preserve UVs, Preserve Children, Tweak Mode, plus per tool: Free Rotate, Rotate or Scale Center >, Prevent
Negative Scale | tool options.

| Submenu | Contents |
|---|---|
| N Symmetry | N on/off, NE Topology, E Object, W World, SW X, S Y, SE Z |
| S Select | N Preselection Highlight, NE Highlight Nearest, E Highlight Backfaces, SE Asset Centric, S Soft Select >, SW Clear Selection, W Camera Based, NW Marquee |
| S Select > S Soft Select | S on/off, N Object, NW Global, W Surface, SW Volume, E Colour Feedback |

### 3.9 Hotbox (hold Space)

Sources: [hotbox](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-06174D85-0B39-4EAD-B814-D1E06C3344AE.htm),
[customising it](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Customizing/files/GUID-F182139D-1E00-44E6-9D79-4AF053860EDA.htm).

Centred on the pointer, shown while Space is down. Rows from the top (I): main menu; panel menu; Recent Commands | Maya | Hotbox
Controls; then one row per menu set. Short diagonal lines mark the borders of the zones. Press any mouse button in a zone to open its ring.
Styles: zones and rows, zones only, centre zone only.

| Dir | Centre (press on "Maya") | North | South | East | West |
|---|---|---|---|---|---|
| | Views | Layouts | Panel type | UI elements | Pick masks |
| N | **Perspective** | Single Perspective | Outliner | Help Line | NURBS |
| NE | New Camera | Hypershade/Render/Persp | Sets | Status Line | Hierarchy |
| E | **Right** | Hypershade/Persp | Graph Editor | Attributes > | Animation |
| SE | Bottom | Hypershade/Outliner/Persp | Dope Sheet | Tool Box | Deformations |
| S | **Front** | Toggle Outliner | Hypergraph | Time Slider | Dynamics |
| SW | Back | Persp/Graph/Outliner | Node Editor | Range Slider | Polygons |
| W | **Top** | Persp/Graph | Hypershade | Shelf | Rendering |
| NW | Left | Persp/Relationship | Render View | Command Line | Object/Components |

All positions K. The one users live on is the centre ring: Space + LMB flick = switch view.

---

## 4. Manipulators

Sources: pictures and text on [Move](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-ABF1A141-7860-4234-889B-00278F20B9A3.htm),
[Rotate](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-169906C5-CBC4-45CD-8DFB-F716D51D6168.htm),
[Scale](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-09D0E733-74DF-44E2-937A-C857001E45B2.htm),
[combined](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-1E70C450-D88F-436D-8B5A-8395FD8B063F.htm),
[Manipulator preferences](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Customizing/files/GUID-8740471F-BD72-4BDC-87B4-4DE870AD51E5.htm).

### Colours

| Part | Value |
|---|---|
| X / Y / Z | Pure red `#FF0000`, green `#00FF00`, blue `#0000FF` (I). Lit cones look slightly darker; K uses `#E60000`, `#00E600`, `#0000FF` |
| Active or hovered handle | Yellow `#FFFF00` (A, I). K draws a kept-active handle paler, `#FDFF88`, and hover pure |
| Plane handles | Colour of the axis they do **not** move: red = YZ, green = XZ, blue = XY. Translucent fill with a solid rim, about `#9C5050`, `#509C50`, `#50509C` over the grey view (I) |
| Centre handle | Yellow when active. Light blue `#64DCFF` while another handle is active (K) |
| Rotate view ring | Light blue (A), about `#61BEDC` (I). Yellow when active |

### Move

- Thin axis lines, 1 px, with solid cones at the ends. Y line about 108 px long at the default size (K).
- Centre: a **hollow square** that always faces the screen, with a dot in it. Free move in the view plane.
- Three plane handles: small squares lying in their plane, about halfway out, clear of the lines.
- Default orientation **World**.

### Rotate

- Three thin rings. Only the **front half** is drawn: an arc from edge to edge of the ball. The back is absent, not dimmed (I, K).
- A faint grey circle outlines the ball.
- One larger view ring, always round on screen, about 1.2 times the axis rings (K).
- Dragging the ball between the rings rotates freely, like a trackball. "Free Rotate", on by default. Off lets clicks pass through to select.
- Feedback while dragging: a filled pie from the start angle to the current one, plus the previous-state marks. The pie is [unverified]; the previous-state marks are A.
- Default orientation **Object**. World: the rings never turn. Gimbal: each ring changes exactly one channel.

### Scale

- Same lines, with solid **cubes** at the ends and a solid cube in the centre. Plane handles as in Move.
- Centre cube = uniform, always in object space. The cube moves out along its line as you drag [unverified].
- The whole axis line can be grabbed, not just the cube.

### Combined (Move/Rotate/Scale) and Universal

- Combined: arrows with cubes just below the cones, plane handles, centre square, one light blue outer ring. The axis rings stay
  hidden until that ring is clicked. This is the fallback of **T** for plain objects.
- Universal (Ctrl+T) is another thing: a bounding box with handles at its corners, curved arrows on its edges, size numbers you can
  type into. Objects only.

### Behaviour

| Topic | Behaviour |
|---|---|
| Size | Constant on screen. `+` / `-`. Global scale 0.1 to 10 |
| Pick range | Handles light up within **8 px** |
| Active handle | One per tool, kept when the selection changes, **reset to the centre handle when the tool changes** (defaults) |
| Position | Objects: pivot of the last selected. Components: centre of the selection |
| Component orientation | Component = average normal frame of the selection |
| Old position | While dragging, marks show where the drag started; gone on release |
| Step snap | J or a tool setting. Relative: from the current value (10 to 25, 40). Absolute: to round values (15, 30, 45) |
| Draw order | On top of the model, never hidden by it (I) |
| Hide while a modifier is held | Optional, per Ctrl, Shift, Ctrl+Shift |

### Pivot editing (D or Insert)

Move and rotate handles combined. Clicking a component snaps the pivot to it; position and orientation snapping are both on by
default. Component pivots reset with the next selection unless pinned (B:GUID-6BCE41D8-07CB-4A99-99CD-1D3986896157).

---

## 5. Four view

Sources: [layout lesson](https://download.autodesk.com/us/Maya/2010help/files/Creating_manipulating_and_viewing_objects_The_Toolbox_Layout_shortcuts.htm),
[view panel](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-455539A6-3506-458C-92DA-14F171C14553.htm),
[cameras](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-F59DA4E4-EA0F-4E1F-ABB0-36D3B981F6C7.htm),
[grid](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-8BA33EDC-70A9-43E5-83CA-9E87225AB7F7.htm),
[toolbar](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-42224988-F140-4BFF-849B-F89CCB554E13.htm).

| View directions: [unverified] | Left | Right |
|---|---|---|
| Top row | **top** (looks down -Y, X right, Z down the screen) | **persp** |
| Bottom row | **front** (looks along -Z, X right, Y up) | **side** (looks from +X along -X, Y up, +Z to the left) |

Persp top right: A. The other three places: K. The engine contract already uses this order.

| Topic | Behaviour |
|---|---|
| Space tap | Acts on the panel **under the pointer**, no click needed. The same tap goes back to four. K treats a press under 400 ms that picked nothing as a tap |
| Each panel keeps | Its camera, shading, show filters, isolate set. Nothing is reset by the toggle |
| Active panel | The last one clicked; thin highlight line around it. Menus act on it. Frame keys act on the active panel, Space on the hovered one |
| Highlight colour | Light blue [unverified] |
| Click on an inactive panel | Activates it. In Maya the first click also selects [unverified]; MMB or RMB activates without changing the selection [unverified] |
| Ortho views | Pan and zoom only, tumbling is locked. Zoom changes the width, not the camera position |
| Label | Camera name, bottom centre: `persp`, `top`, `front`, `side`. With "View Along Axis" the axis is added, as in `persp -Z` |
| View axis | Small XYZ tripod, bottom left, on by default. Origin axis off |
| ViewCube | Top right. Missing in 2018 to 2022, back since |
| Grid | 12 units each way, a line every 5, 5 subdivisions, so 1 unit cells. Numbers hidden. In top, front and side the grid turns to face the view |
| Grid look | Lines dark grey, about `#404040` to `#444444` (I, K). Axes and every fifth line thicker |
| Background | Flat grey `#5C5C5C` (I). Alt+B cycles gradient, black, dark grey, light grey. Gradient runs from about `#6B7B8B` at the top to `#252525` [unverified] |
| New scene persp camera | Position 28, 21, 28 looking at the origin, 35 mm lens [unverified] |

**Toolbar**, in order, with a line between groups: Select Camera, Lock Camera, Camera Attributes, Bookmarks, Image Plane, 2D Pan/Zoom,
Blue Pencil | Grid, Film Gate, Resolution Gate, Gate Mask, Field Chart, Safe Action, Safe Title | Wireframe, Smooth Shade, Default
Material, Wireframe on Shaded, Textured | All Lights, Shadows | Isolate Select | Ambient Occlusion, Motion Blur, Anti-aliasing, Depth
of Field | X-Ray, X-Ray Active Components, X-Ray Joints | Exposure, Gamma, View Transform.

**Panel menus:** View, Shading, Lighting, Show, Renderer, Panels.

---

## 6. Shading options

Sources: [Shading menu](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-C6188583-EA9E-4880-AAE7-8D895FD94DD6.htm),
[Lighting menu](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-1B8B8CF2-66F9-4262-B057-74EF1C08EDDB.htm).

| Option | Kind | Effect |
|---|---|---|
| Wireframe (4) | Mode | Edges only. See-through, so you select through |
| Smooth Shade All (5) | Mode | Materials' colour, no textures, default light |
| Flat Shade All | Mode | One normal per face |
| Bounding Box | Mode | Boxes instead of meshes |
| Smooth / Flat Shade Selected Items | Mode | Only the selection is shaded, the rest is wire |
| Textured (6) | Switch on shaded | Adds textures |
| Use Default Material | Switch on shaded | Plain grey material on everything |
| Wireframe on Shaded | Switch on shaded | Edges drawn over the surface |
| X-Ray | Switch on shaded | Surfaces half transparent |
| X-Ray Active Components | Switch | Selected components drawn over everything. Recommended together with select-through |
| X-Ray Joints | Switch | Joints drawn over everything |
| Backface Culling | Switch on shaded | Back faces become invisible. Off by default |
| Apply Current to All | Command | Copy this panel's shading to the other panels |

| Lighting | Effect |
|---|---|
| Default Lighting | Light from the camera; scene lights ignored. The default |
| All Lights (7) | Scene lights. With no lights in the scene it is black [unverified] |
| Selected Lights / Flat / No Lights | Only selected / even ambient / none |
| Two Sided Lighting | On by default |
| Shadows | Only matters with All Lights |

These are stored **per panel**. A selected object shows its wireframe over the shading even with Wireframe on Shaded off (I).

**Backface culling has two switches:** the panel one above, and a per-mesh one under Display > Polygons with keep wire, keep hard edges and keep
vertices ([Polygons options](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-B7F70ACE-0F3F-483B-83B5-D9711D6CBAAC.htm)).
The per-mesh one also stops hidden faces being selected.

---

## 7. Component display

Source: [Polygon component display](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Modeling/files/GUID-500F5DE2-E5E2-43A9-9072-A128BE0DE6F4.htm).
Hex values: I for the first four rows, K for the rest.

| Item | Colour | Shape |
|---|---|---|
| Selected object, last picked (key object) | `#43FFA3` bright green | 1 px wire over the shading |
| Mesh in component mode, all its edges | `#64DCFF` light blue | 1 px |
| Vertex, unselected | `#C800C8` magenta | 3 px square. Shown only in vertex or multi mode |
| Background | `#5C5C5C` | |
| Other selected objects | `#FFFFFF` white | 1 px wire |
| Vertex, selected | `#FDFF88` pale yellow | Square, 1 px larger |
| Edge, selected | `#E3AC79` light orange | 1 px in K, looks thicker to most users |
| Face, selected | `#E3AC79` light orange | A **dot pattern, 1 pixel in 4**, not a blended fill |
| Unselected object in wireframe | `#000460` dark blue | 1 px |
| Border edge | Same colour | Thicker line |
| UV / selected UV | Purple / bright green | Square, 4 px |
| Highlight before the click | Red [unverified] for vertices and edges, tinted area for faces | Nearest component |
| Face centre | Small dot, only when faces are selected by their centre | |

| Picking | Value |
|---|---|
| Outside the mesh | 4 px |
| Manipulator handle | 8 px, and handles win over components |
| Faces | By whole face or by centre dot, a preference. Whole face is what users expect |
| Priority in multi mode | Nearest to the pointer |

---

## 8. What makes Maya feel fast

| Behaviour | Detail |
|---|---|
| Flick, do not read | Marking menus act on direction alone. The menu is drawn late or not at all for a fast flick |
| Same direction, same kind of action | S extrude, W Multi-Cut, E bevel in all component menus. Ctrl+RMB submenus repeat the direction |
| G | Repeats the last command **with its options** [unverified for options]. Y returns to the last special tool |
| Keys work while held | X, C, V, J, D, B and backtick apply during the hold and go away on release. They also count **during** a drag already started (K) |
| Same key, tap or hold | W tap = tool; W + LMB = menu. Space tap = layout; hold = hotbox. D and backtick tap = stay on |
| MMB anywhere | You aim at the handle once, then drag from any place. No need to hit it again |
| Highlight before the click | Shows what a click will take, with a generous 8 px for handles |
| No menus for common work | Shift+drag = duplicate or extrude. Ctrl+Shift+drag = slide |
| Selection memory | Each component type remembers its selection |
| View undo | `[` and `]` make it safe to fly around |
| F | Frames at once and moves the tumble point, so tumbling is always about what you work on. No animation by default [unverified] |
| Nothing moves by itself | Selecting never turns, frames or re-centres the view |

Documented timings: none by Autodesk. Good starting values, from K: tap under 400 ms for Space, menu drawn after 150 ms, dead zone 12 px,
submenu after 100 ms at rest.

---

## Recommended mapping for Bhippi

This section is advice, not a description of Maya.

### Take as they are

| Group | Keys |
|---|---|
| Tools | Q W E R, T (combined), Y, D and Insert, J, `+` `-`, B, backtick |
| View | F, Shift+F, A, Shift+A, Space tap, `[` `]`, Alt+LMB/MMB/RMB, Alt+B |
| Shading | 4 5 6 7. 1 2 3 only if a smooth preview exists, otherwise leave unbound |
| Components | F8 to F11, F7, Ctrl+F9 to F11, `<` `>` |
| Snap | X, C, V, J while held |
| Edit | G, Ctrl+D, Shift+D, Ctrl+G, P, Shift+P, H, Ctrl+H, Shift+H, Alt+H, Ctrl+1, Ctrl+E, Ctrl+B, Ctrl+Shift+X, Delete |
| Menus | Shift+RMB, RMB on an object, Ctrl+RMB, Q/W/E/R + LMB |

### Differ from Maya on purpose

| Topic | Maya default | Bhippi | Why |
|---|---|---|---|
| Drag an object's body with Move active | Marquee | Select it and move it in the view plane | The owner asks for it. It is Maya's "Click drag select" preference, on. A drag from **empty** space stays a marquee, as does a drag with Q |
| Same, in the model editor | Marquee | Drag on a **selected** component moves it; anywhere else a marquee | Otherwise box selection that starts on the model is impossible. Q always gives a marquee |
| Select-through | Always | Default on, with a visible switch: through, visible only, auto | The owner asks for through |
| Wheel zoom | View centre | Toward the pointer | Contract. Widely expected today |
| Default shading | Default light | Lit | Contract. 7 means "lit" |
| Preview solidity | 5 = no textures | Same | Keep 4 5 6 7 exclusive in the engine; wireframe-over, X-ray and culling stay separate switches |

### Fly camera against the Maya keys

Maya has its own answer to copy: in the [Walk tool](https://help.autodesk.com/cloudhelp/2025/ENU/Maya-Basics/files/GUID-23555122-3408-4371-974C-A2EE438AD50B.htm)
(Alt+X) W A S D move and Q / E go up / down, **only while a mouse button is held**.

Rules, in this order:

1. **No mouse button held: every key is Maya's.** W is always Move, never a camera step.
2. **RMB with Shift, Ctrl, or Ctrl+Shift: marking menu.** Decided at the press; pressing Shift later does not change it.
3. **RMB with Alt: dolly.**
4. **Plain RMB:** on press decide nothing. Then, whichever comes first:
   - W, A, S, D, Q or E goes down: **fly**. Hide the pointer; no menu for this press.
   - the pointer moves more than 5 px or 150 ms pass **over an object**: the component marking menu.
   - the pointer moves more than 5 px over **empty space**: look around (fly without keys).
   - release before any of these: over an object the menu opens and stays, over empty space the small menu (Select All...).
   A fast flick over an object must still choose by direction, also before the menu is drawn.
5. **While flying** Q W E A S D belong to the camera; Shift = faster; the wheel changes speed. All keys return on RMB release, and a key
   still down at that moment must **not** switch the tool: swallow it until it goes up.
6. In **ortho views** plain RMB never flies: marking menu only.
7. Offer Alt+X as a lasting fly mode for people who want RMB free.

If the component menu is already open and the pointer is still in its dead zone, a fly key closes it and starts flying. So "hold RMB, press W"
always works, over an object or not, and only a move of the pointer commits to the menu. Do not give up the Shift and Ctrl menus.

### Other collisions

| Key | Clash | Resolve |
|---|---|---|
| Space | Jump while the game runs | Keys go to the game while it plays and has focus. Maya keys only in the editor |
| Ctrl+X, C, V | Looks like Multi-Cut and snaps | Clipboard wins with Ctrl, as in Maya. X, C, V alone snap |
| Ctrl+B, Ctrl+1, Ctrl+D | App-wide shortcuts | The viewport gets them first while focused |
| Alt+drag | Window move on some Linux desktops | Maya users change the desktop setting. No second mapping |
| F8 to F11 | Media keys on Macs and laptops | RMB menu does the same; show both in tooltips |
| S | Set key in Maya | Leave unbound until animation needs it. Never use it for scale |
| Text fields | Single letters | No viewport key while a text field has focus |

### Checklist for "never turns by itself"

1. Clicks and marquees never touch the camera.
2. Tumble point = last framed point or the last centre of interest, not the new selection.
3. Component mode keeps the camera.
4. Leaving four view keeps each panel's camera.
5. Only these move a camera: Alt drags, wheel, F, A, `[`, `]`, fly, the ViewCube.

## Could not confirm

Autodesk publishes no ring positions besides the RMB component menu. If someone with Maya is at hand, these are worth a minute each: the Shift+RMB rings
for object, vertex, edge, face; Ctrl+RMB; the rotate feedback pie; the preselection colour; the active panel colour; how click-activation treats the selection.
