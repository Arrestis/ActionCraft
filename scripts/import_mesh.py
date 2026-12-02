import bpy
import os

filepath = os.path.abspath(filepath)

# Check file extension
ext = os.path.splitext(filepath)[-1].lower()

# Import based on format
if ext == ".stl":
    bpy.ops.mesh.import_stl(filepath=filepath)
elif ext == ".obj":
    bpy.ops.mesh.import_obj(filepath=filepath)
elif ext == ".blend":
    # Append from .blend file
    directory = os.path.dirname(filepath)
    with bpy.data.libraries.load(filepath, link=True) as (data_from, data_to):
        data_to.meshes = data_from.meshes
        for mesh in data_to.meshes:
            obj = bpy.data.objects.new(mesh.name, mesh)
            bpy.context.collection.objects.link(obj)
else:
    print('Unsupported import format: {}'.format(ext))

# Update viewport and select the imported object
if len(bpy.data.objects) > 0:
    obj = bpy.data.objects[-1]
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.mode_set(mode='OBJECT')
