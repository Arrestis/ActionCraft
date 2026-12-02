import bpy
import os

# Ensure we have objects
if len(bpy.data.objects) == 0:
    print('No objects found')
    exit()

# Select the active object
bpy.ops.object.mode_set(mode='OBJECT')
bpy.ops.object.select_all(action='DESELECT')
obj = bpy.data.objects[-1]
obj.select_set(True)
bpy.context.view_layer.objects.active = obj

# Export based on file extension
ext = os.path.splitext(filepath)[-1].lower()
if ext == ".stl":
    bpy.ops.export_mesh.stl(filepath=filepath)
elif ext == ".obj":
    bpy.ops.export_mesh.obj(filepath=filepath)
elif ext == ".blend":
    # Save the .blend file
    bpy.ops.wm.save_as_mainfile(filepath=filepath)
else:
    print('Unsupported export format: {}'.format(ext))
