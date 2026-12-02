import bpy

# Reset to object mode and select the active object
bpy.ops.object.mode_set(mode='OBJECT')
bpy.ops.object.select_all(action='DESELECT')
if len(bpy.data.objects) > 0:
    obj = bpy.data.objects[-1]
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj

# Apply Remesh modifier
mod = obj.modifiers.new(name='Remesh', type='MOD_REMESH')
mod.remesh_type = 'DISSOLVE'
mod.voxel_size = detail

# Fix holes by dissolving to lower
bpy.ops.mesh.dissolve(
    angle_limit=angle
)
