import bpy

# Apply flatten/trim brush via sculpt
bpy.ops.object.mode_set(mode='SCULPT')
bpy.ops.sculpt.trim(
    radius=radius,
    strength=strength
)
bpy.ops.object.mode_set(mode='OBJECT')
