"""Run from repo root with blender -b -t 3 -P docs/cycles_reference.py."""
from pathlib import Path
import sys
out = Path.cwd() / 'target'
out.mkdir(exist_ok=True)
import bpy as b
import math

def configure(resolution):
    b.ops.wm.read_factory_settings(use_empty=True)
    s = b.context.scene
    s.render.engine = 'CYCLES'
    s.cycles.device = 'CPU'
    s.cycles.samples = 256
    s.cycles.use_adaptive_sampling = False
    s.cycles.use_denoising = False
    s.cycles.blur_glossy = 0.0
    s.cycles.caustics_reflective = True
    s.cycles.caustics_refractive = True
    s.cycles.pixel_filter_type = 'BOX'
    s.cycles.max_bounces = 8
    s.cycles.diffuse_bounces = 8
    s.cycles.sample_clamp_indirect = 0
    s.view_settings.view_transform = 'Standard'
    s.render.resolution_x = s.render.resolution_y = resolution
    s.render.resolution_percentage = 100
    return s

s = configure(320)

def obj(p, d, c, kind='Diffuse'):
    x, y, z = p
    if type(d) == tuple:
        b.ops.mesh.primitive_cube_add(size=1, location=(x, -z, y))
        b.context.object.scale = (d[0], d[2], d[1])
    else:
        b.ops.mesh.primitive_uv_sphere_add(segments=32, ring_count=16, radius=d, location=(x, -z, y))
    m = b.data.materials.new('surface')
    m.use_nodes = True
    t = m.node_tree
    n = t.nodes.new('ShaderNode' + ('Emission' if kind == 'Emission' else 'Bsdf' + kind))
    n.inputs['Color'].default_value = (*c, 1)
    if 'Roughness' in n.inputs:
        n.inputs['Roughness'].default_value = 0
    if kind == 'Glass':
        n.inputs['IOR'].default_value = 1.5
    if kind == 'Anisotropic':
        n.distribution = 'GGX'
    t.links.new(n.outputs[0], t.nodes.get('Material Output').inputs[0])
    b.context.object.data.materials.append(m)
w = (0.65,) * 3
for y in [-0.1, 4.1]:
    obj((0, y, 0), (4, 0.2, 4), w)
obj((0, 2, -2.1), (4, 4, 0.2), w)
obj((-2.1, 2, 0), (0.2, 4, 4), (0.65, 0.05, 0.03))
obj((2.1, 2, 0), (0.2, 4, 4), (0.04, 0.42, 0.25))
obj((0, 3.98, 0), (1.4, 0.02, 1.4), (12,) * 3, 'Emission')
obj((-0.85, 0.8, -0.45), 0.8, (0.9,) * 3, 'Anisotropic')
obj((0.82, 0.68, 0.55), 0.68, (1,) * 3, 'Glass')
b.ops.object.camera_add(location=(0, -7, 2), rotation=(math.pi / 2, 0, 0))
s.camera = b.context.object
s.camera.data.lens = 42
s.render.filepath = str(out / 'cycles.png')
if 'water-only' not in sys.argv:
    b.ops.render.render(write_still=True)

# Shared 5 cm grid. Engine Y is up, Blender Z is up.
s = configure(224)
b.ops.object.camera_add(location=(0, 0, 5))
s.camera = b.context.object
s.camera.data.lens = 42
obj((0, -0.1, 0), (8, 0.2, 8), w)
obj((1.2, 4, 0), (1, 0.02, 1), (55,) * 3, 'Emission')
for name, amplitude in [('flat', 0), ('water', 0.045)]:
    obj((0, 0, 0), (1, 1, 1), (1,) * 3, 'Glass')
    o = b.context.object
    o.active_material.node_tree.nodes.get('Glass BSDF').inputs['IOR'].default_value = 1.333
    mesh = o.data
    mesh.clear_geometry()
    vertices = []
    faces = []
    for j in range(161):
        for i in range(161):
            x, z = (i / 20 - 4, j / 20 - 4)
            h = 1 + amplitude * (math.sin(7 * x + 2 * z) + 0.6 * math.cos(9 * z - x) + 0.35 * math.sin(11 * x - 6 * z))
            vertices.append((x, -z, h))
            k = j * 161 + i
            if i and j:
                faces.extend([(k - 162, k - 1, k), (k - 162, k, k - 161)])
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    s.render.filepath = str(out / ('cycles-' + name + '.png'))
    b.ops.render.render(write_still=True)
    b.data.objects.remove(o, do_unlink=True)

