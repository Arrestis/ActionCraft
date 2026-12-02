import bpy

# Apply crease/sharpen brush via sculpt
bpy.ops.object.mode_set(mode='SCULPT')
bpy.ops.sculpt.crease(
    radius=radius,
    strength=strength
)
bpy.ops.object.mode_set(mode='OBJECT')
