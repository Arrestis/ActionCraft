import bpy
import math

# Apply smooth brush via sculpt
bpy.ops.object.mode_set(mode='SCULPT')
bpy.ops.sculpt.smooth(
    radius=radius,
    strength=strength
)
bpy.ops.object.mode_set(mode='OBJECT')
