"""Read the exact Bhippi level. Blender 5.x, Cycles CPU only.
blender -b -t 3 -P tools/coast/cycles.py -- ROOT OUT WIDTH HEIGHT SPP
"""
import os, bpy, json, math, sys, time
from pathlib import Path
from mathutils import Matrix, Quaternion

folder,output,w,h,spp=sys.argv[-5:]
root=Path(folder).resolve()
out=Path(output).resolve()
bpy.ops.wm.read_factory_settings(use_empty=True)
scene=bpy.context.scene
scene.render.engine='CYCLES'
scene.cycles.device='CPU'
scene.cycles.samples=int(spp)
scene.cycles.use_adaptive_sampling=False
scene.cycles.max_bounces=int(os.environ.get("BHIPPI_BOUNCES","3"))
scene.cycles.use_denoising=False
if os.environ.get("BHIPPI_EEVEE_SOFTWARE") == "1":
    import gpu
    gpu.init()
    device=gpu.platform.renderer_get()
    print("EEVEE DEVICE",device,flush=True)
    if not any(key in device.lower() for key in ("llvmpipe","lavapipe","swiftshader")):
        raise RuntimeError("A CPU renderer is required")
    scene.render.engine="BLENDER_EEVEE"
    scene.eevee.taa_render_samples=int(spp)
scene.render.threads_mode='FIXED'
scene.render.threads=3
scene.render.resolution_x=int(w)
scene.render.resolution_y=int(h)
scene.render.resolution_percentage=100
scene.render.image_settings.file_format='PNG'
scene.render.image_settings.color_mode='RGB'
scene.render.filepath=str(out)
scene.view_settings.view_transform='AgX'
scene.world=bpy.data.worlds.new("Marine sky")
scene.world.use_nodes=True
tree=scene.world.node_tree
nodes=tree.nodes
link=tree.links.new
def linear(c):
    return [v/12.92 if v<=.04045 else ((v+.055)/1.055)**2.4 for v in c[:3]]+[1.]
def sky(s):
    coord=nodes.new('ShaderNodeTexCoord')
    separate=nodes.new('ShaderNodeSeparateXYZ')
    link(coord.outputs['Normal'],separate.inputs[0])
    remap=nodes.new('ShaderNodeMapRange')
    remap.inputs[1].default_value=-1
    remap.inputs[2].default_value=1
    link(separate.outputs['Z'],remap.inputs[0])
    ramp=nodes.new('ShaderNodeValToRGB')
    ramp.color_ramp.interpolation='EASE'
    ramp.color_ramp.elements[0].color=linear(s['top'])
    ramp.color_ramp.elements[1].color=linear(s['ground'])
    for t,key in [(.273,'top'),(.5,'horizon'),(.727,'ground')]:
        ramp.color_ramp.elements.new(t).color=linear(s[key])
    link(remap.outputs[0],ramp.inputs[0])
    link(ramp.outputs[0],nodes['Background'].inputs[0])
    nodes['Background'].inputs[1].default_value=s['ambient']

M=Matrix.Rotation(math.pi/2,4,'X')
inv=M.inverted()
shapes={}
materials={}
def primitive(key):
    if key not in shapes:
        if key=='cube':bpy.ops.mesh.primitive_cube_add(size=1)
        elif key=='cylinder':bpy.ops.mesh.primitive_cylinder_add(vertices=32,radius=.5,depth=1)
        elif key=='plane':bpy.ops.mesh.primitive_plane_add(size=1)
        elif key=='sphere':bpy.ops.mesh.primitive_uv_sphere_add(segments=32,ring_count=16,radius=.5)
        else:raise ValueError(key)
        ob=bpy.context.object
        shapes[key]=ob.data
        if key=='cylinder':
            for f in ob.data.polygons:f.use_smooth=len(f.vertices)==4
        if key=='sphere':
            for f in ob.data.polygons:f.use_smooth=True
        bpy.data.objects.remove(ob,do_unlink=True)
    return shapes[key]
models={}
def model(rel):
    if rel not in models:
        before=set(bpy.data.objects)
        bpy.ops.import_scene.gltf(filepath=str(root/rel))
        new=set(bpy.data.objects)-before
        obj=next(o for o in new if o.type=='MESH')
        data=obj.data
        data.transform(obj.matrix_world)
        models[rel]=data
        for o in new:bpy.data.objects.remove(o,do_unlink=True)
    return models[rel]
def material(m,data):
    key=json.dumps(m,sort_keys=True)
    if key in materials:return materials[key]
    if 'model' in m:
        mat=data.materials[0].copy()
        nt=mat.node_tree
        bs=next(n for n in nt.nodes if n.type=='BSDF_PRINCIPLED')
        base=bs.inputs['Base Color']
        mul=nt.nodes.new('ShaderNodeMixRGB')
        mul.blend_type='MULTIPLY'
        mul.inputs[0].default_value=1
        mul.inputs[2].default_value=linear(m.get('tint',[1,1,1,1]))
        if base.is_linked:nt.links.new(base.links[0].from_socket,mul.inputs[1])
        else:mul.inputs[1].default_value=base.default_value
        nt.links.new(mul.outputs[0],base)
    else:
        # The engine's defaults for what a scene leaves out.
        s={'color':[.8,.8,.8,1],'metallic':0,'roughness':.6,'emissive':[0,0,0],'transmission':0,'ior':1.5}|m.get('surface',{})
        mat=bpy.data.materials.new('Coast '+str(len(materials)))
        mat.use_nodes=True
        bs=mat.node_tree.nodes.get('Principled BSDF')
        bs.inputs['Base Color'].default_value=linear(s['color'])
        bs.inputs['Roughness'].default_value=s['roughness']
        bs.inputs['Metallic'].default_value=s['metallic']
        bs.inputs['Transmission Weight'].default_value=s['transmission']
        bs.inputs['IOR'].default_value=s['ior']
        # As in the engine, glass does not use its alpha.
        if s['transmission']==0:bs.inputs['Alpha'].default_value=s['color'][3]
        bs.inputs['Emission Color'].default_value=s['emissive']+[1.]
        bs.inputs['Emission Strength'].default_value=1.
    materials[key]=mat
    return mat

entities=json.loads((root/'scenes/main.scene.json').read_text())['entities']
meshes=[e['components']['mesh'] for e in entities if 'mesh' in e['components']]
if any(m.get('surface',{}).get('transmission',0)>0 for m in meshes):
    # Passing glass does not use up the engine's bounces: 12 on top.
    most=scene.cycles.max_bounces
    scene.cycles.diffuse_bounces=scene.cycles.glossy_bounces=most
    scene.cycles.transmission_bounces=12
    scene.cycles.max_bounces=most+12
for entity in entities:
    c=entity['components']
    tr=c['transform']
    x,y,z,wq=tr['rotation']
    matrix=M @ Matrix.LocRotScale(tr['translation'],Quaternion((wq,x,y,z)),tr['scale'])
    if 'camera' in c:
        data=bpy.data.cameras.new('Composition')
        data.sensor_fit='VERTICAL'
        data.lens=data.sensor_height/(2*math.tan(math.radians(c['camera']['fov'])/2))
    elif 'light' in c:
        spot=c['light']['kind']=='spot'
        data=bpy.data.lights.new('Beacon' if spot else 'Sun','SPOT' if spot else 'SUN')
        data.energy=c['light']['intensity']
        data.color=c['light']['color']
        if spot:
            light=c['light']
            data.spot_size=math.radians(2*light['outer_angle'])
            data.spot_blend=1-light['inner_angle']/light['outer_angle']
            data.energy*=4*math.pi
            data.shadow_soft_size=light.get('size',.08)
            length=light['range']
            radius=length*math.tan(data.spot_size/2)
            bpy.ops.mesh.primitive_cone_add(vertices=48,radius1=radius,radius2=.14,depth=length)
            mist=bpy.context.object
            mist.name='Marine mist'
            mist.matrix_world=matrix @ Matrix.Translation((0,0,-length/2))
            fog=bpy.data.materials.new('Salt spray')
            fog.use_nodes=True
            nt=fog.node_tree
            scatter=nt.nodes.new('ShaderNodeVolumeScatter')
            scatter.inputs['Density'].default_value=.09
            output=nt.nodes.get('Material Output')
            nt.links.remove(output.inputs[0].links[0])
            nt.links.new(scatter.outputs[0],output.inputs['Volume'])
            mist.data.materials.append(fog)
        else:data.angle=math.radians(c['light'].get('size',2.))
    elif 'sky' in c:
        sky(c['sky'])
        continue
    else:
        mesh=c['mesh']
        data=model(mesh['model']) if 'model' in mesh else primitive(mesh['primitive'])
        matrix=matrix @ inv
    obj=bpy.data.objects.new(entity['name'],data)
    scene.collection.objects.link(obj)
    obj.matrix_world=matrix
    if 'camera' in c:scene.camera=obj
    if 'mesh' in c:
        mat=material(mesh,data)
        if not data.materials:data.materials.append(mat)
        obj.material_slots[0].link='OBJECT'
        obj.material_slots[0].material=mat
        obj.visible_shadow=mesh.get('cast_shadows',True)
bpy.context.view_layer.update()
if not os.environ.get('BEACON_BENCH'):
    bpy.ops.file.pack_all()
    bpy.ops.wm.save_as_mainfile(filepath=str(out.with_suffix('.blend')),compress=True)
t=time.perf_counter()
bpy.ops.render.render(write_still=True)
print("EEVEE WALL" if scene.render.engine=="BLENDER_EEVEE" else "CYCLES WALL",time.perf_counter()-t,flush=True)
