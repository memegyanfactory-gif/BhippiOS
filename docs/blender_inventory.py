"""Run from the repo root with blender -b --factory-startup -P docs/blender_inventory.py.

Inventory public identifiers only. A Blender operator and a Bhippi command need
not map one-to-one. Track workflow evidence separately in the engine plan.
"""
from pathlib import Path
import json
import bpy

operators = {}
for group in sorted(dir(bpy.ops)):
    if group.startswith('_'):
        continue
    namespace = getattr(bpy.ops, group)
    names = []
    for name in sorted(dir(namespace)):
        if name.startswith('_'):
            continue
        op = getattr(namespace, name)
        if hasattr(op, 'get_rna_type'):
            op.get_rna_type()
            names.append(name)
    if names:
        operators[group] = names

editors = bpy.types.Area.bl_rna.properties['type'].enum_items
inventory = {
    'version': bpy.app.version_string,
    'build': bpy.app.build_hash.decode(),
    'editors': sorted(item.identifier for item in editors if item.identifier),
    'data_blocks': sorted(name for name in dir(bpy.types)
                          if isinstance(t := getattr(bpy.types, name), type)
                          and issubclass(t, bpy.types.ID) and t != bpy.types.ID),
    'operators': operators,
}
path = Path(__file__).with_name('blender_inventory.json')
path.write_text(json.dumps(inventory, indent=2) + '\n', encoding='utf-8')
print(len(inventory['editors']), len(inventory['data_blocks']), sum(map(len, operators.values())))
