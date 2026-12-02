import bpy

# Apply push/pull (inflate) brush via sculpt
bpy.ops.object.mode_set(mode='SCULPT')
bpy.ops.sculpt.inflate(
    radius=radius,
    strength=strength
)
bpy.ops.object.mode_set(mode='OBJECT')
