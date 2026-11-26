"""Bhippi's 3D app icon, built and rendered headless in Blender.

    blender -b -P tools/icon/bhippi_icon.py -- <out.png> [variant] [size] [samples]

variant:
  full   the app icon: a glossy dark rounded tile with the Bhippi mark (the
         ringed planet from crates/bhippi-ui/assets/brand/bhippi-mark.svg)
         standing out of it in 3D, a small toxic-green moon on the ring, soft
         studio light and a gentle shadow (default)
  small  the same, simplified for 16-24 px: a bigger planet, a thicker ring,
         no moon, flatter light
  mark   the planet and ring alone on a transparent background (for in-app
         spots where a tile would be too heavy, like the Orchestrator pill)
  folder / chat / grid
         empty-state art in the same studio and materials: no projects yet,
         no chat open, nothing running in Mission Control

Renders with Cycles on the CPU only, few samples plus denoising, and a fixed
thread count: this PC's power supply cannot take a full GPU + CPU load.
The output is a square PNG with a transparent background.
"""

import math
import sys

import bpy
import bmesh
from mathutils import Vector

# --- arguments ---------------------------------------------------------------

argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
OUT = argv[0] if argv else "//bhippi-icon.png"
VARIANT = argv[1] if len(argv) > 1 else "full"
SIZE = int(argv[2]) if len(argv) > 2 else 1024
SAMPLES = min(int(argv[3]) if len(argv) > 3 else 48, 64)
SMALL = VARIANT == "small"
MARK_ONLY = VARIANT == "mark"


def srgb(hex_colour, alpha=1.0):
    """'#rrggbb' to linear RGBA."""
    h = hex_colour.lstrip("#")
    out = []
    for i in (0, 2, 4):
        c = int(h[i : i + 2], 16) / 255.0
        out.append(c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4)
    return (*out, alpha)


# Brand colours (from bhippi-mark.svg) and the app's accent.
MINT = "#8ef0e0"
TEAL = "#2fb3a8"
NAVY = "#1b3f7a"
TOXIC = "#3be47a"

# --- scene -------------------------------------------------------------------

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.engine = "CYCLES"
scene.cycles.device = "CPU"
scene.cycles.samples = SAMPLES
scene.cycles.use_adaptive_sampling = True
scene.cycles.use_denoising = True
try:
    scene.cycles.denoiser = "OPENIMAGEDENOISE"
except TypeError:
    pass
scene.cycles.max_bounces = 6
scene.cycles.glossy_bounces = 3
scene.cycles.transparent_max_bounces = 4
# Gentle on the power supply: a fixed, modest number of threads.
scene.render.threads_mode = "FIXED"
scene.render.threads = 12
scene.render.resolution_x = SIZE
scene.render.resolution_y = SIZE
scene.render.resolution_percentage = 100
scene.render.film_transparent = True
scene.render.image_settings.file_format = "PNG"
scene.render.image_settings.color_mode = "RGBA"
scene.render.image_settings.color_depth = "8"
# Standard keeps the brand colours as they are (AgX washes them out).
scene.view_settings.view_transform = "Standard"
scene.view_settings.look = "None"
scene.view_settings.exposure = 0.0


def new_material(name):
    mat = bpy.data.materials.new(name)
    if bpy.app.version < (5, 0, 0):
        mat.use_nodes = True
    return mat, mat.node_tree.nodes, mat.node_tree.links


def principled(nodes):
    return next(n for n in nodes if n.type == "BSDF_PRINCIPLED")


def set_input(node, names, value):
    for name in names if isinstance(names, (list, tuple)) else [names]:
        if name in node.inputs:
            node.inputs[name].default_value = value
            return


# --- world: a dim studio, slightly lighter above -----------------------------

world = bpy.data.worlds.new("Studio")
scene.world = world
if bpy.app.version < (5, 0, 0):
    world.use_nodes = True
wn, wl = world.node_tree.nodes, world.node_tree.links
bg = next(n for n in wn if n.type == "BACKGROUND")
grad_coord = wn.new("ShaderNodeTexCoord")
sep = wn.new("ShaderNodeSeparateXYZ")
ramp = wn.new("ShaderNodeValToRGB")
ramp.color_ramp.elements[0].position = 0.35
ramp.color_ramp.elements[0].color = srgb("#0b0c0f")
ramp.color_ramp.elements[1].position = 1.0
ramp.color_ramp.elements[1].color = srgb("#5a6070")
wl.new(grad_coord.outputs["Generated"], sep.inputs[0])
wl.new(sep.outputs["Z"], ramp.inputs[0])
# Only reflections see the studio gradient; diffuse light comes from the lamps
# (so the shadow catcher gets no ambient-occlusion halo around the tile).
light_path = wn.new("ShaderNodeLightPath")
world_mix = wn.new("ShaderNodeMix")
world_mix.data_type = "RGBA"
world_mix.inputs[6].default_value = srgb("#101114")
wl.new(light_path.outputs["Is Glossy Ray"], world_mix.inputs["Factor"])
wl.new(ramp.outputs[0], world_mix.inputs[7])
wl.new(world_mix.outputs[2], bg.inputs["Color"])
bg.inputs["Strength"].default_value = 0.12

# --- camera: straight down, orthographic -------------------------------------

cam_data = bpy.data.cameras.new("Camera")
cam_data.type = "ORTHO"
cam_data.ortho_scale = 2.0
cam = bpy.data.objects.new("Camera", cam_data)
scene.collection.objects.link(cam)
cam.location = (0, 0, 10)
cam.rotation_euler = (0, 0, 0)
scene.camera = cam

# --- the tile: a rounded square, softly bevelled -----------------------------

TILE_HALF = 0.78  # the frame is 2.0 wide: the tile fills 78%, room for the shadow
TILE_CORNER = 0.36  # ~22% of the side, like other Windows / macOS app tiles
TILE_DEPTH = 0.16
TILE_TOP = 0.0


def rounded_slab(name, half_w, half_h, depth, corner, top=0.0, edge=0.05):
    """A rounded rectangle `depth` thick, its top face at `top`, softly bevelled."""
    mesh = bpy.data.meshes.new(name)
    bm = bmesh.new()
    pts = ((-half_w, -half_h), (half_w, -half_h), (half_w, half_h), (-half_w, half_h))
    face = bm.faces.new([bm.verts.new((x, y, top)) for x, y in pts])
    bmesh.ops.bevel(
        bm,
        geom=list(face.verts),
        offset=corner,
        offset_type="OFFSET",
        segments=24,
        profile=0.5,
        affect="VERTICES",
    )
    bm.faces.ensure_lookup_table()
    face = bm.faces[0]
    ext = bmesh.ops.extrude_face_region(bm, geom=[face])
    moved = [e for e in ext["geom"] if isinstance(e, bmesh.types.BMVert)]
    bmesh.ops.translate(bm, verts=moved, vec=(0, 0, -depth))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    scene.collection.objects.link(obj)
    bevel = obj.modifiers.new("Soft edge", "BEVEL")
    bevel.width = edge
    bevel.segments = 8
    bevel.limit_method = "ANGLE"
    bevel.angle_limit = math.radians(60)
    for poly in mesh.polygons:
        poly.use_smooth = True
    return obj


def rounded_tile():
    return rounded_slab("Tile", TILE_HALF, TILE_HALF, TILE_DEPTH, TILE_CORNER, TILE_TOP)


def tile_material():
    mat, nodes, links = new_material("Tile")
    bsdf = principled(nodes)
    coord = nodes.new("ShaderNodeTexCoord")
    sep = nodes.new("ShaderNodeSeparateXYZ")
    ramp = nodes.new("ShaderNodeValToRGB")
    # Top of the tile a touch lighter than the bottom: lit from above.
    ramp.color_ramp.elements[0].position = 0.0
    ramp.color_ramp.elements[0].color = srgb("#050608")
    ramp.color_ramp.elements[1].position = 1.0
    ramp.color_ramp.elements[1].color = srgb("#171a20")
    links.new(coord.outputs["Generated"], sep.inputs[0])
    links.new(sep.outputs["Y"], ramp.inputs[0])
    links.new(ramp.outputs[0], bsdf.inputs["Base Color"])
    set_input(bsdf, "Roughness", 0.42)
    set_input(bsdf, ["Coat Weight", "Clearcoat"], 1.0)
    set_input(bsdf, ["Coat Roughness", "Clearcoat Roughness"], 0.06)
    set_input(bsdf, ["Specular IOR Level", "Specular"], 0.5)
    return mat


# --- the mark: the planet and its ring ---------------------------------------

PLANET_R = 0.50 if SMALL else 0.43
if MARK_ONLY:
    PLANET_R = 0.56
RING_R = PLANET_R * 1.62
RING_THICK = 0.075 if SMALL else 0.042
if MARK_ONLY:
    RING_THICK = 0.05
# The ring leans like the SVG's: tipped away at the top, tilted ~9 degrees up
# to the right.
RING_TIP = math.radians(-71)
RING_TILT = math.radians(9)
PLANET_Z = TILE_TOP + RING_R * math.sin(abs(RING_TIP)) + 0.12


def planet():
    bpy.ops.mesh.primitive_uv_sphere_add(
        segments=96, ring_count=48, radius=PLANET_R, location=(0, 0, PLANET_Z)
    )
    obj = bpy.context.active_object
    obj.name = "Planet"
    bpy.ops.object.shade_smooth()

    mat, nodes, links = new_material("Planet")
    bsdf = principled(nodes)
    # Colour by how much a point faces the upper left: mint where the light
    # falls, teal in the middle, navy at the far side, like the SVG's
    # radial gradient (centre at 38% / 32%).
    geo = nodes.new("ShaderNodeNewGeometry")
    dot = nodes.new("ShaderNodeVectorMath")
    dot.operation = "DOT_PRODUCT"
    dot.inputs[1].default_value = Vector((-0.42, 0.52, 0.74)).normalized()
    remap = nodes.new("ShaderNodeMapRange")
    remap.inputs["From Min"].default_value = -0.2
    remap.inputs["From Max"].default_value = 1.0
    ramp = nodes.new("ShaderNodeValToRGB")
    els = ramp.color_ramp.elements
    els[0].position = 0.0
    els[0].color = srgb(NAVY)
    els[1].position = 1.0
    els[1].color = srgb(MINT)
    mid = els.new(0.6)
    mid.color = srgb(TEAL)
    links.new(geo.outputs["Normal"], dot.inputs[0])
    links.new(dot.outputs["Value"], remap.inputs["Value"])
    links.new(remap.outputs["Result"], ramp.inputs[0])
    links.new(ramp.outputs[0], bsdf.inputs["Base Color"])
    # Faint bands, like a gas giant, kept subtle so the small sizes stay clean.
    if not SMALL:
        coord = nodes.new("ShaderNodeTexCoord")
        wave = nodes.new("ShaderNodeTexWave")
        wave.wave_type = "BANDS"
        wave.bands_direction = "Z"
        wave.inputs["Scale"].default_value = 2.2
        wave.inputs["Distortion"].default_value = 3.0
        wave.inputs["Detail"].default_value = 1.5
        mix = nodes.new("ShaderNodeMix")
        mix.data_type = "RGBA"
        mix.blend_type = "OVERLAY"
        mix.inputs["Factor"].default_value = 0.10
        links.new(coord.outputs["Object"], wave.inputs["Vector"])
        links.new(ramp.outputs[0], mix.inputs[6])
        links.new(wave.outputs["Color"], mix.inputs[7])
        links.new(mix.outputs[2], bsdf.inputs["Base Color"])
    set_input(bsdf, "Roughness", 0.4)
    set_input(bsdf, ["Coat Weight", "Clearcoat"], 0.35)
    set_input(bsdf, ["Coat Roughness", "Clearcoat Roughness"], 0.12)
    obj.data.materials.append(mat)
    return obj


def ring():
    bpy.ops.mesh.primitive_torus_add(
        major_radius=RING_R,
        minor_radius=RING_THICK,
        major_segments=192,
        minor_segments=24,
        location=(0, 0, PLANET_Z),
    )
    obj = bpy.context.active_object
    obj.name = "Ring"
    # A flat band rather than a tube: squash across its thickness.
    obj.scale = (1.0, 1.0, 0.55)
    obj.rotation_mode = "XYZ"
    obj.rotation_euler = (RING_TIP, 0, RING_TILT)
    bpy.ops.object.shade_smooth()

    mat, nodes, links = new_material("Ring")
    bsdf = principled(nodes)
    set_input(bsdf, "Base Color", srgb("#f4f7f8"))
    set_input(bsdf, "Roughness", 0.22)
    set_input(bsdf, "Metallic", 0.0)
    set_input(bsdf, ["Coat Weight", "Clearcoat"], 0.6)
    set_input(bsdf, ["Coat Roughness", "Clearcoat Roughness"], 0.05)
    obj.data.materials.append(mat)
    return obj


def moon():
    """A small toxic-green moon riding the ring's front right (the accent)."""
    angle = math.radians(-28)  # on the ring's circle, before tipping
    local = Vector((RING_R * math.cos(angle), RING_R * math.sin(angle), 0))
    ring_obj = bpy.data.objects["Ring"]
    rot = ring_obj.rotation_euler.to_matrix()
    pos = rot @ local + Vector((0, 0, PLANET_Z))
    radius = 0.085
    bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24, radius=radius, location=pos)
    obj = bpy.context.active_object
    obj.name = "Moon"
    bpy.ops.object.shade_smooth()
    mat, nodes, links = new_material("Moon")
    bsdf = principled(nodes)
    set_input(bsdf, "Base Color", srgb(TOXIC))
    set_input(bsdf, "Roughness", 0.25)
    set_input(bsdf, ["Coat Weight", "Clearcoat"], 1.0)
    set_input(bsdf, ["Emission Color", "Emission"], srgb(TOXIC))
    set_input(bsdf, "Emission Strength", 0.9)
    obj.data.materials.append(mat)
    return obj


def shadow_catcher():
    bpy.ops.mesh.primitive_plane_add(size=6, location=(0, 0, TILE_TOP - TILE_DEPTH - 0.001))
    obj = bpy.context.active_object
    obj.name = "Shadow"
    obj.is_shadow_catcher = True
    return obj


# --- lights ------------------------------------------------------------------


def area(name, location, target, size, power, colour="#ffffff", shape="RECTANGLE", size_y=None):
    data = bpy.data.lights.new(name, "AREA")
    data.shape = shape
    data.size = size
    if size_y is not None:
        data.size_y = size_y
    data.energy = power
    data.color = srgb(colour)[:3]
    obj = bpy.data.objects.new(name, data)
    scene.collection.objects.link(obj)
    obj.location = location
    direction = Vector(target) - Vector(location)
    obj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
    return obj


def lights():
    power = 420 if not SMALL else 360
    # Key: a big soft disc almost overhead. It lights and casts the shadows
    # (the mark's shadow stays on the tile, the tile's a soft rim just
    # below it) but shows no reflection.
    key = area("Key", (-0.3, 1.6, 7.0), (0, 0, 0), 2.4, power, shape="DISK")
    key.visible_glossy = False
    # Its reflection comes from the upper left instead: the planet's
    # highlight and the gloss along the tile's top edge.
    spec = area("Spec", (-1.6, 2.8, 6.0), (0, 0, 0), 2.4, power, shape="DISK")
    spec.visible_diffuse = False
    spec.data.use_shadow = False
    # Fill: low and wide from the lower right, cool; no reflections of its own.
    fill = area("Fill", (3.5, -3.0, 3.0), (0, 0, 0.3), 4.0, 28, "#a8f0ff")
    fill.visible_glossy = False
    # Only the key casts a shadow, so the shadow falls softly below the tile
    # instead of ringing it.
    fill.data.use_shadow = False
    # Rim: from behind, picks out the tile's top edge and the ring.
    rim = area("Rim", (0.0, 4.5, 1.2), (0, 0, 0.2), 2.5, 140, "#e8fff4")
    rim.data.use_shadow = False


# --- empty-state art (same studio, same materials) ---------------------------


def glossy(name, colour, roughness=0.3, coat=0.6, emission=0.0):
    mat, nodes, _ = new_material(name)
    bsdf = principled(nodes)
    set_input(bsdf, "Base Color", srgb(colour))
    set_input(bsdf, "Roughness", roughness)
    set_input(bsdf, ["Coat Weight", "Clearcoat"], coat)
    set_input(bsdf, ["Coat Roughness", "Clearcoat Roughness"], 0.08)
    if emission:
        set_input(bsdf, ["Emission Color", "Emission"], srgb(colour))
        set_input(bsdf, "Emission Strength", emission)
    return mat


def lean(objs, x_deg=12, z_deg=0):
    """Tips the objects' tops towards the viewer a little so their depth
    shows from above (and away from the highlight light, which would
    otherwise flood their faces)."""
    pivot = bpy.data.objects.new("Pivot", None)
    scene.collection.objects.link(pivot)
    for obj in objs:
        obj.parent = pivot
    pivot.rotation_euler = (math.radians(x_deg), 0, math.radians(z_deg))
    return pivot


def art_folder():
    """No projects yet: an open folder, a sheet of paper peeking out."""
    back = rounded_slab("Back", 0.80, 0.56, 0.06, 0.10, top=0.0, edge=0.02)
    back.location = (0, 0.04, 0)
    back.data.materials.append(glossy("FolderBack", "#1f6f8a", 0.35, 0.5))
    tab = rounded_slab("Tab", 0.28, 0.12, 0.06, 0.06, top=0.0, edge=0.02)
    tab.location = (-0.48, 0.62, 0)
    tab.data.materials.append(glossy("FolderTab", "#1f6f8a", 0.35, 0.5))
    paper = rounded_slab("Paper", 0.66, 0.46, 0.02, 0.04, top=0.0, edge=0.01)
    paper.location = (0, 0.12, 0.08)
    paper.data.materials.append(glossy("Paper", "#f4f7f8", 0.4, 0.2))
    front = rounded_slab("Front", 0.84, 0.44, 0.06, 0.10, top=0.0, edge=0.025)
    front.location = (0, -0.16, 0.2)
    front.rotation_euler = (math.radians(14), 0, 0)
    front.data.materials.append(glossy("FolderFront", TEAL, 0.3, 0.7))
    lean([back, tab, paper, front], 10)


def art_chat():
    """No chat open: a speech bubble with three typing dots, one green."""
    bubble = rounded_slab("Bubble", 0.82, 0.56, 0.22, 0.30, top=0.0, edge=0.08)
    bubble.data.materials.append(glossy("Bubble", TEAL, 0.32, 0.7))
    # The tail: a cone lying flat, its tip pointing down and to the left.
    bpy.ops.mesh.primitive_cone_add(vertices=48, radius1=0.2, depth=0.36, location=(-0.36, -0.56, -0.1))
    tail = bpy.context.active_object
    tail.scale = (1, 0.5, 1)
    tail.rotation_euler = (math.radians(90), 0, math.radians(-25))
    bpy.ops.object.shade_smooth()
    tail.data.materials.append(glossy("Tail", TEAL, 0.32, 0.7))
    dots = []
    for i, colour in enumerate(["#f4f7f8", "#f4f7f8", TOXIC]):
        bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24, radius=0.1, location=(-0.34 + 0.34 * i, 0, 0.04))
        dot = bpy.context.active_object
        bpy.ops.object.shade_smooth()
        dot.data.materials.append(glossy(f"Dot{i}", colour, 0.25, 0.8, 0.6 if colour == TOXIC else 0.0))
        dots.append(dot)
    lean([bubble, tail, *dots], 12)


def art_grid():
    """Nothing running: Mission Control's four tiles at rest, one mint dot."""
    objs = []
    for ix, (x, y) in enumerate(((-0.42, 0.42), (0.42, 0.42), (-0.42, -0.42), (0.42, -0.42))):
        tile = rounded_slab(f"Cell{ix}", 0.36, 0.36, 0.14, 0.12, top=0.0, edge=0.04)
        tile.location = (x, y, 0)
        tile.data.materials.append(tile_material())
        objs.append(tile)
    bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24, radius=0.11, location=(0.42, 0.42, 0.08))
    dot = bpy.context.active_object
    bpy.ops.object.shade_smooth()
    dot.data.materials.append(glossy("Idle", MINT, 0.25, 0.8, 0.3))
    objs.append(dot)
    lean(objs, 14)


ART = {"folder": art_folder, "chat": art_chat, "grid": art_grid}


# --- build and render --------------------------------------------------------

if VARIANT in ART:
    ART[VARIANT]()
    shadow_catcher()
    bpy.data.objects["Shadow"].location.z = -0.5
else:
    if not MARK_ONLY:
        tile = rounded_tile()
        tile.data.materials.append(tile_material())
        shadow_catcher()
    planet()
    ring()
    if VARIANT == "full":
        moon()
    if MARK_ONLY:
        # The mark alone fills the frame.
        cam_data.ortho_scale = 2 * RING_R * 1.12
lights()

scene.render.filepath = bpy.path.abspath(OUT)
bpy.ops.render.render(write_still=True)
print(f"Rendered {VARIANT} at {SIZE}px with {SAMPLES} samples to {scene.render.filepath}")
