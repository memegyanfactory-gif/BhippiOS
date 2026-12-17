"""Convert the local CC-BY glTF sample from centimetres to metres at a fixed pose."""
import bpy
from pathlib import Path
from mathutils import Matrix
root=Path(__file__).resolve().parents[2]/'target'
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=str(root/'gltf-corpus/Fox.glb'))
bpy.context.scene.frame_set(1)
obj=next(o for o in bpy.context.scene.objects if o.type=='MESH')
dg=bpy.context.evaluated_depsgraph_get()
mesh=bpy.data.meshes.new_from_object(obj.evaluated_get(dg),depsgraph=dg)
mesh.transform(Matrix.Scale(0.01,4) @ obj.matrix_world)
bpy.ops.object.select_all(action='DESELECT')
fixed=bpy.data.objects.new('Fox',mesh)
bpy.context.scene.collection.objects.link(fixed)
fixed.select_set(True)
dest=root/'foxbench/assets/models'
dest.mkdir(parents=True,exist_ok=True)
import shutil
here=Path(__file__).resolve().parent
(dest.parents[1]/'scenes').mkdir(exist_ok=True)
shutil.copyfile(here/'fox.scene.json',dest.parents[1]/'scenes/main.scene.json')
shutil.copyfile(here/'Beacon/game.json',dest.parents[1]/'game.json')
bpy.ops.export_scene.gltf(filepath=str(dest/'fox.glb'),use_selection=True,export_animations=False,export_copyright='CC BY 4.0 PixelMannen, tomkranis, AsoboStudio and scurest. Khronos Fox. Static pose, metres.')
