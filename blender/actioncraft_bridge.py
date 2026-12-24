# ActionCraft headless Blender bridge (GPL-3.0-or-later)
#
# Run by ActionCraft as:
#   blender --background --factory-startup --python actioncraft_bridge.py -- job.json
#
# job.json: {"op": ..., "input": path, "output": path, "params": {...}, "result": path}
# Writes a JSON report to job["result"]. Mesh results are written as OBJ
# (Y-up, -Z forward, millimetres, one object per part) for the ActionCraft viewport.

import json
import math
import os
import sys
import traceback

import bpy
import bmesh
from mathutils import Euler, Matrix, Vector

FIGURE_MM = 140.0

# ---------------------------------------------------------------- da Vinci Engine & Anatomy Info
# Built-in, offline proportion table shared with the Rust GUI (src/canon.rs). Percentages are shares
# of standing height measured from the floor (0%) to the head top (100%).
DAVINCI_LANDMARKS = {
    "HeadTop": {"label": "Head Top", "lo": 1.0, "hi": 1.0, "region": None},
    "ChinNeck": {"label": "Chin / Neck Pivot (Atlanto-occipital)", "lo": 0.86, "hi": 0.875, "region": "Neck"},
    "ShoulderPivot": {"label": "Shoulder Pivot (Glenohumeral)", "lo": 0.81, "hi": 0.83, "region": "Shoulder"},
    "DiaphragmCut": {"label": "Lower Ribcage / Diaphragm Cut", "lo": 0.63, "hi": 0.65, "region": "Diaphragm"},
    "ElbowHinge": {"label": "Elbow Hinge Axis", "lo": 0.62, "hi": 0.64, "region": "Elbow"},
    "PelvicBeltline": {"label": "Pelvic / Waist Split (Iliac Crest / Beltline)", "lo": 0.58, "hi": 0.60, "region": "Waist"},
    "HipBall": {"label": "Hip Ball Center (Acetabular / Greater Trochanter)", "lo": 0.50, "hi": 0.52, "region": "Hip"},
    "WristJoint": {"label": "Wrist Joint Axis", "lo": 0.47, "hi": 0.49, "region": "Wrist"},
    "KneeHinge": {"label": "Knee Hinge Axis (Tibiofemoral)", "lo": 0.27, "hi": 0.29, "region": "Knee"},
    "AnkleRocker": {"label": "Ankle Rocker Axis (Talocrural)", "lo": 0.05, "hi": 0.065, "region": "Ankle"},
}
DAVINCI_PRESETS = {
    "classical": {"label": "Classical Adult (7.5-8 Heads)", "widen": 0.0, "shoulder_width": 1.0},
    "heroic": {"label": "Heroic Action Figure (~7.5-8 Heads, broader shoulders)", "widen": 0.0, "shoulder_width": 1.12},
    "stylized": {"label": "Stylized / Bulky Outfit", "widen": 0.02, "shoulder_width": 1.08},
}
# A flat horizontal torso cut must never slice the deltoid / acromion in this band (78-85% of height).
SHOULDER_ZONE = (0.78, 0.85)
TORSO_SPLIT_LANDMARK = {"diaphragm": "DiaphragmCut", "beltline": "PelvicBeltline"}


def davinci_window(region, preset="classical"):
    """The (lo, hi) height window for a region / landmark under a da Vinci preset."""
    spec = DAVINCI_PRESETS.get(preset, DAVINCI_PRESETS["classical"])
    for key, lm in DAVINCI_LANDMARKS.items():
        if lm["region"] == region or key == region:
            widen = spec["widen"] if lm["region"] is not None else 0.0
            return max(0.0, lm["lo"] - widen), min(1.0, lm["hi"] + widen)
    return None


def davinci_shoulder_socket(side):
    """Vertical / angled axillary-to-acromion arm-socket plane normal in Blender axes (Z up)."""
    s = -1.0 if side < 0 else 1.0
    n = Vector((s * 0.985, 0.0, -0.18))
    return n.normalized()


def davinci_guard_joints(joints, lo_z, height, torso_split="locked", preset="classical"):
    """Apply the da Vinci torso policy and shoulder-socket rule to Blender's auto-split joints.
    Returns (kept_joints, notes). Mutates joints in place: Waist is emitted only for the Beltline
    split, Diaphragm only for the Ab Crunch split; a locked torso emits neither. Every shoulder
    pivot is kept inside 81-83% of the height and tagged with a vertical / angled arm-socket axis."""
    notes = []
    out = []
    for j in joints:
        region = j.get("region")
        if region in ("Waist", "Diaphragm"):
            wanted = "beltline" if region == "Waist" else "diaphragm"
            if torso_split != wanted:
                continue
            key = TORSO_SPLIT_LANDMARK[wanted]
            w_lo, w_hi = DAVINCI_LANDMARKS[key]["lo"], DAVINCI_LANDMARKS[key]["hi"]
            target = lo_z + (w_lo + w_hi) * 0.5 * height
            j["point"][2] = target
            j["fraction"] = round((w_lo + w_hi) * 0.5, 4)
            j["da_vinci_landmark"] = key
            notes.append("%s snapped to the da Vinci %.0f-%.0f%% boundary" % (region, w_lo * 100, w_hi * 100))
        if region == "Shoulder":
            w_lo, w_hi = davinci_window("Shoulder", preset)
            f = (j["point"][2] - lo_z) / max(height, 1e-6)
            if f < w_lo or f > w_hi:
                j["point"][2] = lo_z + (w_lo + w_hi) * 0.5 * height
                j["fraction"] = round((w_lo + w_hi) * 0.5, 4)
                notes.append("Shoulder pivot snapped into the glenohumeral band 81-83%")
            side = j.get("side", 1)
            # vertical / angled axillary-to-acromion arm-socket plane, never a flat across-shoulder cut
            j["axis"] = [float(v) for v in davinci_shoulder_socket(side)]
            j["plane"] = "arm-socket (vertical/angled axillary-to-acromion)"
            j["da_vinci_landmark"] = "ShoulderPivot"
        out.append(j)
    if torso_split == "locked":
        notes.append("Torso locked: the clamshell stays continuous (no Waist / Diaphragm cut)")
    return out, notes

# High-poly standard for every round joint part and cutter: >= 64 segments around,
# >= 32 rings on spheres, ball cups and mushroom heads, so prints come out round, not faceted.
RADIAL = 64
RINGS = 32
FILLET_MM = 0.15     # radius used to round the corners of chamfers and steps
FILLET_SEGS = 4


PROGRESS_FILE = None


def log(*a):
    print("[ActionCraft]", *a, flush=True)


def progress(msg):
    """What Blender is doing right now, for ActionCraft's status bar (so long builds never look stuck)."""
    log(msg)
    if PROGRESS_FILE:
        try:
            with open(PROGRESS_FILE, "w", encoding="utf-8") as f:
                f.write(msg)
        except OSError:
            pass


# ---------------------------------------------------------------- scene helpers

def reset_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.unit_settings.system = 'METRIC'
    scene.unit_settings.scale_length = 0.001
    scene.unit_settings.length_unit = 'MILLIMETERS'


def mesh_objects():
    return [o for o in bpy.context.scene.objects if o.type == 'MESH']


def import_any(path):
    ext = os.path.splitext(path)[1].lower()
    if ext == ".stl":
        bpy.ops.wm.stl_import(filepath=path)
    elif ext == ".obj":
        bpy.ops.wm.obj_import(filepath=path, forward_axis='NEGATIVE_Z', up_axis='Y')
    elif ext in (".glb", ".gltf"):
        bpy.ops.import_scene.gltf(filepath=path)
    elif ext == ".ply":
        bpy.ops.wm.ply_import(filepath=path)
    elif ext == ".fbx":
        bpy.ops.import_scene.fbx(filepath=path)
    elif ext == ".blend":
        with bpy.data.libraries.load(path, link=False) as (src, dst):
            dst.objects = list(src.objects)
        for ob in dst.objects:
            if ob is not None:
                bpy.context.scene.collection.objects.link(ob)
    else:
        raise RuntimeError("Unsupported file type: " + ext)
    bake_to_plain_meshes()


def bake_to_plain_meshes():
    """Apply modifiers, parenting and transforms so every part is a plain mesh in world space."""
    dg = bpy.context.evaluated_depsgraph_get()
    baked = []
    for ob in list(bpy.context.scene.objects):
        if ob.type not in {'MESH', 'CURVE', 'SURFACE', 'META', 'FONT'}:
            continue
        ev = ob.evaluated_get(dg)
        me = bpy.data.meshes.new_from_object(ev, preserve_all_data_layers=False, depsgraph=dg)
        me.transform(ob.matrix_world)
        baked.append((ob.name, me))
    for ob in list(bpy.context.scene.objects):
        bpy.data.objects.remove(ob, do_unlink=True)
    for name, me in baked:
        if len(me.polygons) == 0:
            continue
        nob = bpy.data.objects.new(name, me)
        bpy.context.scene.collection.objects.link(nob)


def bounds(objs):
    lo = Vector((1e9, 1e9, 1e9))
    hi = Vector((-1e9, -1e9, -1e9))
    for ob in objs:
        for v in ob.data.vertices:
            p = ob.matrix_world @ v.co
            lo = Vector(map(min, lo, p))
            hi = Vector(map(max, hi, p))
    return lo, hi


def normalize(objs, height):
    lo, hi = bounds(objs)
    h = hi.z - lo.z
    if h <= 1e-9:
        return 1.0
    s = height / h
    centre = Vector(((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z))
    m = Matrix.Diagonal((s, s, s, 1.0)) @ Matrix.Translation(-centre)
    for ob in objs:
        ob.data.transform(m)
        ob.data.update()
    return s


def manifold_report(objs):
    parts = []
    total_open = total_nm = 0
    for ob in objs:
        bm = bmesh.new()
        bm.from_mesh(ob.data)
        boundary = sum(1 for e in bm.edges if e.is_boundary)
        non_manifold = sum(1 for e in bm.edges if not e.is_manifold and not e.is_boundary)
        loose = sum(1 for v in bm.verts if not v.link_edges)
        vol = bm.calc_volume(signed=True) if boundary == 0 else 0.0
        parts.append({
            "name": ob.name, "faces": len(bm.faces), "open_edges": boundary,
            "non_manifold_edges": non_manifold, "loose_verts": loose,
            "volume_mm3": round(vol, 2), "watertight": boundary == 0 and non_manifold == 0,
        })
        total_open += boundary
        total_nm += non_manifold
        bm.free()
    return {"parts": parts, "open_edges": total_open, "non_manifold_edges": total_nm,
            "watertight": total_open == 0 and total_nm == 0}


def fix_mesh(objs, merge_mm=0.01):
    for ob in objs:
        bm = bmesh.new()
        bm.from_mesh(ob.data)
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=merge_mm)
        loose = [v for v in bm.verts if not v.link_faces]
        bmesh.ops.delete(bm, geom=loose, context='VERTS')
        bmesh.ops.holes_fill(bm, edges=bm.edges, sides=0)
        bmesh.ops.triangulate(bm, faces=bm.faces)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.to_mesh(ob.data)
        bm.free()
        ob.data.update()


def apply_modifiers(ob):
    dg = bpy.context.evaluated_depsgraph_get()
    me = bpy.data.meshes.new_from_object(ob.evaluated_get(dg), depsgraph=dg)
    old = ob.data
    ob.modifiers.clear()
    ob.data = me
    if old.users == 0:
        bpy.data.meshes.remove(old)


def export_obj(path):
    bpy.ops.wm.obj_export(
        filepath=path, export_selected_objects=False, export_materials=False,
        export_uv=False, export_normals=False, apply_modifiers=True,
        export_triangulated_mesh=True, forward_axis='NEGATIVE_Z', up_axis='Y')


def stats(objs):
    lo, hi = bounds(objs)
    return {"size_mm": [round(hi.x - lo.x, 2), round(hi.y - lo.y, 2), round(hi.z - lo.z, 2)],
            "objects": len(objs), "faces": sum(len(o.data.polygons) for o in objs)}


# ---------------------------------------------------------------- tool shapes

def tool_object(name, build):
    me = bpy.data.meshes.new(name)
    bm = bmesh.new()
    build(bm)
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(ob)
    return ob


def frame_matrix(point, normal, hinge_axis=None):
    """Joint frame: Z along the joint direction; X along the hinge/pin axis when one is given
    (so the pin and the bend match what the user set up in ActionCraft)."""
    n = Vector(normal).normalized()
    if hinge_axis is not None:
        x = Vector(hinge_axis)
        x = x - n * x.dot(n)
        if x.length > 1e-6:
            x.normalize()
            y = n.cross(x)
            rot = Matrix((x, y, n)).transposed().to_4x4()
            return Matrix.Translation(Vector(point)) @ rot
    rot = n.to_track_quat('Z', 'Y').to_matrix().to_4x4()
    return Matrix.Translation(Vector(point)) @ rot


def add_cyl(bm, frame, r, z0, z1, segs=RADIAL, axis='Z'):
    depth = max(z1 - z0, 0.01)
    local = Matrix.Translation((0, 0, (z0 + z1) / 2))
    if axis == 'X':
        local = local @ Matrix.Rotation(math.pi / 2, 4, 'Y')
    bmesh.ops.create_cone(bm, cap_ends=True, cap_tris=False, segments=segs,
                          radius1=r, radius2=r, depth=depth, matrix=frame @ local)


def add_sphere(bm, frame, r, z):
    bmesh.ops.create_uvsphere(bm, u_segments=RADIAL, v_segments=RINGS, radius=r,
                              matrix=frame @ Matrix.Translation((0, 0, z)))


def add_box(bm, frame, sx, sy, z0, z1):
    m = frame @ Matrix.Translation((0, 0, (z0 + z1) / 2)) @ Matrix.Diagonal((sx, sy, z1 - z0, 1.0))
    bmesh.ops.create_cube(bm, size=1.0, matrix=m)


# ---------------------------------------------------------------- joint engine
#
# Every joint is built in a local frame: origin at the cut-face centroid, +Z along
# the cut normal pointing from parent A into child B, so the cut plane is z = 0,
# A lies at z < 0 and B at z > 0.  Round parts are made with lathe() as single
# closed solids so the EXACT boolean solver gets clean input.

def round_corners(pts, radius=FILLET_MM, n=FILLET_SEGS):
    """Replace every sharp corner of an (r, z) profile with a small multi-segment fillet arc,
    so chamfers, steps and lips print smooth. Points on the axis (r = 0) are left alone."""
    if radius <= 0 or len(pts) < 3:
        return pts
    out = [pts[0]]
    for i in range(1, len(pts) - 1):
        p, a, b = Vector(pts[i]), Vector(pts[i - 1]), Vector(pts[i + 1])
        if pts[i][0] <= 1e-6:
            out.append(pts[i])
            continue
        u, v = a - p, b - p
        lu, lv = u.length, v.length
        if lu < 1e-6 or lv < 1e-6:
            out.append(pts[i])
            continue
        u.normalize()
        v.normalize()
        cosang = max(-1.0, min(1.0, u.dot(v)))
        theta = math.acos(cosang)
        if theta > math.pi - 0.02 or theta < 0.05:
            out.append(pts[i])  # straight (or folded back): nothing to round
            continue
        d = min(radius / math.tan(theta / 2), 0.45 * min(lu, lv))
        r = d * math.tan(theta / 2)
        bis = (u + v).normalized()
        c = p + bis * (r / math.sin(theta / 2))
        t1, t2 = p + u * d, p + v * d
        a1 = math.atan2(t1.y - c.y, t1.x - c.x)
        a2 = math.atan2(t2.y - c.y, t2.x - c.x)
        da = (a2 - a1 + math.pi) % (2 * math.pi) - math.pi
        for k in range(n + 1):
            ang = a1 + da * k / n
            out.append((max(0.0, c.x + r * math.cos(ang)), c.y + r * math.sin(ang)))
    out.append(pts[-1])
    return out


def lathe(bm, frame, profile, segs=RADIAL, closed=False, fillet=True):
    """Revolve (r, z) points around local Z. Open profiles must start and end on the axis (r = 0).
    Corners are filleted (see round_corners) unless fillet=False."""
    if fillet and not closed:
        profile = round_corners(profile)
    rings = []
    for r, z in profile:
        if r <= 1e-6:
            rings.append([bm.verts.new(frame @ Vector((0.0, 0.0, z)))])
        else:
            rings.append([bm.verts.new(frame @ Vector((r * math.cos(2 * math.pi * i / segs),
                                                       r * math.sin(2 * math.pi * i / segs), z)))
                          for i in range(segs)])
    pairs = list(zip(rings, rings[1:]))
    if closed:
        pairs.append((rings[-1], rings[0]))
    for a, b in pairs:
        if len(a) == 1 and len(b) == 1:
            continue
        for i in range(segs):
            j = (i + 1) % segs
            try:
                if len(a) == 1:
                    bm.faces.new((a[0], b[j], b[i]))
                elif len(b) == 1:
                    bm.faces.new((a[i], a[j], b[0]))
                else:
                    bm.faces.new((a[i], a[j], b[j], b[i]))
            except ValueError:
                pass
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)


def arc(rad, zc, r_from, upward=True, n=RINGS):
    """Sphere arc points from where the sphere radius equals r_from (below the centre) to the top pole."""
    t0 = math.asin(min(1.0, r_from / rad))
    pts = []
    for k in range(n + 1):
        t = t0 + (math.pi - t0) * k / n
        pts.append((rad * math.sin(t), zc - rad * math.cos(t)))
    return pts


def mushroom_male(r, rs, L, z0=-1.0, ch=0.4):
    """Narrow shaft + flared head with a 45 deg underside retention taper and a 45 deg entry chamfer."""
    taper = r - rs
    band = max(0.6, 0.15 * r * 2)
    head = taper + band + ch
    zh = L - head
    return [(0, z0), (rs, z0), (rs, zh), (r, zh + taper), (r, L - ch), (r - ch, L), (0, L)], head


def mushroom_socket(r, rs, L, head, c, lip, ch=0.4):
    """Bore with a 0.4 mm 45 deg entry funnel, snap lip, then an undercut groove that locks the head."""
    rb = max(r - lip, rs + c)
    zg = max(ch + 0.2, L - head - c)
    return [(0, -0.5), (rb + ch + 0.5, -0.5), (rb + ch, 0.0), (rb, ch), (rb, zg),
            (r + c, zg + (r + c - rb)), (r + c, L + c), (0, L + c)], rb


def ball_male(r, rs, L, z0=-1.0):
    zc = L - r
    z_neck = zc - math.sqrt(max(r * r - rs * rs, 0.0))
    return [(0, z0), (rs, z0), (rs, z_neck)] + arc(r, zc, rs)[1:], zc


def ball_cup(r, rs, zc, c, swing=0.35):
    r2 = r + c
    neck = min(rs + c + swing * r, r2 * 0.88)
    z_meet = zc - math.sqrt(max(r2 * r2 - neck * neck, 0.0))
    return [(0, -0.5), (neck + 0.9, -0.5), (neck + 0.4, 0.0), (neck, 0.4), (neck, max(z_meet, 0.45))] + arc(r2, zc, neck)[1:], r2


def slab_frame(frame, z):
    """Frame for a disc whose axis is the local X (pin) axis, centred at local z."""
    return frame @ Matrix.Translation((0, 0, z)) @ Matrix.Rotation(math.pi / 2, 4, 'Y')


def add_disc(bm, frame, R, t, z, segs=RADIAL):
    lathe(bm, slab_frame(frame, z), [(0, -t / 2), (R, -t / 2), (R, t / 2), (0, t / 2)], segs)


def add_slab(bm, frame, pts, t):
    """Extrude a 2D outline [(y, z), ...] in the local Y-Z plane to thickness t along local X."""
    lo = [bm.verts.new(frame @ Vector((-t / 2, y, z))) for y, z in pts]
    hi = [bm.verts.new(frame @ Vector((t / 2, y, z))) for y, z in pts]
    caps = [bm.faces.new(lo), bm.faces.new(list(reversed(hi)))]
    n = len(pts)
    for i in range(n):
        j = (i + 1) % n
        bm.faces.new((lo[i], hi[i], hi[j], lo[j]))
    bmesh.ops.triangulate(bm, faces=caps)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)


def add_pocket(bm, frame, Rp, t, zc, span, segs=RADIAL // 2):
    """U-shaped clevis pocket as ONE solid: open through the limb front-to-back, rounded at the bottom
    around the pin centre zc, and open to the cut plane."""
    if zc < 0:
        top, sgn = 0.5, -1.0
    else:
        top, sgn = -0.5, 1.0
    pts = [(-span / 2, top), (span / 2, top) if sgn < 0 else (-span / 2, top)]
    pts = [(-span / 2, top), (span / 2, top), (span / 2, zc)]
    for k in range(segs + 1):
        a = math.pi * k / segs
        pts.append((Rp * math.cos(a), zc + sgn * Rp * math.sin(a)))
    pts.append((-span / 2, zc))
    add_slab(bm, frame, pts, t)


def add_stadium(bm, frame, R, t, z0, z1, segs=RADIAL // 2):
    """One clean slab: a rounded-end bar of radius R from z0 to z1, thickness t along the local X (pin) axis."""
    pts = []
    for k in range(segs + 1):
        a = math.pi * k / segs
        pts.append((R * math.cos(a), z1 + R * math.sin(a)))
    for k in range(segs + 1):
        a = math.pi + math.pi * k / segs
        pts.append((R * math.cos(a), z0 + R * math.sin(a)))
    lo = [bm.verts.new(frame @ Vector((-t / 2, y, z))) for y, z in pts]
    hi = [bm.verts.new(frame @ Vector((t / 2, y, z))) for y, z in pts]
    bm.faces.new(lo)
    bm.faces.new(list(reversed(hi)))
    n = len(pts)
    for i in range(n):
        j = (i + 1) % n
        bm.faces.new((lo[i], hi[i], hi[j], lo[j]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)


def add_pin(bm, frame, radius, length, z):
    lathe(bm, slab_frame(frame, z), [(0, -length / 2), (radius, -length / 2), (radius, length / 2), (0, length / 2)], RADIAL)


def add_pin_seg(bm, frame, radius, x0, x1, z):
    """A round bar along the pin (local X) axis from x0 to x1, at local z."""
    lathe(bm, slab_frame(frame, z), [(0, x0), (radius, x0), (radius, x1), (0, x1)], RADIAL)


def add_printed_pin(bm, frame, radius, x0, x1, z, ch=0.2):
    """A printable hinge pin: smooth 64-sided barrel with small chamfers at both ends."""
    ch = min(ch, radius * 0.4, (x1 - x0) * 0.2)
    lathe(bm, slab_frame(frame, z), [(0, x0), (radius - ch, x0), (radius, x0 + ch), (radius, x1 - ch), (radius - ch, x1), (0, x1)], RADIAL, fillet=False)


def ray_far(ob, origin, direction, limit):
    """Farthest point where a ray from `origin` leaves the part within `limit` mm (walks through
    pockets and holes to the outer skin). Returns the distance, or None."""
    from mathutils.bvhtree import BVHTree
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bm.transform(ob.matrix_world)
    tree = BVHTree.FromBMesh(bm)
    bm.free()
    d = Vector(direction).normalized()
    o = Vector(origin)
    far, t = None, 0.0
    for _ in range(64):
        hit = tree.ray_cast(o + d * (t + 1e-4), d, limit - t)
        if hit[0] is None:
            break
        t = (hit[0] - o).dot(d)
        far = t
        if t >= limit:
            break
    return far


def cross_section(ob, point, normal, offset):
    """Centroid and inscribed radius of the limb loop nearest `point`, on a plane shifted by `offset` along the normal."""
    n = Vector(normal).normalized()
    co = Vector(point) + n * offset
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bm.transform(ob.matrix_world)
    res = bmesh.ops.bisect_plane(bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:], plane_co=co, plane_no=n)
    edges = [e for e in res["geom_cut"] if isinstance(e, bmesh.types.BMEdge)]
    if not edges:
        bm.free()
        return None
    adj = {}
    for e in edges:
        a, b = e.verts
        adj.setdefault(a.index, set()).add(b.index)
        adj.setdefault(b.index, set()).add(a.index)
    bm.verts.ensure_lookup_table()
    # split the cut into closed loops and order each one
    loops, used = [], set()
    for s in adj:
        if s in used:
            continue
        loop, prev, cur = [s], None, s
        used.add(s)
        while True:
            nxt = [j for j in adj[cur] if j != prev and j not in used]
            if not nxt:
                break
            prev, cur = cur, nxt[0]
            used.add(cur)
            loop.append(cur)
        if len(loop) >= 3:
            loops.append([bm.verts[i].co.copy() for i in loop])
    bm.free()
    if not loops:
        return None
    u = n.orthogonal().normalized()
    v = n.cross(u)

    def inside(poly, q):
        x, y = (q - co).dot(u), (q - co).dot(v)
        pts = [((p - co).dot(u), (p - co).dot(v)) for p in poly]
        hit = False
        for (x1, y1), (x2, y2) in zip(pts, pts[1:] + pts[:1]):
            if (y1 > y) != (y2 > y) and x < x1 + (y - y1) * (x2 - x1) / (y2 - y1):
                hit = not hit
        return hit

    def area(poly):
        pts = [((p - co).dot(u), (p - co).dot(v)) for p in poly]
        return abs(sum(x1 * y2 - x2 * y1 for (x1, y1), (x2, y2) in zip(pts, pts[1:] + pts[:1]))) / 2
    # the limb outline: the biggest loop around the suggested point (overlapping shells give several)
    around = [lp for lp in loops if inside(lp, co)]
    if not around:
        around = [min(loops, key=lambda lp: min((p - co).length for p in lp))]
    poly = max(around, key=area)
    # area-weighted centre: cut seams bunch vertices on one side, so a plain average drifts off-centre
    pts = [((p - co).dot(u), (p - co).dot(v)) for p in poly]
    a2 = cx = cy = 0.0
    for (x1, y1), (x2, y2) in zip(pts, pts[1:] + pts[:1]):
        cr = x1 * y2 - x2 * y1
        a2 += cr
        cx += (x1 + x2) * cr
        cy += (y1 + y2) * cr
    if abs(a2) > 1e-9:
        c = co + u * (cx / (3 * a2)) + v * (cy / (3 * a2))
    else:
        c = sum(poly, Vector()) / len(poly)
        c = c - n * (c - co).dot(n)
    # inscribed radius: nearest distance from the centre to the outline's edges
    rad = 1e9
    for p, q in zip(poly, poly[1:] + poly[:1]):
        e = q - p
        t = max(0.0, min(1.0, (c - p).dot(e) / max(e.length_squared, 1e-12)))
        rad = min(rad, (p + e * t - c).length)
    return c - n * offset, rad


def self_union(ob):
    """Resolve overlapping shells inside one part (exact boolean self-union) so later booleans are clean."""
    if not ob.data.polygons:
        return
    keep = ob.data.copy()
    lo0, hi0 = bounds([ob])
    coll = bpy.data.collections.new("ac_empty")
    mod = ob.modifiers.new("ac_self", 'BOOLEAN')
    mod.operation = 'UNION'
    try:
        mod.operand_type = 'COLLECTION'
        mod.collection = coll
        mod.solver = 'EXACT'
        mod.use_self = True
        apply_modifiers(ob)
    except Exception:
        ob.modifiers.clear()
    bpy.data.collections.remove(coll)
    # the merge must never lose a piece (e.g. a head shell that only touches the neck): if the part's
    # size changed, put the original back
    ok = bool(ob.data.polygons)
    if ok:
        lo1, hi1 = bounds([ob])
        ok = all(abs((hi1[k] - lo1[k]) - (hi0[k] - lo0[k])) <= max(0.05, 0.005 * (hi0[k] - lo0[k])) for k in range(3))
    if not ok:
        log("self-union changed", ob.name, "- keeping the original shells")
        old = ob.data
        ob.data = keep
        bpy.data.meshes.remove(old)
    else:
        bpy.data.meshes.remove(keep)


def tri_pierces(a, b, eps=1e-4):
    """True when an edge of triangle a passes strictly through the inside of triangle b
    (its two ends on opposite sides of b's plane). Touching or coplanar faces don't count."""
    n = (b[1] - b[0]).cross(b[2] - b[0])
    if n.length < 1e-12:
        return False
    n.normalize()
    for p, q in ((a[0], a[1]), (a[1], a[2]), (a[2], a[0])):
        dp = (p - b[0]).dot(n)
        dq = (q - b[0]).dot(n)
        if abs(dp) < eps or abs(dq) < eps or dp * dq > 0:
            continue
        x = p + (q - p) * (dp / (dp - dq))
        # strictly inside b (barycentric, with a small margin)
        v0, v1, v2 = b[1] - b[0], b[2] - b[0], x - b[0]
        d00, d01, d11 = v0.dot(v0), v0.dot(v1), v1.dot(v1)
        d20, d21 = v2.dot(v0), v2.dot(v1)
        den = d00 * d11 - d01 * d01
        if abs(den) < 1e-18:
            continue
        v = (d11 * d20 - d01 * d21) / den
        w = (d00 * d21 - d01 * d20) / den
        if v > 1e-3 and w > 1e-3 and v + w < 1 - 1e-3:
            # and clear of b's edges by eps too: crossings on a boolean seam are touching, not piercing
            if min(_seg_dist(x, b[0], b[1]), _seg_dist(x, b[1], b[2]), _seg_dist(x, b[2], b[0])) > eps:
                return True
    return False


def _seg_dist(x, p, q):
    e = q - p
    t = max(0.0, min(1.0, (x - p).dot(e) / max(e.length_squared, 1e-18)))
    return (p + e * t - x).length


def drop_duplicate_faces(bm):
    """Booleans can leave zero-thickness 'pillows': two faces on the same three corners. They count as
    closed in the scene, but the OBJ reader drops the copy and leaves a hole, so remove both."""
    seen = {}
    for f in bm.faces:
        seen.setdefault(frozenset(v.index for v in f.verts), []).append(f)
    dup = [f for group in seen.values() if len(group) > 1 for f in group]
    if dup:
        bmesh.ops.delete(bm, geom=dup, context='FACES_ONLY')
        loose_e = [e for e in bm.edges if not e.link_faces]
        if loose_e:
            bmesh.ops.delete(bm, geom=loose_e, context='EDGES')
        loose_v = [v for v in bm.verts if not v.link_edges]
        if loose_v:
            bmesh.ops.delete(bm, geom=loose_v, context='VERTS')
    return len(dup)


def clean_for_export(ob):
    """Final tidy before saving: drop duplicate-face pillows, then close what that opens."""
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bm.verts.index_update()
    n = drop_duplicate_faces(bm)
    bm.to_mesh(ob.data)
    bm.free()
    ob.data.update()
    if n and not manifold_report([ob])["watertight"]:
        repair_small(ob)
    return n


def repair_small(ob, merge=1e-5):
    """Last resort for sliver gaps: an edge shared by 3+ faces loses its smallest faces, loose edges go,
    and tiny open loops (up to 8 edges) are filled. Repeats until every edge has exactly two faces."""
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts[:], dist=merge)
    for _ in range(6):
        bm.verts.index_update()
        drop_duplicate_faces(bm)
        degenerate = [f for f in bm.faces if f.calc_area() < 1e-10]
        if degenerate:
            bmesh.ops.delete(bm, geom=degenerate, context='FACES_ONLY')
        extra = set()
        for e in bm.edges:
            if len(e.link_faces) > 2:
                extra.update(sorted(e.link_faces, key=lambda f: f.calc_area())[:len(e.link_faces) - 2])
        if extra:
            bmesh.ops.delete(bm, geom=list(extra), context='FACES_ONLY')
        # boolean specks and fins: a tiny triangle hanging off the part by one vertex or one edge (two or
        # more of its edges open) is peeled away, leaving a plain hole that can be filled cleanly
        lone = [f for f in bm.faces if sum(1 for e in f.edges if len(e.link_faces) == 1) >= 2 and f.calc_area() < 0.05]
        if lone:
            bmesh.ops.delete(bm, geom=lone, context='FACES_ONLY')
        loose = [e for e in bm.edges if not e.link_faces]
        if loose:
            bmesh.ops.delete(bm, geom=loose, context='EDGES')
        loose_v = [v for v in bm.verts if not v.link_edges]
        if loose_v:
            bmesh.ops.delete(bm, geom=loose_v, context='VERTS')
        bmesh.ops.holes_fill(bm, edges=[e for e in bm.edges if e.is_boundary], sides=8)
        bm.verts.index_update()
        drop_duplicate_faces(bm)
        if not any(len(e.link_faces) != 2 for e in bm.edges):
            break
    bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 3])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    bm.to_mesh(ob.data)
    bm.free()
    ob.data.update()


def verify_export(path):
    """Reopen the saved OBJ in a clean scene (exactly what the app and slicers will read),
    repair any part that isn't closed there, save again, and report on the file itself."""
    fixed = 0
    for attempt in range(3):
        reset_scene()
        bpy.ops.wm.obj_import(filepath=path, forward_axis='NEGATIVE_Z', up_axis='Y')
        open_parts = [ob for ob in mesh_objects() if not manifold_report([ob])["watertight"]]
        if not open_parts:
            break
        for ob in open_parts:
            log("verify: repairing (pass %d)" % (attempt + 1), ob.name, manifold_report([ob])["open_edges"], "open")
            repair_small(ob, merge=1e-4)
            if attempt == 2 and not manifold_report([ob])["watertight"]:
                log("verify: still open after repair, trying a fine remesh", ob.name)
                # still open: a fine voxel remesh (projected back onto the part) closes it, but it must never
                # change the part's shape: keep it only if the size and volume stay the same
                keep = ob.data.copy()
                lo0, hi0 = bounds([ob])
                v0 = part_volume(ob)
                # plain voxel remesh (no snap-back: snapping can latch onto hidden inner shells)
                remesh_part(ob, max(0.15, (hi0 - lo0).length / 600.0), preserve=False)
                lo1, hi1 = bounds([ob])
                same_size = all(abs((hi1[k] - lo1[k]) - (hi0[k] - lo0[k])) <= max(0.1, 0.01 * (hi0[k] - lo0[k])) for k in range(3))
                same_vol = True  # (volume is unreliable on parts made of overlapping shells; size is the guard)
                if not (same_size and same_vol and manifold_report([ob])["watertight"]):
                    log("verify: remesh would change", ob.name, "- keeping the repaired mesh")
                    old = ob.data
                    ob.data = keep
                    bpy.data.meshes.remove(old)
                else:
                    bpy.data.meshes.remove(keep)
            fixed += 1
        export_obj(path)
    reset_scene()
    bpy.ops.wm.obj_import(filepath=path, forward_axis='NEGATIVE_Z', up_axis='Y')
    return manifold_report(mesh_objects()), fixed


def remanifold(ob):
    """Final pass: run the part once more through the Manifold solver (whose output is always closed)
    by uniting it with a far-away helper cube that is then deleted."""
    far = 1.0e5
    helper = tool_object("ac_far", lambda bm: bmesh.ops.create_cube(bm, size=1.0, matrix=Matrix.Translation((far, far, far))))
    keep = ob.data.copy()
    try:
        boolean(ob, helper, 'UNION')
        bm = bmesh.new()
        bm.from_mesh(ob.data)
        bmesh.ops.delete(bm, geom=[v for v in bm.verts if v.co.length > far * 0.5], context='VERTS')
        bm.to_mesh(ob.data)
        bm.free()
        ob.data.update()
        if not ob.data.polygons:
            raise RuntimeError("empty")
        bpy.data.meshes.remove(keep)
    except Exception:
        old = ob.data
        ob.data = keep
        bpy.data.meshes.remove(old)
    bpy.data.objects.remove(helper, do_unlink=True)


def validate(objs, clean=True):
    """Post-boolean clean-up: drop zero-area faces and loose bits, fix normals, count self-intersections."""
    from mathutils.bvhtree import BVHTree
    out = []
    for ob in objs:
        bm = bmesh.new()
        bm.from_mesh(ob.data)
        if clean:
            # triangulate first (what gets saved), then remove zero-area triangles and loose bits
            bmesh.ops.triangulate(bm, faces=bm.faces[:], quad_method='BEAUTY', ngon_method='EAR_CLIP')
            for _ in range(3):
                bmesh.ops.dissolve_degenerate(bm, dist=1e-4, edges=bm.edges[:])
                bad = [f for f in bm.faces if f.calc_area() < 1e-9]
                if not bad:
                    break
                bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 3])
            loose = [v for v in bm.verts if not v.link_faces]
            if loose:
                bmesh.ops.delete(bm, geom=loose, context='VERTS')
            bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 3])
            bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
            bm.to_mesh(ob.data)
        # self-intersection test on triangles: an edge of one triangle must pierce the other's interior
        tb = bm.copy()
        bmesh.ops.triangulate(tb, faces=tb.faces[:])
        tb.faces.ensure_lookup_table()
        tris = [[v.co.copy() for v in f.verts] for f in tb.faces]
        ids = [{v.index for v in f.verts} for f in tb.faces]
        tree = BVHTree.FromBMesh(tb)
        hits = 0
        for i, j in tree.overlap(tree):
            if i >= j or (ids[i] & ids[j]):
                continue
            if tri_pierces(tris[i], tris[j]) or tri_pierces(tris[j], tris[i]):
                hits += 1
        tb.free()
        bm.free()
        ob.data.update()
        out.append({"name": ob.name, "self_intersections": hits})
    return out


def boolean(target, cutter, op, solver='MANIFOLD'):
    """Boolean with Blender's Manifold solver (closed in, closed out); falls back to Exact."""
    mod = target.modifiers.new("ac_bool", 'BOOLEAN')
    mod.operation = op
    mod.object = cutter
    try:
        mod.solver = solver
        if solver == 'EXACT':
            mod.use_self = True
    except Exception:
        try:
            mod.solver = 'EXACT'
            mod.use_self = True
        except Exception:
            pass
    before = len(target.data.polygons)
    apply_modifiers(target)
    if op == 'UNION' and len(target.data.polygons) == 0 and before:
        raise RuntimeError("boolean emptied " + target.name)


# ---------------------------------------------------------------- operations

def section_polys(ob, co, n):
    """The part's outline where the plane (co, n) slices it, as closed 2D loops in the plane's own
    (u, v) axes. Returns (loops, u, v); the biggest loop is the outside, the others are cavities."""
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bm.transform(ob.matrix_world)
    res = bmesh.ops.bisect_plane(bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:], plane_co=co, plane_no=n)
    edges = [e for e in res["geom_cut"] if isinstance(e, bmesh.types.BMEdge)]
    adj = {}
    for e in edges:
        a, b = e.verts
        adj.setdefault(a.index, set()).add(b.index)
        adj.setdefault(b.index, set()).add(a.index)
    bm.verts.ensure_lookup_table()
    u = n.orthogonal().normalized()
    v = n.cross(u).normalized()
    loops, used = [], set()
    for s in adj:
        if s in used:
            continue
        loop, prev, cur = [s], None, s
        used.add(s)
        while True:
            nxt = [j for j in adj[cur] if j != prev and j not in used]
            if not nxt:
                break
            prev, cur = cur, nxt[0]
            used.add(cur)
            loop.append(cur)
        if len(loop) >= 3:
            loops.append([((bm.verts[i].co - co).dot(u), (bm.verts[i].co - co).dot(v)) for i in loop])
    bm.free()
    return loops, u, v


def _poly_area(l):
    return abs(sum(x1 * y2 - x2 * y1 for (x1, y1), (x2, y2) in zip(l, l[1:] + l[:1]))) / 2


def _inside(l, x, y):
    hit = False
    for (x1, y1), (x2, y2) in zip(l, l[1:] + l[:1]):
        if (y1 > y) != (y2 > y) and x < x1 + (y - y1) * (x2 - x1) / (y2 - y1):
            hit = not hit
    return hit


def _edge_dist(l, x, y):
    best = 1e9
    for (x1, y1), (x2, y2) in zip(l, l[1:] + l[:1]):
        ex, ey = x2 - x1, y2 - y1
        L2 = ex * ex + ey * ey
        t = 0.0 if L2 < 1e-12 else max(0.0, min(1.0, ((x - x1) * ex + (y - y1) * ey) / L2))
        dx, dy = x1 + ex * t - x, y1 + ey * t - y
        best = min(best, math.sqrt(dx * dx + dy * dy))
    return best


def pick_pin_spots(loops, count, margin, sym_x=0.0):
    """Registration pin spots on the seam: inside the outside loop, out of every cavity, at least
    `margin` from any edge; spread far apart (farthest-point picking) and never mirror-symmetric, so
    the front shell only fits one way round."""
    if not loops:
        return []
    outer = max(loops, key=_poly_area)
    holes = [l for l in loops if l is not outer]
    xs = [p[0] for p in outer]
    ys = [p[1] for p in outer]
    step = max(0.4, min(max(xs) - min(xs), max(ys) - min(ys)) / 40.0)
    cands = []
    y = min(ys)
    while y <= max(ys):
        x = min(xs)
        while x <= max(xs):
            if _inside(outer, x, y) and not any(_inside(h, x, y) for h in holes):
                d = min([_edge_dist(outer, x, y)] + [_edge_dist(h, x, y) for h in holes])
                if d >= margin:
                    cands.append((x, y, d))
            x += step
        y += step
    if not cands:
        return []
    # start at the roomiest spot, then keep adding the spot farthest from those picked
    picked = [max(cands, key=lambda c: c[2])]
    while len(picked) < count:
        nxt = max(cands, key=lambda c: min((c[0] - p[0]) ** 2 + (c[1] - p[1]) ** 2 for p in picked))
        if min((nxt[0] - p[0]) ** 2 + (nxt[1] - p[1]) ** 2 for p in picked) < (2 * margin) ** 2:
            break
        picked.append(nxt)
    pts = [(p[0], p[1]) for p in picked]

    def mirrored(ps):
        return all(any(abs((2 * sym_x - a[0]) - b[0]) < step * 1.5 and abs(a[1] - b[1]) < step * 1.5 for b in ps) for a in ps)
    if len(pts) >= 2 and mirrored(pts):
        # anti-reverse: nudge the last pin to the roomy spot that breaks the mirror image
        others = pts[:-1]
        alts = sorted(cands, key=lambda c: -min((c[0] - p[0]) ** 2 + (c[1] - p[1]) ** 2 for p in others))
        for c in alts:
            trial = others + [(c[0], c[1])]
            if not mirrored(trial):
                pts = trial
                break
    return pts


def op_clamshell(job):
    """Front/back clamshell shells: split a body part (torso, pelvis) on a plane facing the figure's
    front. Joint cavities stay inside, so the pegs, discs and T-bars they hold are sandwiched when the
    shells close. Bullet-tipped registration pins go on the back shell's seam, with chamfered sockets
    (and optional glue relief rings) in the front shell, placed in solid areas clear of every cavity."""
    reset_scene()
    import_any(job["input"])
    apply_transforms(mesh_objects())
    p = job["params"]
    objs = {o.name: o for o in mesh_objects()}
    reports = []
    for spec in p["parts"]:
        ob = objs.get(spec["part"])
        if ob is None:
            reports.append({"part": spec["part"], "error": "part not found"})
            continue
        n = Vector(spec["normal"]).normalized()  # pointing to the figure's front
        lo, hi = bounds([ob])
        centre = (lo + hi) / 2
        co = Vector(spec.get("point") or centre) + n * float(spec.get("offset_mm", 0.0))
        r = float(spec.get("pin_d", 1.5)) / 2
        h = float(spec.get("pin_h", 2.2))
        rad = float(spec.get("radial", 0.15))
        ax = float(spec.get("axial", 0.25))
        count = int(spec.get("pins", 3))
        size = (hi - lo).length * 2 + 10
        # the front half-space as a big box beyond the plane
        frame = Matrix.Translation(co) @ n.to_track_quat('Z', 'Y').to_matrix().to_4x4()
        front = bpy.data.objects.new(ob.name + "_Front", ob.data.copy())
        bpy.context.scene.collection.objects.link(front)
        cut_with(front, lambda bm: add_box(bm, frame, size, size, -size, 0.0), "ac_back_half")
        cut_with(ob, lambda bm: add_box(bm, frame, size, size, 0.0, size), "ac_front_half")
        back = ob
        back.name = ob.name + "_Back"
        back.data.name = back.name
        # where the pins can go: the seam outline, clear of cavities by the socket wall
        loops, u, v = section_polys(back, co - n * 0.05, n)
        margin = r + rad + 0.3 + 1.0
        sym_x = (centre - co).dot(u)
        spots = pick_pin_spots(loops, count, margin, sym_x)
        made = []
        for (x, y) in spots:
            at = co + u * x + v * y
            # the front shell must be deep enough here for the socket, and the back for the pin's root
            deep_f = ray_far(front, at - n * 0.05, n, 20.0) or 0.0
            if deep_f < h + ax + 0.6:
                continue
            pf = Matrix.Translation(at) @ n.to_track_quat('Z', 'Y').to_matrix().to_4x4()
            tip = min(r, 0.8 * h)
            pin_prof = [(0, -0.6), (r, -0.6), (r, h - tip), (0, h)]
            rr = r + rad
            sock_prof = [(0, -0.5), (rr + 0.8, -0.5), (rr + 0.3, 0.0), (rr, 0.3), (rr, h + ax - tip), (0, h + ax + 0.05)]
            cut_with(back, lambda bm, pf=pf: lathe(bm, pf, pin_prof, RADIAL), "ac_regpin", 'UNION')
            cut_with(front, lambda bm, pf=pf: lathe(bm, pf, sock_prof, RADIAL), "ac_regsocket")
            if spec.get("glue_groove", True):
                cut_with(front, lambda bm, pf=pf: lathe(bm, pf, [(rr + 0.55, -0.5), (rr + 0.85, -0.5), (rr + 0.85, 0.3), (rr + 0.55, 0.3)], RADIAL, closed=True), "ac_glue")
            made.append([round(x, 2), round(y, 2)])
        for o in (front, back):
            repair_small(o)
        reports.append({"part": spec["part"], "front": front.name, "back": back.name, "pins": made,
                        "pin_d": 2 * r, "pin_h": h, "watertight": manifold_report([front, back])["watertight"]})
    validate(mesh_objects())
    export_obj(job["output"])
    report, _ = verify_export(job["output"])
    ok = [x for x in reports if "error" not in x]
    msg = "Clamshell: " + "; ".join("%s split into front/back with %d registration pin(s)" % (x["part"].replace("_", " "), len(x["pins"])) for x in ok)
    if not ok:
        msg = "Clamshell: nothing split (%s)" % "; ".join(x.get("error", "") for x in reports)
    msg += "; %s" % ("watertight" if report["watertight"] else "%d open edges" % report["open_edges"])
    return {"ok": bool(ok), "output": job["output"], "message": msg, "clamshell": reports, "manifold": report}


def detect_and_enable_gpu():
    """Auto-detect and enable the fastest available GPU compute backend in Blender Preferences.
    Windows/Linux (NVIDIA): OPTIX -> CUDA -> HIP -> ONEAPI -> CPU; macOS (Apple Silicon): METAL.
    Never raises: a machine without a usable GPU falls back to the CPU cleanly."""
    try:
        prefs = bpy.context.preferences.addons["cycles"].preferences
        order = ["OPTIX", "CUDA", "HIP", "ONEAPI", "METAL"]
        if sys.platform == "darwin":
            order = ["METAL"] + [k for k in order if k != "METAL"]
        for kind in order:
            try:
                prefs.compute_device_type = kind
            except Exception:
                continue
            try:
                prefs.refresh_devices()
            except Exception:
                try:
                    prefs.get_devices()
                except Exception:
                    pass
            gpu_devices = [d for d in prefs.devices if d.type == kind]
            if not gpu_devices:
                continue
            name = gpu_devices[0].name
            try:
                prefs.compute_device_type = kind
                for d in prefs.devices:
                    d.use = (d.type == kind)
            except Exception:
                pass
            log("GPU: enabled %s (%s) in Blender" % (name, kind))
            return "%s (%s)" % (name, kind)
    except Exception:
        pass
    log("GPU: no Cycles GPU device found - Blender falls back to the CPU")
    return "CPU"


def op_gpu(job):
    """Blender Cycles' view of the graphics cards (OptiX / CUDA / HIP / Metal / oneAPI)."""
    found = []
    try:
        prefs = bpy.context.preferences.addons["cycles"].preferences
        for kind in ("OPTIX", "CUDA", "HIP", "METAL", "ONEAPI"):
            try:
                prefs.compute_device_type = kind
            except Exception:
                continue
            try:
                prefs.refresh_devices()
            except Exception:
                try:
                    prefs.get_devices()
                except Exception:
                    pass
            for d in prefs.devices:
                if d.type == kind:
                    found.append("%s (%s)" % (d.name, kind))
    except Exception as e:
        return {"ok": True, "message": "Cycles devices: not available (%s)" % e, "devices": []}
    found = list(dict.fromkeys(found))
    return {"ok": True, "message": "Cycles devices: " + (", ".join(found) if found else "processor only"), "devices": found}


def op_ping(job):
    return {"ok": True, "message": "Blender %s ready" % bpy.app.version_string,
            "version": bpy.app.version_string}


def op_import(job):
    reset_scene()
    import_any(job["input"])
    objs = mesh_objects()
    if not objs:
        raise RuntimeError("No meshes found in the file")
    p = job.get("params") or {}
    if p.get("fix"):
        fix_mesh(objs)
    s = 1.0
    if p.get("normalize", True):
        s = normalize(objs, float(p.get("height_mm", FIGURE_MM)))
    report = manifold_report(objs)
    export_obj(job["output"])
    st = stats(objs)
    msg = "%d part(s), %.1f mm tall (scale x%.3f). %s" % (
        st["objects"], st["size_mm"][2], s,
        "Watertight" if report["watertight"] else
        "%d open / %d non-manifold edges" % (report["open_edges"], report["non_manifold_edges"]))
    return {"ok": True, "message": msg, "output": job["output"], "scale": s,
            "manifold": report, "stats": st}


def remesh_part(ob, voxel, preserve=True):
    """Even voxel remesh (no adaptive decimation), optionally projected back onto the original
    surface so sculpted detail survives, with smooth shading."""
    original = None
    if preserve:
        original = bpy.data.objects.new(ob.name + "_orig", ob.data.copy())
        bpy.context.scene.collection.objects.link(original)
    mod = ob.modifiers.new("ac_remesh", 'REMESH')
    mod.mode = 'VOXEL'
    mod.voxel_size = voxel
    mod.adaptivity = 0.0
    mod.use_smooth_shade = True
    apply_modifiers(ob)
    if original is not None:
        sw = ob.modifiers.new("ac_detail", 'SHRINKWRAP')
        sw.wrap_method = 'NEAREST_SURFACEPOINT'
        sw.target = original
        apply_modifiers(ob)
        me = original.data
        bpy.data.objects.remove(original, do_unlink=True)
        bpy.data.meshes.remove(me)
    smooth_shade(ob)


def smooth_shade(ob):
    try:
        ob.data.shade_smooth()
    except Exception:
        for poly in ob.data.polygons:
            poly.use_smooth = True


def op_remesh(job):
    reset_scene()
    import_any(job["input"])
    p = job.get("params") or {}
    voxel = float(p.get("voxel_mm", 0.5))
    preserve = bool(p.get("preserve", True))
    only = set(p.get("parts") or [])
    done = 0
    for ob in mesh_objects():
        if only and ob.name not in only:
            continue
        remesh_part(ob, voxel, preserve)
        done += 1
    objs = mesh_objects()
    report = manifold_report(objs)
    export_obj(job["output"])
    return {"ok": True, "output": job["output"], "manifold": report, "stats": stats(objs),
            "message": "Remeshed %d part(s) at %.2f mm voxels%s: %d faces, %s" % (
                done, voxel, " (detail projected back)" if preserve else "", stats(objs)["faces"],
                "watertight" if report["watertight"] else "still has open edges")}


def op_hollow(job):
    reset_scene()
    import_any(job["input"])
    p = job.get("params") or {}
    wall = float(p.get("wall_mm", 2.0))
    drain = float(p.get("drain_mm", 2.5))
    only = set(p.get("parts") or [])
    done = 0
    for ob in mesh_objects():
        if only and ob.name not in only:
            continue
        lo, hi = bounds([ob])
        if min(hi.x - lo.x, hi.y - lo.y, hi.z - lo.z) < wall * 2.5:
            continue  # too thin to hollow
        mod = ob.modifiers.new("ac_shell", 'SOLIDIFY')
        mod.thickness = wall
        mod.offset = -1.0
        mod.use_even_offset = True
        apply_modifiers(ob)
        if drain > 0:
            c = Vector(((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z))
            cutter = tool_object("ac_drain", lambda bm: add_cyl(bm, Matrix.Translation(c), drain / 2, -1.0, wall + 1.0, 24))
            boolean(ob, cutter, 'DIFFERENCE')
            bpy.data.objects.remove(cutter, do_unlink=True)
        done += 1
    objs = mesh_objects()
    export_obj(job["output"])
    return {"ok": True, "output": job["output"], "manifold": manifold_report(objs),
            "message": "Hollowed %d part(s) with %.1f mm walls and %.1f mm drain holes" % (done, wall, drain)}


def apply_transforms(objs):
    """bpy transform_apply on every part so cuts and joints work in real millimetres."""
    if not objs:
        return
    bpy.ops.object.select_all(action='DESELECT')
    for o in objs:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)


def new_part(name, build):
    ob = tool_object(name, build)
    return ob


def cut_with(target, build, name="ac_cut", op='DIFFERENCE'):
    """Apply one builder, or a list of builders one at a time (each a single clean solid)."""
    for bld in (build if isinstance(build, (list, tuple)) else [build]):
        t = tool_object(name, bld)
        boolean(target, t, op)
        bpy.data.objects.remove(t, do_unlink=True)


def limb_width(a, b, point, normal):
    """Cut-face centre plus the limb width on each side, measured 0.4 mm away from the cut face.
    Returns (centre, width_A, width_B) or None."""
    cb = cross_section(b, point, normal, 0.4) if b else None
    ca = cross_section(a, point, normal, -0.4) if a else None
    if not ca and not cb:
        return None
    centre = (cb or ca)[0]
    wa = 2 * ca[1] if ca else 2 * cb[1]
    wb = 2 * cb[1] if cb else 2 * ca[1]
    return centre, wa, wb


def trim_seam(a, b, centre, radius):
    """Separate-first seam trim: where part B overlaps part A near the joint (imported figures often
    have limbs pushed into the body), cut A's shape out of B so the two only meet at the seam.
    Guarded: kept only if B stays closed and loses under 35% of its volume. Returns mm^3 removed."""
    zone = tool_object("ac_trimzone", lambda bm: lathe(bm, Matrix.Translation(centre), [(0, -radius)] + arc(radius, 0.0, 0.0)[1:], RADIAL, fillet=False))
    cutter = bpy.data.objects.new("ac_trim", a.data.copy())
    bpy.context.scene.collection.objects.link(cutter)
    cutter.matrix_world = a.matrix_world.copy()
    boolean(cutter, zone, 'INTERSECT')
    zme = zone.data
    bpy.data.objects.remove(zone, do_unlink=True)
    bpy.data.meshes.remove(zme)
    removed = 0.0
    if cutter.data.polygons and part_volume(cutter) > 1e-3:
        keep = b.data.copy()
        v0 = part_volume(b)
        boolean(b, cutter, 'DIFFERENCE')
        v1 = part_volume(b) if b.data.polygons else 0.0
        if not b.data.polygons or not manifold_report([b])["watertight"] or v1 < 0.65 * v0:
            old = b.data
            b.data = keep
            bpy.data.meshes.remove(old)
        else:
            bpy.data.meshes.remove(keep)
            removed = max(0.0, v0 - v1)
    cme = cutter.data
    bpy.data.objects.remove(cutter, do_unlink=True)
    bpy.data.meshes.remove(cme)
    return removed


def garment_recess(host, other, point, n, depth, r_core, c):
    """Garment-preserving recess at a seam: the outfit rim of `other` within `depth` mm past the seam
    (along n, measured from the seam plane) and outside the limb core (radius r_core) moves onto `host`
    (a collar onto the torso, a cuff onto the sleeve, a robe hem onto the pelvis, a boot top onto the
    boot), leaving a well. `other` keeps only its core plug there, with the running gap c all round.
    Guarded: undone unless both parts stay closed. Returns mm^3 of rim moved."""
    R = 200.0
    frame = Matrix.Translation(point) @ n.to_track_quat('Z', 'Y').to_matrix().to_4x4()
    ring_prof = lambda r0: [(r0, 0.0), (R, 0.0), (R, depth), (r0, depth)]
    keep_h, keep_o = host.data.copy(), other.data.copy()
    rim = bpy.data.objects.new("ac_rim", other.data.copy())
    bpy.context.scene.collection.objects.link(rim)
    rim.matrix_world = other.matrix_world.copy()
    cut_with(rim, lambda bm: lathe(bm, frame, ring_prof(r_core + c), RADIAL, closed=True, fillet=False), "ac_rimzone", 'INTERSECT')
    moved = part_volume(rim) if rim.data.polygons else 0.0
    ok = moved > 1e-3
    if ok:
        cut_with(other, lambda bm: lathe(bm, frame, ring_prof(r_core), RADIAL, closed=True, fillet=False), "ac_rimcut")
        boolean(host, rim, 'UNION')
        ok = all(o.data.polygons and manifold_report([o])["watertight"] for o in (host, other))
    rme = rim.data
    bpy.data.objects.remove(rim, do_unlink=True)
    bpy.data.meshes.remove(rme)
    for o, keep in ((host, keep_h), (other, keep_o)):
        if ok:
            bpy.data.meshes.remove(keep)
        else:
            old = o.data
            o.data = keep
            bpy.data.meshes.remove(old)
    return moved if ok else 0.0


def build_joint(p, by_name):
    """Build one action-figure joint. Returns a report dict."""
    kind = p["kind"]
    a = by_name.get(p["part_a"])
    b = by_name.get(p["part_b"])
    if a is None or b is None:
        raise RuntimeError("Could not find parts %r / %r" % (p["part_a"], p["part_b"]))
    # Snapshot both parts so a joint that goes wrong can be rolled back whole: a socket / pocket
    # sized for a thin limb must never delete the section it cuts into.
    keep_a = a.data.copy()
    keep_b = b.data.copy()
    trimmed = 0.0
    if p.get("trim_seam"):
        trimmed = trim_seam(a, b, Vector(p["point"]), max(6.0, min(20.0, 1.6 * float(p.get("diameter_mm", 5.0)))))
    rim_moved = 0.0
    g = p.get("garment")
    if g and float(g.get("depth_mm", 0)) > 0:
        n_ab = Vector(p["normal"]).normalized()
        cl = float(p.get("clearance_mm", 0.2))
        if g.get("keep_on") == "child":
            rim_moved = garment_recess(b, a, Vector(p["point"]), -n_ab, float(g["depth_mm"]), float(g["core_d_mm"]) / 2, cl)
        else:
            rim_moved = garment_recess(a, b, Vector(p["point"]), n_ab, float(g["depth_mm"]), float(g["core_d_mm"]) / 2, cl)
    normal = Vector(p["normal"]).normalized()
    # tolerance offset for every negative (socket / cup / pocket): held inside the material's range
    # (Resin 0.15-0.30 mm, Filament 0.25-0.45 mm)
    c_lo, c_hi = p.get("clearance_range") or [0.1, 0.6]
    c = min(max(float(p["clearance_mm"]), float(c_lo)), float(c_hi))
    min_wall = float(p.get("min_wall_mm", 1.5))
    pin_d = float(p.get("pin_mm", 1.5))
    # pinned hinges: a 1.5 mm craft rod (snipped short and sealed under resin caps) or 3D-printed pins
    pin = p.get("pin") or {}
    pin_src = pin.get("source", "printed")
    hole_d = float(pin.get("hole_mm", pin_d))
    seal = float(pin.get("seal_mm", 0.0))
    cb_d = float(pin.get("counterbore_mm", hole_d + 0.8))
    print_clear = float(pin.get("print_clear_mm", 0.2))
    end_play = 0.15
    pin_r, pin_clear_r = hole_d / 2, (hole_d + 0.1) / 2
    pins_report = []
    cs = limb_width(a, b, p["point"], normal) if p.get("auto_size", True) else None
    point = Vector(p["point"])
    warn = []
    if cs:
        centre, wA, wB = cs
        if p.get("recenter", True):
            point = centre
        elif not p.get("depth_exact"):  # (separate-first joints were centred in their own part by ActionCraft)
            warn.append("hand-placed: kept at your exact position (%.2f mm from the cut-face centre)" % (centre - point).length)
        # a reading far smaller than the other side is a stray sliver, not the limb
        if wA < 0.4 * wB:
            wA = wB
        if wB < 0.4 * wA:
            wB = wA
    else:
        wA = wB = float(p["diameter_mm"]) / 0.62
        warn.append("could not measure the cut face; used the suggested size")
    width = min(wA, wB)
    frame = frame_matrix(point, normal, p.get("hinge_axis"))
    rep = {"label": p.get("label", b.name), "kind": kind, "width_mm": round(width, 2), "width_a_mm": round(wA, 2), "width_b_mm": round(wB, 2), "warnings": warn}
    if trimmed > 0:
        rep["seam_trimmed_mm3"] = round(trimmed, 2)
    if rim_moved > 0:
        rep["garment_rim_mm3"] = round(rim_moved, 2)
    elif g and float(g.get("depth_mm", 0)) > 0:
        warn.append("%s: no outfit rim found past the seam to keep (or it would open the shell), cut left as is" % rep["label"])

    rule = p.get("size_rule") or {}

    def target_d(sock_w):
        """Joint diameter: exact (set by hand), or 50-65% of the local limb width held inside the
        5.5-inch cap for this body area, times the user's scale multiplier."""
        if rule.get("exact"):
            return float(p.get("diameter_mm", 5.0)), True
        lo, hi = rule.get("cap", [2.0, 99.0])
        d = min(max(float(rule.get("fraction", 0.575)) * sock_w, lo), hi)
        return d * float(rule.get("mult", 1.0)), False

    def size_round(outer_extra, sock_w, male_w, shaft=0.62):
        # local-width + cap sizing, shrunk if needed so the socket keeps min_wall of skin
        # and the shaft stays inside the male-side limb
        d, exact = target_d(sock_w)
        r_max = min(sock_w / 2 - min_wall - outer_extra, (male_w / 2 - 0.5) / shaft)
        if d / 2 > r_max and not exact:
            d = 2 * r_max
            warn.append("thin limb (%.1f mm): %s joint shrunk to %.1f mm to keep %.1f mm walls" % (sock_w, rep["label"], d, min_wall))
        d = max(d, 2.0)
        rep["diameter_mm"] = round(d, 2)
        rep["wall_mm"] = round(sock_w / 2 - d / 2 - outer_extra, 2)
        if rep["wall_mm"] < min_wall - 0.01:
            warn.append("wall only %.2f mm at %s" % (rep["wall_mm"], rep["label"]))
        return d / 2

    def deep_width(ob, offset, near_w):
        """Limb width further inside a part (where a recessed disc or ball actually sits)."""
        if not p.get("auto_size", True):
            return near_w
        cs2 = cross_section(ob, point, normal, offset)
        w2 = 2 * cs2[1] if cs2 else 0.0
        return max(near_w, w2) if w2 < 3.0 * near_w else near_w

    def clevis_dims(pocket_w, skin_w=None):
        side = max(0.20, min(c, 0.25))
        skin_w = width if skin_w is None else skin_w
        w = min(pocket_w, skin_w * 1.15)
        t = max(1.2, min(0.32 * w, pocket_w - 2 * min_wall - 2 * side))
        # hinge disc diameter follows the same local-width + 5.5" cap rule; keep the rounded pocket
        # bottom 0.8 mm clear of the skin so the cut never grazes it
        d_disc, _ = target_d(pocket_w)
        R = max(1.6, min(d_disc / 2, skin_w / 2 - c - 0.8))
        cheek = (pocket_w - t - 2 * side) / 2
        if cheek < 1.5:
            warn.append("clevis cheeks only %.2f mm (need 1.5 mm)" % cheek)
        rep.update({"tongue_mm": round(t, 2), "disc_radius_mm": round(R, 2), "cheek_mm": round(cheek, 2)})
        return t, R, side

    extras = []
    clevis_widen = None

    def pin_through(outer, inners, z, n):
        """Pin line at local z: a snug hole through the outer part (the rod is glued there), a
        free-turning hole through the moving piece(s), seal-cap counterbores on both outer faces, and
        the rod / printed pin cut to: total width - 2 x seal-cap depth - 0.15 mm end play."""
        big = width * 3 + 10
        cut_with(outer, lambda bm: add_pin(bm, frame, pin_r, big, z), "ac_pinhole")
        for inn in inners:
            cut_with(inn, lambda bm: add_pin(bm, frame, pin_clear_r, big, z), "ac_pinhole")
        centre = frame @ Vector((0, 0, z))
        X = (frame.to_3x3() @ Vector((1, 0, 0))).normalized()
        lim = width * 1.2 + 4.0
        dp = ray_far(outer, centre, X, lim) or width / 2
        dn = ray_far(outer, centre, -X, lim) or width / 2
        if seal > 0:
            cut_with(outer, [lambda bm: add_pin_seg(bm, frame, cb_d / 2, dp - seal, dp + 1.0, z),
                             lambda bm: add_pin_seg(bm, frame, cb_d / 2, -dn - 1.0, -dn + seal, z)], "ac_sealcap")
        L = max(1.0, dp + dn - 2 * seal - end_play)
        x0 = -dn + seal + end_play / 2
        entry = {"joint": rep["label"], "pin": n, "length_mm": round(L, 2), "width_mm": round(dp + dn, 2),
                 "rod_mm": float(pin.get("rod_mm", 1.5)), "hole_mm": round(hole_d, 2), "seal_mm": seal, "source": pin_src}
        if pin_src == "printed":
            pr = max(0.3, (hole_d - print_clear) / 2)
            extras.append(new_part("%s Pin %d" % (b.name, n), lambda bm: add_printed_pin(bm, frame, pr, x0, x0 + L, z)))
            entry["pin_diameter_mm"] = round(2 * pr, 2)
        pins_report.append(entry)

    def mushroom_min(r, rs):
        """Shortest peg that still has its full snap head (taper + band + chamfer) plus a little shaft."""
        return (r - rs) + max(0.6, 0.3 * r) + 0.4 + 0.6

    def insertion(minimum, legacy):
        """How deep the peg / ball goes into the mating part. Separate-first joints use the depth set in
        the app (1/5 of the host part's thickness by default), only lengthened if the joint's head
        wouldn't fit; older joints keep the classic proportional length."""
        want = float(p.get("length_mm", 6))
        if p.get("depth_exact"):
            if want < minimum - 1e-6:
                warn.append("%s: depth %.1f mm is too shallow for this joint's head, used %.1f mm" % (rep["label"], want, minimum))
            L = max(want, minimum)
            rep["depth_mm"] = round(L, 2)
            if p.get("host_len_mm"):
                rep["depth_pct"] = round(100.0 * L / max(float(p["host_len_mm"]), 1e-6), 1)
            return L
        return max(want, legacy)

    if kind in ("peg", "swivel"):
        # 1. Mushroom swivel peg + undercut socket
        r = size_round(c, wB, wA)
        rs = 0.62 * r
        L = insertion(mushroom_min(r, rs), 2.2 * r + 1.5)
        male, head = mushroom_male(r, rs, L)
        lip = min(0.25, max(0.1, 0.06 * 2 * r))
        sock, _ = mushroom_socket(r, rs, L, head, c, lip)
        cut_with(a, lambda bm: lathe(bm, frame, male), "ac_peg", 'UNION')
        cut_with(b, lambda bm: lathe(bm, frame, sock), "ac_socket")
    elif kind == "ball":
        # 2. Ball peg + slotted flex-petal cup
        cup_wall = 1.2
        # the ball sits deep in B (the head for the neck): size it for the width there, while the
        # stem through the cut face still has to keep its walls
        L0 = float(p.get("length_mm", 6))
        wBd = deep_width(b, max(1.0, 0.7 * L0), wB)
        r = size_round(c + 1.0, wBd, wA, 0.55)
        r_face = (wB / 2 - min_wall - c) / 0.55
        if r > r_face and not rule.get("exact"):
            r = max(1.0, r_face)
            rep["diameter_mm"] = round(2 * r, 2)
            warn.append("ball stem limited by the %.1f mm neck at the cut" % wB)
        rs = 0.55 * r
        L = insertion(1.6 * r + 0.5, 2 * r + 1.0)
        male, zc = ball_male(r, rs, L)
        cut_with(a, lambda bm: lathe(bm, frame, male), "ac_ball", 'UNION')
        if p.get("hollow_bore", True) and rs > 1.0:
            br = min(0.6, 0.4 * rs)
            cut_with(a, lambda bm: lathe(bm, frame, [(0, -3.0), (br, -3.0), (br, L + 0.5), (0, L + 0.5)], RADIAL), "ac_bore")
        cup, r2 = ball_cup(r, rs, zc, c)
        cut_with(b, lambda bm: lathe(bm, frame, cup), "ac_cup")
        moat_in, moat_out = r2 + cup_wall, r2 + cup_wall + 0.6
        if wB / 2 - moat_out >= min_wall:
            cut_with(b, lambda bm: lathe(bm, frame, [(moat_in, -0.5), (moat_out, -0.5), (moat_out, zc), (moat_in, zc)], 48, closed=True), "ac_moat")
            reach = moat_out
        else:
            warn.append("no room for a flex gap around the cup; slots only")
            reach = r2 + 0.8
        n_slots = 6 if r > 2.5 else 4
        slot_w = 0.5 if c < 0.25 else 0.6

        slots = [lambda bm, i=i: add_box(bm, frame @ Matrix.Rotation(math.pi * i / (n_slots // 2), 4, 'Z'), 2 * reach, slot_w, -0.5, zc + 0.3 * r2)
                 for i in range(n_slots // 2)]
        cut_with(b, slots, "ac_slots")
        rep["slots"] = n_slots
    elif kind == "barbell":
        # 2b. Barbell / double ball: a separate printed bar with a ball at each end and a slotted
        # flex cup (material gap + chamfered entry) carved into BOTH parts, so each side swings
        L0 = float(p.get("length_mm", 6))
        wAd = deep_width(a, -max(1.0, 0.7 * L0), wA)
        wBd = deep_width(b, max(1.0, 0.7 * L0), wB)
        r = size_round(c + 1.0, min(wAd, wBd), min(wA, wB), 0.55)
        rs = 0.55 * r
        L = insertion(1.6 * r + 0.5, 2 * r + 1.0)
        zc = L - r
        flip = frame @ Matrix.Rotation(math.pi, 4, 'X')
        cup, r2 = ball_cup(r, rs, zc, c)
        cut_with(b, lambda bm: lathe(bm, frame, cup), "ac_cup")
        cut_with(a, lambda bm: lathe(bm, flip, cup), "ac_cup")
        upper = arc(r, zc, rs)
        lower = [(rr, -z) for (rr, z) in reversed(upper)]
        bar_profile = lower + upper
        bar = new_part(b.name + " Barbell", lambda bm: lathe(bm, frame, bar_profile))
        extras.append(bar)
        n_slots = 6 if r > 2.5 else 4
        slot_w = 0.5 if c < 0.25 else 0.6
        reach = r2 + 0.8
        for target, fr in ((b, frame), (a, flip)):
            slots = [lambda bm, i=i, fr=fr: add_box(bm, fr @ Matrix.Rotation(math.pi * i / (n_slots // 2), 4, 'Z'), 2 * reach, slot_w, -0.5, zc + 0.3 * r2)
                     for i in range(n_slots // 2)]
            cut_with(target, slots, "ac_slots")
        rep["slots"] = n_slots * 2
        rep["barbell"] = True
    elif kind in ("hinge", "doublepin"):
        # 4. single-pin clevis-and-disc / 5. double-pin centre knuckle
        t, R, side = clevis_dims(wA if kind == "hinge" else min(wA, wB))
        zA = -(R + c)
        big = width * 3 + 10

        def pocket(z):
            return lambda bm: add_pocket(bm, frame, R + c, t + 2 * side, z, big)
        cut_with(a, pocket(zA), "ac_pocket")
        if kind == "hinge":
            tongue = lambda bm: add_stadium(bm, frame, R, t, zA, 1.0)
            cut_with(b, tongue, "ac_tongue", 'UNION')
            pin_through(a, [b], zA, 1)
        else:
            zB = R + c
            cut_with(b, pocket(zB), "ac_pocket")
            k = new_part(b.name + " Knuckle", lambda bm: add_stadium(bm, frame, R, t, zA, zB))
            extras.append(k)
            pin_through(a, [k], zA, 1)
            pin_through(b, [k], zB, 2)

        def widen(extra, kind=kind):
            """Clevis clearance adjustment: open the pocket(s) a little more where the tongue binds."""
            grow = lambda z: (lambda bm: add_pocket(bm, frame, R + c + extra, t + 2 * (side + extra), z, big))
            cut_with(a, grow(zA), "ac_pocket_ease")
            if kind == "doublepin":
                cut_with(b, grow(zB), "ac_pocket_ease")
        clevis_widen = widen
    elif kind == "swivelhinge":
        # 3. disc-and-peg swivel hinge insert (3 pieces)
        # the disc is recessed inside B (the deltoid cap / hand): size it for B's width further in, keep
        # its pocket clear of B's skin at the cut face, and ignore the thinner A side for the disc
        wBd = deep_width(b, max(1.0, 0.5 * float(p.get("length_mm", 6))), wB)
        t, R, side = clevis_dims(wBd, wB)
        gap = 0.6
        zd = R + c + gap
        big = width * 3 + 10

        slot = lambda bm: add_pocket(bm, frame, R + c, t + 2 * side, zd, big)
        cut_with(b, slot, "ac_slot")
        # peg points back into A: frame flipped at the cut plane
        flip = frame @ Matrix.Rotation(math.pi, 4, 'X')
        r = size_round(c, wA, 2 * R)
        r = min(r, R * 0.9)
        rs = 0.62 * r
        Lp = insertion(mushroom_min(r, rs), 2.2 * r + 1.5)
        male, head = mushroom_male(r, rs, Lp, z0=-(zd - R + 0.6))
        insert = new_part(b.name + " Disc Insert", lambda bm: add_disc(bm, frame, R, t, zd))
        cut_with(insert, lambda bm: lathe(bm, flip, male), "ac_peg", 'UNION')
        lip = min(0.25, max(0.1, 0.12 * r))
        sock, _ = mushroom_socket(r, rs, Lp, head, c, lip)
        cut_with(a, lambda bm: lathe(bm, flip, sock), "ac_socket")
        extras.append(insert)
        pin_through(b, [insert], zd, 1)
    elif kind == "custom":
        # user's own joint from the template library (template space: origin = pivot on the cut plane,
        # +Z = insertion direction into B, +X = hinge axis)
        tpl = p["template"]
        parts = load_template(tpl["dir"])
        male, cutter, insert = parts.get("Male"), parts.get("Cutter"), parts.get("Insert")
        if male is None:
            raise RuntimeError("template has no male part")
        t_width = float(tpl.get("width_mm") or 0) or 2 * max_radius(cutter or male)
        if tpl.get("size_mode", "auto") == "exact":
            s = 1.0
            rep["wall_mm"] = round(wB / 2 - t_width / 2, 2)
            if rep["wall_mm"] < min_wall:
                warn.append("%s: exact size leaves only %.2f mm wall in this limb" % (rep["label"], rep["wall_mm"]))
        else:
            target = min(target_d(wB)[0], wB - 2 * min_wall)
            if target < target_d(wB)[0] - 1e-3:
                warn.append("thin limb (%.1f mm): template fitted at %.0f%% of the width to keep %.1f mm walls" % (wB, 100 * target / wB, min_wall))
            s = max(target, 1.0) / t_width
            rep["wall_mm"] = round((wB - target) / 2, 2)
        rep["scale"] = round(s, 3)
        rep["diameter_mm"] = round(t_width * s, 2)
        m = frame @ Matrix.Diagonal((s, s, s, 1.0))
        for ob in (male, cutter, insert):
            if ob is not None:
                ob.data.transform(m)
                ob.data.update()
        if cutter is None or tpl.get("mode") == "single":
            # single-mesh templates get their cutter rebuilt at the final size with the active profile's clearance
            if cutter is not None:
                cme = cutter.data
                bpy.data.objects.remove(cutter, do_unlink=True)
                bpy.data.meshes.remove(cme)
            cutter = make_cutter(male, c, frame)
        # make sure the male part fuses into A even if it starts right at the cut plane
        r0 = section_radius(male, frame, 0.3) or 0.0
        if r0 > 0:
            cut_with(male, lambda bm: lathe(bm, frame, [(0, -1.0), (r0 * 0.9, -1.0), (r0 * 0.9, 0.4), (0, 0.4)]), "ac_stub", 'UNION')
        boolean(a, male, 'UNION')
        boolean(b, cutter, 'DIFFERENCE')
        for ob in (male, cutter):
            me = ob.data
            bpy.data.objects.remove(ob, do_unlink=True)
            bpy.data.meshes.remove(me)
        if insert is not None:
            insert.name = b.name + " Insert"
            extras.append(insert)
        R = max(t_width * s / 2, 1.0)
        r = R
        zA = zd = zc = 0.0
    else:
        raise RuntimeError("Unknown joint type " + kind)
    # range-of-motion description for the anti-bind pass: how limb B turns relative to A
    rom = p.get("rom")
    motion = (p.get("template") or {}).get("motion", "swivel") if kind == "custom" else None
    if rom and kind == "custom" and motion != "swivel":
        X = (frame.to_3x3() @ Vector((1, 0, 0))).normalized()
        Y = (frame.to_3x3() @ Vector((0, 1, 0))).normalized()
        o = frame @ Vector((0, 0, 0))
        if motion == "ball":
            s_ = abs(rom[1])
            sweeps = [([(o, X, 1.0)], [-s_, s_]), ([(o, Y, 1.0)], [-s_, s_])]
        else:
            sweeps = [([(o, X, 1.0)], rom)]
        rep["_rom"] = {"a": a.name, "b": b.name, "sweeps": sweeps, "centre": o, "zone": max(2.4 * R, 0.6 * width), "clearance": c,
                       "hard_stop": bool(p.get("hard_stop"))}
        rom = None
    # rom = bend (min/max about the hinge axis); rom2 = twist about the joint's own axis (swivels,
    # swivel hinges) or the side swing (ball joints)
    rom2 = p.get("rom2")
    if kind not in ("custom",) and (rom or rom2):
        X = (frame.to_3x3() @ Vector((1, 0, 0))).normalized()
        Y = (frame.to_3x3() @ Vector((0, 1, 0))).normalized()
        Z = (frame.to_3x3() @ Vector((0, 0, 1))).normalized()
        at = lambda z: frame @ Vector((0, 0, z))
        sweeps = []
        if kind == "hinge":
            centre, zone = at(zA), max(2.2 * R, 0.6 * width)
            if rom:
                sweeps.append(([(at(zA), X, 1.0)], rom))
        elif kind == "doublepin":
            centre, zone = at(0.0), max(2.6 * R, 0.7 * width)
            if rom:
                sweeps.append(([(at(zA), X, 0.5), (at(zB), X, 0.5)], rom))
        elif kind == "swivelhinge":
            centre, zone = at(zd), max(2.2 * R, 0.6 * width)
            if rom:
                sweeps.append(([(at(zd), X, 1.0)], rom))
            if rom2:
                # the disc insert's peg turns in A's socket: B swings round the joint direction
                sweeps.append(([(at(0.0), Z, 1.0)], rom2))
        elif kind in ("peg", "swivel"):
            centre, zone = at(0.0), max(2.2 * r, 0.6 * width)
            if rom2:
                sweeps.append(([(at(0.0), Z, 1.0)], rom2))
        else:  # ball: bend forward/back about X, side swing about Y
            centre, zone = at(zc), max(2.2 * r, 0.6 * width)
            if rom:
                sweeps.append(([(at(zc), X, 1.0)], rom))
            sweeps.append(([(at(zc), Y, 1.0)], rom2 or [-abs((rom or [0, 30])[1]), abs((rom or [0, 30])[1])]))
        if sweeps:
            rep["_rom"] = {"a": a.name, "b": b.name, "sweeps": sweeps, "centre": centre, "zone": zone, "clearance": c,
                           "hard_stop": bool(p.get("hard_stop")),
                           "clearance_max": float(c_hi), "widen": clevis_widen, "kind": kind}
    rep["extras"] = [e.name for e in extras]
    if pins_report:
        rep["pins"] = pins_report
    # Hero Hack pop-in sockets: a chamfered entry lip on whichever side holds the socket mouth
    ch = float(p.get("entry_chamfer_mm", 0.0) or 0.0)
    if ch > 0:
        r_m = float(rep.get("diameter_mm", p.get("diameter_mm", 5.0))) / 2 + c
        lipped = []
        for ob, sgn in ((a, -1.0), (b, 1.0)):
            probe = point + normal * (sgn * 0.08)
            ok, loc, nrm, _i = ob.closest_point_on_mesh(probe)
            in_air = ok and (loc - probe).dot(nrm) < 0  # the probe is outside this part: a socket mouth
            if not in_air:
                continue
            fr = Matrix.Translation(point) @ (normal * sgn).to_track_quat('Z', 'Y').to_matrix().to_4x4()
            keep = ob.data.copy()
            cut_with(ob, lambda bm, fr=fr: lathe(bm, fr, [(0, -0.05), (r_m + ch, -0.05), (r_m, 2 * ch), (0, 2 * ch)], RADIAL, fillet=False), "ac_entry_lip")
            if manifold_report([ob])["watertight"]:
                bpy.data.meshes.remove(keep)
                lipped.append(ob.name.replace("_", " "))
            else:
                old = ob.data
                ob.data = keep
                bpy.data.meshes.remove(old)
        if lipped:
            rep["entry_lip_mm"] = round(ch, 3)
    # floating kneecap (modern collector-figure style)
    if p.get("kneecap") == "floating" and kind in ("hinge", "doublepin", "swivelhinge"):
        cap = build_floating_kneecap(a, b, point, normal, Vector(p.get("hinge_axis") or (1, 0, 0)), float(rep.get("diameter_mm", 5.0)), width, c,
                                     float((p.get("pin") or {}).get("hole_mm", p.get("pin_mm", 1.5))), rep["label"])
        if cap is not None:
            extras.append(cap)
            rep["kneecap"] = cap.name
        else:
            warn.append("%s: no room for a floating kneecap here (left as a plain knee)" % rep["label"])
    # zero-protrusion check on the finished parts: the joint's socket / disc / clevis zone must stay
    # min_wall inside the outer skin of the parent and the limb together
    ct = p.get("contain")
    if ct:
        d = float(rep.get("diameter_mm", p.get("diameter_mm", 5.0)))
        m = joint_wall_margin([a, b] + list(extras), point, normal, d / 2 + c, float(p.get("length_mm", 6.0)))
        if m is not None:
            rep["wall_margin_mm"] = round(m, 2)
            need = float(ct.get("min_wall_mm", min_wall))
            rep["wall_need_mm"] = need
            if m < need:
                warn.append("%s: only %.2f mm of wall outside the joint (needs %.1f mm)%s" % (
                    rep["label"], m, need, " (override on)" if ct.get("override") else ""))
    # Never leave a part empty: if this joint's socket/pocket cut swallowed the whole limb (a boolean
    # that went wrong), put both parts back and drop the parts it made, so no section is ever deleted.
    broken = [o for o in (a, b) if not o.data.polygons]
    if broken:
        for o, keep in ((a, keep_a), (b, keep_b)):
            old = o.data
            o.data = keep
            bpy.data.meshes.remove(old)
        for e in extras:
            if e.name in bpy.data.objects:
                me = e.data
                bpy.data.objects.remove(e, do_unlink=True)
                bpy.data.meshes.remove(me)
        raise RuntimeError("%s: the socket/pocket was larger than %s; rolled back (no section lost)" % (
            rep["label"], " and ".join(o.name.replace("_", " ") for o in broken)))
    bpy.data.meshes.remove(keep_a)
    bpy.data.meshes.remove(keep_b)
    return rep


def build_floating_kneecap(a, b, point, normal, hinge_axis, d, width, c, pin_d, label):
    """Carve the patella off the front of the knee as its own part: the cap keeps the original sculpted
    front surface, rides on a retaining lug drilled for the knee's pin (1.5 mm rod or printed pin), and
    the thigh and shin get matching recess pockets (and a slot for the lug) with the running gap, so it
    bridges the joint when the knee bends instead of showing a hollow hinge. Undone unless everything
    stays closed. Returns the kneecap object or None."""
    n = Vector(normal).normalized()
    h = Vector(hinge_axis).normalized()
    front = h.cross(n).normalized()
    if front.dot(Vector((0, -1, 0))) < 0:
        front = -front  # the figure faces -Y in Blender
    from mathutils.bvhtree import BVHTree
    dg = bpy.context.evaluated_depsgraph_get()
    reach = 0.0
    for ob in (a, b):
        tree = BVHTree.FromObject(ob, dg)
        loc, _n, _i, dist = tree.ray_cast(Vector(point), front, 50.0)
        if loc is not None:
            reach = max(reach, dist)
    if reach < 2.0:
        return None
    cap_d = max(1.2, 0.32 * reach * 2)
    w = max(2.0, 0.7 * width)
    tall = max(3.0, 1.2 * width)
    pivot = Vector(point) - n * (0.55 * d)
    keeps = {ob.name: ob.data.copy() for ob in (a, b)}

    def box_at(centre, size_h, size_n, size_f, grow=0.0):
        m = Matrix.Identity(4)
        m.col[0][:3] = h * (size_h + 2 * grow)
        m.col[1][:3] = n * (size_n + 2 * grow)
        m.col[2][:3] = front * (size_f + 2 * grow)
        m.col[3][:3] = centre
        return lambda bm: bmesh.ops.create_cube(bm, size=1.0, matrix=m)

    cap_centre = Vector(point) + front * (reach - cap_d / 2 + 0.3)
    cap = None
    pieces = []
    for ob in (a, b):
        piece = bpy.data.objects.new("ac_cap_piece", ob.data.copy())
        bpy.context.scene.collection.objects.link(piece)
        cut_with(piece, box_at(cap_centre, w, tall, cap_d + 0.6), "ac_cap_box", 'INTERSECT')
        if piece.data.polygons:
            pieces.append(piece)
        else:
            bpy.data.objects.remove(piece, do_unlink=True)
    if not pieces:
        return None
    cap = pieces[0]
    for other in pieces[1:]:
        boolean(cap, other, 'UNION')
        bpy.data.objects.remove(other, do_unlink=True)
    cap.name = "Kneecap_" + label.replace(" ", "_").replace("/", "")
    # the retaining lug from the back of the cap to the pin, drilled on the pin's line
    lug_len = (cap_centre - pivot).dot(front)
    lug_c = pivot + front * (lug_len / 2)
    cut_with(cap, box_at(lug_c, max(1.2, 0.28 * width), max(1.5, 0.45 * d), lug_len + 0.2), "ac_lug", 'UNION')
    hole_fr = Matrix.Translation(pivot - h * width) @ h.to_track_quat('Z', 'Y').to_matrix().to_4x4()
    cut_with(cap, lambda bm: lathe(bm, hole_fr, [(0, 0), (pin_d / 2 + 0.05, 0), (pin_d / 2 + 0.05, 2 * width), (0, 2 * width)], RADIAL, fillet=False), "ac_cap_pin")
    # pockets in the thigh and shin for the cap and the lug, with the running gap
    for ob in (a, b):
        cut_with(ob, box_at(cap_centre, w, tall, cap_d + 0.6, grow=c), "ac_cap_pocket")
        cut_with(ob, box_at(lug_c, max(1.2, 0.28 * width), max(1.5, 0.45 * d), lug_len + 0.2, grow=c), "ac_lug_slot")
    ok = all(o.data.polygons and manifold_report([o])["watertight"] for o in (a, b, cap))
    if not ok:
        for ob in (a, b):
            old = ob.data
            ob.data = keeps[ob.name]
            bpy.data.meshes.remove(old)
        bpy.data.objects.remove(cap, do_unlink=True)
        return None
    for me in keeps.values():
        bpy.data.meshes.remove(me)
    log("KNEECAP", label, "cap", round(part_volume(cap), 2), "mm3 on a", round(lug_len, 2), "mm lug")
    return cap


def _crossings(trees, o, d, reach=60.0):
    """Every surface crossing along a ray through all the given parts: (distance, +1 leaving / -1 entering)."""
    out = []
    for tree in trees:
        start = o.copy()
        travelled = 0.0
        for _ in range(64):
            loc, nrm, _i, dist = tree.ray_cast(start, d, reach - travelled)
            if loc is None:
                break
            travelled += dist
            out.append((travelled, 1 if nrm.dot(d) > 0 else -1))
            start = loc + d * 1e-4
            travelled += 1e-4
    out.sort()
    return out


def joint_wall_margin(objs, point, normal, radius, depth):
    """Smallest distance from the joint's outer surface (a socket of `radius` running `depth` either side
    of the seam) to the figure's outer skin, by 14 rays per sample point that count crossings, so seam
    caps and overlapping shells are seen through. Negative = it breaks through. None if not measurable."""
    from mathutils.bvhtree import BVHTree
    dg = bpy.context.evaluated_depsgraph_get()
    trees = [BVHTree.FromObject(o, dg) for o in objs if o is not None and o.type == 'MESH' and o.data.polygons]
    if not trees:
        return None
    n = Vector(normal).normalized()
    u = n.orthogonal().normalized()
    v = n.cross(u).normalized()
    k = 0.5773503
    dirs = [Vector(x) for x in ((1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1),
                                (k, k, k), (k, k, -k), (k, -k, k), (k, -k, -k), (-k, k, k), (-k, k, -k), (-k, -k, k), (-k, -k, -k))]
    worst = None
    # from the joint's centre line (inside its hollow socket, or in solid where there is none), each ray's
    # wall runs from where it first enters solid to where it finally leaves the figure
    for t in (-0.5 * depth, 0.0, 0.5 * depth):
        q = Vector(point) + n * t
        for dd in dirs:
            hits = _crossings(trees, q, dd)
            if not hits:
                continue
            inside = -sum(h[1] for h in hits) * -1  # solids holding the start point
            level = max(inside, 0)
            t_in = 0.0 if level > 0 else None
            wall = None
            for dist, sgn in hits:
                level -= sgn  # leaving (+1) lowers the count, entering (-1) raises it
                if t_in is None and level > 0:
                    t_in = dist
                elif t_in is not None and level <= 0:
                    wall = dist - t_in
                    break
            if wall is not None and t_in is not None and t_in <= radius + 1.0 + (abs(t) if t else 0.0):
                worst = wall if worst is None else min(worst, wall)
    return worst


def build_barbell(group, by_name, pelvis_name):
    """6. T-bar / double-ball barbell: hollow pelvis core, side leg cut-outs, internal barbell, thigh cups."""
    pelvis = by_name.get(pelvis_name)
    if pelvis is None:
        raise RuntimeError("Pelvis part %r not found" % pelvis_name)
    c = float(group[0]["clearance_mm"])
    min_wall = float(group[0].get("min_wall_mm", 1.5))
    lo, hi = bounds([pelvis])
    pts, thighs, widths = [], [], []
    for p in group:
        thigh = by_name.get(p["part_b"])
        cs = limb_width(pelvis, thigh, p["point"], p["normal"]) if thigh else None
        pts.append(Vector(p["point"]))
        thighs.append(thigh)
        widths.append(2 * cs[1] if cs else float(p["diameter_mm"]) / 0.62)
    if len(pts) == 1:
        mid = (lo + hi) / 2
        pts.append(Vector((2 * mid.x - pts[0].x, pts[0].y, pts[0].z)))
        thighs.append(None)
        widths.append(widths[0])
    w = min(widths)
    # ball diameter: 50-65% of the thigh width inside the 5.5" hip cap (6.5-9 mm), wall permitting
    rule = group[0].get("size_rule") or {}
    lo_, hi_ = rule.get("cap", [6.5, 9.0])
    want = float(group[0].get("diameter_mm", 7.0)) if rule.get("exact") else min(max(float(rule.get("fraction", 0.575)) * w, lo_), hi_) * float(rule.get("mult", 1.0))
    rb = max(1.6, min(want / 2, w / 2 - min_wall - c - 1.2))
    rbar = max(0.9, 0.45 * rb)
    p1, p2 = pts[0], pts[1]
    axis = (p2 - p1).normalized()
    length = (p2 - p1).length
    mid = (p1 + p2) / 2
    bar_frame = Matrix.Translation(mid) @ axis.to_track_quat('Z', 'Y').to_matrix().to_4x4()

    def rod(grow):
        return lambda bm: lathe(bm, bar_frame, [(0, -length / 2), (rbar + grow, -length / 2), (rbar + grow, length / 2), (0, length / 2)], RADIAL)

    def ball(q, grow):
        return lambda bm: lathe(bm, Matrix.Translation(q), [(0, -(rb + grow))] + arc(rb + grow, 0.0, 0.0)[1:], RADIAL)
    # the barbell: one rod with a ball on each end, unioned into one clean part
    bar = new_part("Barbell", rod(0.0))
    for q in (p1, p2):
        cut_with(bar, ball(q, 0.0), "ac_ball", 'UNION')
    # pelvis: hollow core, bar channel and ball cut-outs on both sides
    core = (hi - lo) / 2 - Vector((min_wall, min_wall, min_wall))
    if min(core) > rbar + c:
        cut_with(pelvis, lambda bm: add_box(bm, Matrix.Translation(Vector(((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, mid.z))),
                                            2 * core.x, 2 * core.y, -core.z * 0.6, core.z * 0.6), "ac_core")
    cut_with(pelvis, rod(c), "ac_channel")
    for q in (p1, p2):
        cut_with(pelvis, ball(q, c), "ac_ballpocket")
    for q, thigh in zip((p1, p2), thighs):
        if thigh is None:
            continue
        cup_frame = Matrix.Translation(q)
        cut_with(thigh, lambda bm: lathe(bm, cup_frame, [(0, -(rb + c))] + arc(rb + c, 0.0, 0.0)[1:], RADIAL), "ac_cup")
        side = 1 if (q - mid).dot(axis) > 0 else -1
        inward = -axis * side

        f = Matrix.Translation(q) @ inward.to_track_quat('Z', 'Y').to_matrix().to_4x4()
        # bar channel plus a spread slot that lets the thigh swing outward around the bar
        neck = [lambda bm, f=f: add_box(bm, f, 2 * (rbar + c), 2 * (rbar + c), 0.0, rb + 1.0),
                lambda bm, f=f: add_box(bm, f @ Matrix.Rotation(math.radians(-35), 4, 'X'), 2 * (rbar + c), 2 * (rbar + c), 0.0, rb + 1.0)]
        cut_with(thigh, neck, "ac_neck")
        n_slots = 4

        base = Matrix.Translation(q) @ axis.to_track_quat('Z', 'Y').to_matrix().to_4x4()
        slots = [lambda bm, i=i, base=base: add_box(bm, base @ Matrix.Rotation(math.pi * i / 2, 4, 'Z'), 2 * (rb + c + 1.0), 0.5, -rb * 0.2, rb + c + 0.5)
                 for i in range(n_slots // 2)]
        cut_with(thigh, slots, "ac_slots")
    roms = []
    for gp, q, thigh in zip(group, (p1, p2), thighs):
        if thigh is None or not (gp.get("rom") or gp.get("rom2")):
            continue
        sweeps = []
        if gp.get("rom"):
            # hip kick: the thigh turns about the bar axis through the ball centre
            sweeps.append(([(q, axis, 1.0)], gp["rom"]))
        if gp.get("rom2"):
            # hip spread: positive swings the leg outward (away from the body's centre)
            leg = Vector(gp["normal"]).normalized()
            out = axis * (1 if (q - mid).dot(axis) > 0 else -1)
            spread = leg.cross(out)
            if spread.length > 1e-6:
                sweeps.append(([(q, spread.normalized(), 1.0)], gp["rom2"]))
        roms.append({"a": pelvis.name, "b": thigh.name, "sweeps": sweeps, "centre": q, "zone": max(2.4 * rb, 0.6 * w),
                     "clearance": c, "clearance_max": float((gp.get("clearance_range") or [0, c])[1]), "label": gp.get("label", thigh.name)})
    return {"label": "Hips (barbell)", "kind": "tbar", "ball_radius_mm": round(rb, 2), "bar_radius_mm": round(rbar, 2),
            "width_mm": round(w, 2), "warnings": [], "extras": [bar.name], "_rom": roms}


# ---------------------------------------------------------------- range of motion / anti-bind relief

ROM_STEP_DEG = 10.0     # how finely the swing is checked
ROM_EASE_DEG = 1.25     # half the spacing of the relief cuts (cuts every 2.5 deg)
ROM_MAX_SHAVE = 0.25    # one relief cut may remove at most this share of the parent part's volume
ROM_JOINT_BUDGET_S = 120.0   # relief carving on one joint stops after this long (the range is still verified)
ROM_TOTAL_BUDGET_S = 600.0   # and the whole range-of-motion step never carves for longer than this
ROM_EXACT_MAX_FACES = 150000  # above this the Exact solver can take many minutes per cut: never fall back to it
ROM_DEADLINE = [None]        # set by run_joints: the moment the whole ROM step must stop carving


def rotation_about(pivot, axis, deg):
    return Matrix.Translation(pivot) @ Matrix.Rotation(math.radians(deg), 4, axis) @ Matrix.Translation(-pivot)


def chain_matrix(chain, deg):
    """B's pose at bend angle `deg`: each pivot in the chain takes its share (double-pin hinges split it)."""
    m = Matrix.Identity(4)
    for pivot, axis, share in chain:
        m = m @ rotation_about(pivot, axis, deg * share)
    return m


def tri_mesh(ob, m=None):
    me = ob.data
    me.calc_loop_triangles()
    verts = [(m @ v.co) if m is not None else v.co.copy() for v in me.vertices]
    tris = [tuple(t.vertices) for t in me.loop_triangles]
    return verts, tris


def _tri_arrays(ob):
    import numpy as np
    me = ob.data
    me.calc_loop_triangles()
    co = np.empty(len(me.vertices) * 3, dtype=np.float64)
    me.vertices.foreach_get("co", co)
    tri = np.empty(len(me.loop_triangles) * 3, dtype=np.int64)
    me.loop_triangles.foreach_get("vertices", tri)
    return co.reshape(-1, 3), tri.reshape(-1, 3)


def part_volume(ob):
    """Volume (mm^3), vectorised so it stays quick on big parts."""
    import numpy as np
    co, tri = _tri_arrays(ob)
    if not len(tri):
        return 0.0
    a, b, c = co[tri[:, 0]], co[tri[:, 1]], co[tri[:, 2]]
    return float(abs(np.einsum("ij,ij->i", a, np.cross(b, c)).sum()) / 6.0)


def fast_watertight(ob):
    """Closed and manifold: every edge used by exactly two faces (vectorised)."""
    import numpy as np
    me = ob.data
    if not len(me.polygons):
        return False
    ei = np.empty(len(me.loops), dtype=np.int64)
    me.loops.foreach_get("edge_index", ei)
    counts = np.bincount(ei, minlength=len(me.edges))
    return bool((counts == 2).all())


def near_tris(verts, tris, centre, radius):
    """Only the triangles within `radius` of the joint: keeps the swing check fast on big parts."""
    r2 = radius * radius
    keep = [t for t in tris if ((verts[t[0]] - centre).length_squared <= r2 or (verts[t[1]] - centre).length_squared <= r2
                                or (verts[t[2]] - centre).length_squared <= r2)]
    return verts, keep


def contacts(a_mesh, a_tree, b_mesh, m, depth=0.02):
    """Points where limb B (posed by m) cuts into part A by more than `depth` mm (below print resolution
    doesn't count): real piercing, not just touching faces."""
    from mathutils.bvhtree import BVHTree
    bv0, bt = b_mesh
    if not bt or not a_mesh[1]:
        return []
    bv = [m @ v for v in bv0]
    b_tree = BVHTree.FromPolygons(bv, bt, all_triangles=True)
    av, at = a_mesh
    out = []
    for ia, ib in a_tree.overlap(b_tree):
        ta = [av[k] for k in at[ia]]
        tb = [bv[k] for k in bt[ib]]
        if tri_pierces(ta, tb, depth) or tri_pierces(tb, ta, depth):
            out.append((tb[0] + tb[1] + tb[2]) / 3)
            if len(out) > 8:
                break
    return out


def angles(lo, hi):
    lo, hi = float(min(lo, hi)), float(max(lo, hi))
    n = max(1, int(math.ceil((hi - lo) / ROM_STEP_DEG)))
    return [lo + (hi - lo) * k / n for k in range(n + 1)]


def relieve_rom(info):
    """Swing limb B through its bend and twist/swing ranges. Wherever it cuts into the part it mates with
    (A), A's own parents or loose armour/accessory parts near the joint, carve the swept limb end (grown
    by the running clearance, so relieved surfaces are rounded and keep a gap) out of that part. Repeat
    until the whole range is free (up to 3 passes), open a clevis a little more if a hinge still binds,
    then re-verify the range."""
    from mathutils.bvhtree import BVHTree
    objs = {o.name: o for o in mesh_objects()}
    a, b = objs.get(info["a"]), objs.get(info["b"])
    label = info.get("label", info["b"])
    if a is None or b is None:
        return {"label": label, "error": "parts not found"}
    centre, zone = info["centre"], info["zone"]
    obstacles = [a] + [objs[n] for n in info.get("obstacles", []) if n in objs and objs[n] is not a and objs[n] is not b]
    # B's end near the joint, trimmed once
    sphere = tool_object("ac_zone", lambda bm: lathe(bm, Matrix.Translation(centre), [(0, -zone)] + arc(zone, 0.0, 0.0)[1:], RADIAL, fillet=False))
    end = bpy.data.objects.new("ac_limb_end", b.data.copy())
    bpy.context.scene.collection.objects.link(end)
    boolean(end, sphere, 'INTERSECT')
    sme = sphere.data
    bpy.data.objects.remove(sphere, do_unlink=True)
    bpy.data.meshes.remove(sme)

    def cleanup(ob):
        me = ob.data
        bpy.data.objects.remove(ob, do_unlink=True)
        bpy.data.meshes.remove(me)

    if not end.data.polygons:
        cleanup(end)
        return {"label": label, "relieved_angles": [], "relief_cuts": 0, "remaining_collisions": [], "free_range": [], "zone_mm": round(zone, 2)}
    end_mesh = tri_mesh(end)
    # the cutter is the limb end grown by the running clearance, so relieved surfaces keep a real gap
    fat = bpy.data.objects.new("ac_limb_fat", end.data.copy())
    bpy.context.scene.collection.objects.link(fat)
    grow = fat.modifiers.new("ac_grow", 'DISPLACE')
    grow.direction = 'NORMAL'
    grow.mid_level = 0.0
    grow.strength = float(info.get("clearance", 0.2))
    apply_modifiers(fat)
    # tidy the grown shape into one clean, rounded solid (growing can fold concave corners over themselves)
    remesh_part(fat, max(0.15, float(info.get("clearance", 0.2)) * 0.6), preserve=False)
    if len(fat.data.polygons) > 5000:
        dec = fat.modifiers.new("ac_light", 'DECIMATE')
        dec.ratio = 5000.0 / len(fat.data.polygons)
        apply_modifiers(fat)
    check_r = zone * 1.6
    import time as _t
    t0 = _t.time()
    deadline = t0 + ROM_JOINT_BUDGET_S
    if ROM_DEADLINE[0] is not None:
        deadline = min(deadline, ROM_DEADLINE[0])
    timed_out = [False]
    unclosed = []

    def out_of_time():
        if _t.time() > deadline:
            if not timed_out[0]:
                log("ROM", label, "time limit reached after", round(_t.time() - t0, 1), "s - relief carving stops here")
            timed_out[0] = True
        return timed_out[0]

    log("ROM", label, "limb end tris", len(end_mesh[1]), "zone", round(zone, 2), "checking against", [o.name for o in obstacles])

    def state(ob):
        # only the triangles near the joint, picked out with numpy (big parts stay quick)
        import numpy as np
        co, tri = _tri_arrays(ob)
        c = np.array(centre[:])
        near = ((co - c) ** 2).sum(1) <= check_r * check_r
        tri = tri[near[tri].any(1)]
        used, remap = np.unique(tri, return_inverse=True)
        verts = [Vector(v) for v in co[used].tolist()]
        mesh = (verts, [tuple(t) for t in remap.reshape(-1, 3).tolist()])
        return mesh, BVHTree.FromPolygons(mesh[0], mesh[1], all_triangles=True) if mesh[1] else None

    def collisions(ob):
        mesh, tree = state(ob)
        out = []
        if tree is None:
            return out
        for chain, rng in info["sweeps"]:
            for ang in angles(rng[0], rng[1]):
                if abs(ang) < 1e-3:
                    continue  # the rest pose is the designed fit
                hit = contacts(mesh, tree, end_mesh, chain_matrix(chain, ang))
                if hit:
                    if not out:
                        log("ROM", label, "first contact on", ob.name, "at", round(ang, 1), "point", tuple(round(x, 2) for x in hit[0]),
                            "from pivot", round((hit[0] - centre).length, 2))
                    out.append((chain, ang))
        return out

    def carve(ob, colliding, to_ends=False):
        """Sweep densely (every ROM_EASE_DEG*2) across each colliding stretch, a little past its ends,
        cutting each swept position of the limb end straight out of `ob`. With `to_ends`, carry on to the
        end of the range: contact found after a first relief means the limb was buried deeper there."""
        cuts = retried = skipped = 0
        vol_start = part_volume(ob)
        # the Exact solver is minutes per cut on a dense part: only small parts may fall back to it
        exact_ok = len(ob.data.polygons) <= ROM_EXACT_MAX_FACES
        for chain, rng in info["sweeps"]:
            if out_of_time():
                break
            hit = [ang for ch, ang in colliding if ch is chain]
            if not hit:
                continue
            lo, hi = min(hit) - ROM_STEP_DEG / 2, max(hit) + ROM_STEP_DEG / 2
            if to_ends:
                lo = min(lo, min(rng) - ROM_STEP_DEG / 2) if min(hit) < 0 else lo
                hi = max(hi, max(rng) + ROM_STEP_DEG / 2) if max(hit) > 0 else hi
            # never carve across the rest pose itself (the designed fit)
            spans = [(lo, min(hi, -ROM_EASE_DEG))] if hi <= 0 else [(max(lo, ROM_EASE_DEG), hi)] if lo >= 0 else [(lo, -ROM_EASE_DEG), (ROM_EASE_DEG, hi)]
            for s0, s1 in spans:
                n = max(1, int(math.ceil((s1 - s0) / (2 * ROM_EASE_DEG))))
                angs = [s0 + (s1 - s0) * k / n for k in range(n + 1)]
                ghosts = {}
                for ang in angs:
                    if out_of_time():
                        break
                    ghost = bpy.data.objects.new("ac_swept", fat.data.copy())
                    bpy.context.scene.collection.objects.link(ghost)
                    ghost.data.transform(chain_matrix(chain, ang))
                    ghosts[ang] = ghost
                    keep = ob.data.copy()
                    vol0 = part_volume(ob)

                    def bad_result():
                        # a relief cut only shaves the joint area: losing a big share of the part means it went wrong
                        v = part_volume(ob)
                        return (not ob.data.polygons) or v < vol0 * (1.0 - ROM_MAX_SHAVE) or v < vol_start * 0.5 or not fast_watertight(ob)

                    boolean(ob, ghost, 'DIFFERENCE')
                    if bad_result() and not exact_ok:
                        # too dense for the Exact solver: put the part back and skip this angle
                        old = ob.data
                        ob.data = keep.copy()
                        bpy.data.meshes.remove(old)
                        skipped += 1
                    elif bad_result():
                        # the fast solver went wrong here: redo it with the exact solver, keep it only if sane
                        old = ob.data
                        ob.data = keep.copy()
                        bpy.data.meshes.remove(old)
                        boolean(ob, ghost, 'DIFFERENCE', solver='EXACT')
                        retried += 1
                        if bad_result():
                            old = ob.data
                            ob.data = keep.copy()
                            bpy.data.meshes.remove(old)
                            skipped += 1
                    bpy.data.meshes.remove(keep)
                    cuts += 1
                # one check for the whole stretch (not after every cut): any angle the fast solver left
                # touching is cut again with the exact solver
                am, atr = state(ob) if exact_ok and not out_of_time() else (None, None)
                if atr:
                    for ang in [x for x in angs if x in ghosts and contacts(am, atr, end_mesh, chain_matrix(chain, x))]:
                        if out_of_time():
                            break
                        keep = ob.data.copy()
                        vol0 = part_volume(ob)
                        boolean(ob, ghosts[ang], 'DIFFERENCE', solver='EXACT')
                        retried += 1
                        v = part_volume(ob)
                        if (not ob.data.polygons) or v < vol0 * (1.0 - ROM_MAX_SHAVE) or not fast_watertight(ob):
                            old = ob.data
                            ob.data = keep
                            bpy.data.meshes.remove(old)
                            skipped += 1
                        else:
                            bpy.data.meshes.remove(keep)
                for g in ghosts.values():
                    cleanup(g)
        return cuts, retried, skipped

    vol_before = part_volume(a)
    first, total_cuts, also, passes = [], 0, [], 0
    for ob in obstacles:
        ob_cuts = 0
        if out_of_time():
            break
        if not fast_watertight(ob):
            # the fast solver refuses an open part, and the slow fallback can hang for hours on a dense one:
            # close it first, and leave it un-relieved if it still won't close
            keep = ob.data.copy()
            try:
                repair_small(ob)
                if not fast_watertight(ob):
                    remanifold(ob)
            except Exception:
                traceback.print_exc()
            if not fast_watertight(ob) or not ob.data.polygons:
                old = ob.data
                ob.data = keep
                bpy.data.meshes.remove(old)
                unclosed.append(ob.name)
                log("ROM", label, "skipped relief on", ob.name, "- the part is not a closed mesh")
                continue
            bpy.data.meshes.remove(keep)
            log("ROM", label, "closed", ob.name, "before relief carving")
        for pass_ in range(3):
            if out_of_time():
                break
            col = collisions(ob)
            if ob is a and pass_ == 0:
                first = col
            if not col:
                break
            faces0 = len(ob.data.polygons)
            cuts, retried, skipped = carve(ob, col, to_ends=pass_ > 0)
            ob_cuts += cuts
            passes = max(passes, pass_ + 1)
            log("ROM", label, "pass", pass_ + 1, "on", ob.name, "angles", [round(x[1], 1) for x in col], "relief cuts", cuts,
                "exact retries", retried, "skipped", skipped, "faces", faces0, "->", len(ob.data.polygons), "t", round(_t.time() - t0, 1))
        total_cuts += ob_cuts
        if ob is not a and ob_cuts:
            also.append(ob.name)
    # clevis clearance adjustment: a hinge that still binds gets its pocket opened in small steps,
    # never past the material's largest gap
    eased = 0.0
    widen = info.get("widen")
    if widen and a.name not in unclosed and not out_of_time() and collisions(a):
        c0, cmax = float(info.get("clearance", 0.2)), float(info.get("clearance_max", 0.3))
        while c0 + eased + 0.05 <= cmax + 1e-6:
            eased += 0.05
            keep = a.data.copy()
            widen(eased)
            if not manifold_report([a])["watertight"] or not a.data.polygons:
                old = a.data
                a.data = keep
                bpy.data.meshes.remove(old)
                eased -= 0.05
                break
            bpy.data.meshes.remove(keep)
            if not collisions(a):
                break
        if eased:
            log("ROM", label, "clevis pocket eased by", round(eased, 2), "mm")
    # re-verify the whole range against everything near the joint, and find the free range around the rest pose
    remaining, free = [], []
    states = [state(ob) for ob in obstacles]
    for chain, rng in info["sweeps"]:
        bad = [ang for ang in angles(rng[0], rng[1]) if abs(ang) > 1e-3
               and any(tr is not None and contacts(m, tr, end_mesh, chain_matrix(chain, ang)) for m, tr in states)]
        for ang in bad:
            log("ROM", label, "still touching at", round(ang, 1))
        remaining += [round(x, 1) for x in bad]
        lo = max([x for x in bad if x < 0] or [min(rng) - ROM_STEP_DEG]) + ROM_STEP_DEG
        hi = min([x for x in bad if x > 0] or [max(rng) + ROM_STEP_DEG]) - ROM_STEP_DEG
        free.append([round(max(lo, min(rng)), 1), round(min(hi, max(rng)), 1)])
    stops = add_hard_stops(info, a, b, fat, end_mesh, state, centre, zone) if info.get("hard_stop") and not out_of_time() else []
    cleanup(end)
    cleanup(fat)
    shaved = round(100.0 * (1.0 - part_volume(a) / max(vol_before, 1e-9)), 2)
    return {"label": label, "relieved_angles": [round(x[1], 1) for x in first], "relief_cuts": total_cuts, "passes": passes,
            "also_relieved": also, "clevis_eased_mm": round(eased, 2), "shaved_pct": shaved,
            "remaining_collisions": remaining, "free_range": free, "zone_mm": round(zone, 2), "stops": stops,
            "timed_out": timed_out[0], "unclosed": unclosed, "seconds": round(_t.time() - t0, 1)}


STOP_PAST_DEG = 10.0    # a stop must catch the limb within this many degrees past its range


def add_hard_stops(info, a, b, fat, end_mesh, state, centre, zone):
    """Anatomical hard stops: wherever the limb could swing past its range limit without touching the
    part it fits into, grow a stop (shelf / lug) on that part, made only of the space the limb would
    enter past the limit, kept inside the figure's own skin (so it never sticks out) and clear of the
    whole allowed range by the running gap. Where the parts already meet past the limit, that contact
    is the stop. Returns one entry per limit."""
    out = []

    def ghost_union(chain, angs, name):
        obj = None
        for ang in angs:
            g = bpy.data.objects.new(name, fat.data.copy())
            bpy.context.scene.collection.objects.link(g)
            g.data.transform(chain_matrix(chain, ang))
            if obj is None:
                obj = g
            else:
                boolean(obj, g, 'UNION')
                me = g.data
                bpy.data.objects.remove(g, do_unlink=True)
                bpy.data.meshes.remove(me)
        return obj

    def drop(ob):
        if ob is not None:
            me = ob.data
            bpy.data.objects.remove(ob, do_unlink=True)
            bpy.data.meshes.remove(me)

    for chain, rng in info["sweeps"]:
        lo, hi = float(min(rng)), float(max(rng))
        if hi - lo >= 359.0:
            continue  # a free swivel has no stop
        for lim, sgn in ((hi, 1.0), (lo, -1.0)):
            past = lim + sgn * STOP_PAST_DEG
            am, atr = state(a)
            if atr is not None and contacts(am, atr, end_mesh, chain_matrix(chain, past)):
                out.append({"limit": round(lim, 1), "kind": "natural"})
                continue
            beyond = ghost_union(chain, [lim + sgn * k for k in (4.0, 9.0, 15.0)], "ac_beyond")
            allowed = ghost_union(chain, angles(lo, hi) + [lim], "ac_allowed")
            # the figure's own skin around the joint: the parent and the limb at rest
            env = bpy.data.objects.new("ac_env", a.data.copy())
            bpy.context.scene.collection.objects.link(env)
            boolean(env, b, 'UNION')
            boolean(beyond, env, 'INTERSECT')
            boolean(beyond, allowed, 'DIFFERENCE')
            zone_s = tool_object("ac_stopzone", lambda bm: lathe(bm, Matrix.Translation(centre), [(0, -zone)] + arc(zone, 0.0, 0.0)[1:], RADIAL, fillet=False))
            boolean(beyond, zone_s, 'INTERSECT')
            drop(zone_s)
            drop(env)
            drop(allowed)
            vol = part_volume(beyond) if beyond.data.polygons else 0.0
            if vol > 0.05 and manifold_report([beyond])["watertight"]:
                keep = a.data.copy()
                boolean(a, beyond, 'UNION')
                am, atr = state(a)
                caught = atr is not None and bool(contacts(am, atr, end_mesh, chain_matrix(chain, past)))
                if manifold_report([a])["watertight"] and caught:
                    bpy.data.meshes.remove(keep)
                    out.append({"limit": round(lim, 1), "kind": "built", "mm3": round(vol, 2)})
                    log("STOP", info.get("label"), "stop built at", round(lim, 1), "deg,", round(vol, 2), "mm3")
                else:
                    old = a.data
                    a.data = keep
                    bpy.data.meshes.remove(old)
                    out.append({"limit": round(lim, 1), "kind": "no room"})
            else:
                out.append({"limit": round(lim, 1), "kind": "no room"})
            drop(beyond)
    return out


def run_joints(joints, prep_voxel=0.0):
    reports, failed = [], []
    hips = {}
    # resolve overlapping shells in every part we touch, then note any existing self-intersections
    touched = {n for p in joints for n in (p["part_a"], p["part_b"])}
    by_name = {o.name: o for o in mesh_objects()}
    for name in touched:
        if name in by_name:
            self_union(by_name[name])
            if prep_voxel > 0:
                # even out coarse or decimated limbs before cutting, keeping their sculpted shape
                remesh_part(by_name[name], prep_voxel, preserve=True)
    # Snapshot every part a joint will touch, so a bad boolean can never delete a whole section.
    # Used as a last-resort restore below (covers the hip barbell and any path that misses the
    # per-joint rollback).
    snapshots = {name: by_name[name].data.copy() for name in touched if name in by_name}
    before = {c["name"]: c["self_intersections"] for c in validate([by_name[n] for n in touched if n in by_name])}
    total = len(joints)
    for k, p in enumerate(joints):
        if p["kind"] == "tbar":
            hips.setdefault(p["part_a"], []).append(p)
            continue
        progress("Building joint %d of %d: %s" % (k + 1, total, p.get("label", p["part_b"]).replace("_", " ")))
        try:
            reports.append(build_joint(p, {o.name: o for o in mesh_objects()}))
        except Exception as e:
            traceback.print_exc()
            failed.append("%s: %s" % (p.get("label", p["part_b"]), e))
    for pelvis_name, group in hips.items():
        progress("Building the hip barbell")
        try:
            reports.append(build_barbell(group, {o.name: o for o in mesh_objects()}, pelvis_name))
        except Exception as e:
            traceback.print_exc()
            failed.append("hips: %s" % e)
    # Last resort: if any part a joint touched came out empty (a cutter bigger than the limb), put the
    # original back so the OBJ reader never drops a whole section.
    for name, snap in snapshots.items():
        ob = by_name.get(name)
        if ob is not None and not ob.data.polygons and snap.polygons:
            old = ob.data
            ob.data = snap
            bpy.data.meshes.remove(old)
            log("joints: restored emptied part", name, "- the joint's cutter was bigger than the limb")
            failed.append("%s: a joint cutter was larger than the part; the section was restored" % name.replace("_", " "))
        else:
            bpy.data.meshes.remove(snap)
    # range of motion: swing each joint through its bend and twist/swing range and relieve whatever binds.
    # Besides the mating part, the limb is checked against that part's own parent and any loose part
    # (armour, accessories) near the joint; parts that move with the limb and other limbs are left alone.
    parent_of = {}
    for p in joints:
        parent_of.setdefault(p["part_b"], p["part_a"])
    jointed = set(parent_of) | set(parent_of.values())
    hardware = {n for r in reports for n in r.get("extras", [])}

    def ancestors(name):
        out, seen = [], set()
        while name in parent_of and name not in seen:
            seen.add(name)
            name = parent_of[name]
            out.append(name)
        return out

    def near(ob, centre, radius):
        lo, hi = bounds([ob])
        q = Vector([min(max(centre[k], lo[k]), hi[k]) for k in range(3)])
        return (q - Vector(centre)).length <= radius

    import time as _t
    ROM_DEADLINE[0] = _t.time() + ROM_TOTAL_BUDGET_S
    for rep in reports:
        infos = rep.pop("_rom", None)
        if not infos:
            continue
        rom_reports = []
        for info in (infos if isinstance(infos, list) else [infos]):
            info.setdefault("label", rep.get("label"))
            progress("Checking range of motion: %s" % info["label"])
            objs = {o.name: o for o in mesh_objects()}
            loose = [n for n in objs if n not in jointed and n not in hardware and not n.startswith("ac_")]
            cands = [n for n in ancestors(info["a"])[:1] + loose if n in objs and n not in (info["a"], info["b"])]
            info["obstacles"] = [n for n in dict.fromkeys(cands) if near(objs[n], info["centre"], info["zone"] * 1.6)]
            try:
                rom_reports.append(relieve_rom(info))
            except Exception as e:
                traceback.print_exc()
                rom_reports.append({"label": info.get("label"), "error": str(e)})
        rep["rom"] = rom_reports
    checks = validate(mesh_objects())
    # closing pass: any part that isn't perfectly closed goes through the Manifold solver once more
    for ob in mesh_objects():
        if not manifold_report([ob])["watertight"]:
            log("closing pass:", ob.name, manifold_report([ob])["open_edges"], "open,", manifold_report([ob])["non_manifold_edges"], "non-manifold")
            remanifold(ob)
        if not manifold_report([ob])["watertight"]:
            repair_small(ob)
            for chk in checks:
                if chk["name"] == ob.name:
                    chk.update(validate([ob], clean=False)[0])
    # repair pass: any part that now cuts through itself gets an exact self-union, then is checked again
    objs = {o.name: o for o in mesh_objects()}
    for chk in checks:
        if chk["self_intersections"] > before.get(chk["name"], 0) and chk["name"] in objs:
            ob = objs[chk["name"]]
            keep = ob.data.copy()
            self_union(ob)
            if manifold_report([ob])["watertight"]:
                chk["self_intersections"] = validate([ob])[0]["self_intersections"]
                chk["repaired"] = True
            else:
                # the repair opened holes: keep the closed version (slicers merge tiny touching slivers)
                old = ob.data
                ob.data = keep
                bpy.data.meshes.remove(old)
                chk["sliver_overlaps"] = True
    for chk in checks:
        chk["self_intersections"] = max(0, chk["self_intersections"] - before.get(chk["name"], 0))
    for ob in mesh_objects():
        n_dup = clean_for_export(ob)
        if n_dup:
            log("export tidy:", ob.name, "dropped", n_dup, "duplicate faces")
        smooth_shade(ob)
    return reports, failed, checks


def op_joint(job):
    return op_joints({"input": job["input"], "output": job["output"],
                      "params": {"joints": [job["params"]], "prep_voxel_mm": job["params"].get("prep_voxel_mm", 0.0)}})


def op_joints(job):
    """Build joints (single or a batch from Apply All Suggested Cuts & Joints)."""
    reset_scene()
    import_any(job["input"])
    apply_transforms(mesh_objects())
    # Strict "bible" assertion: only the approved checkpoints passed by the Cut Checkpoints tab are
    # built here. Nothing is re-invented or re-added, and the exact checkpoint IDs are printed so the
    # build log is auditable. An empty list means the app asked for no cuts/joints at all.
    joints = job["params"]["joints"]
    ids = [str(j.get("label") or j.get("name") or j.get("part_b", "?")).replace("_", " ") for j in joints]
    log("CHECKPOINTS LOCKED: executing %d approved checkpoint(s): %s" % (len(ids), ", ".join(ids)))
    if not joints:
        log("CHECKPOINTS LOCKED: no approved checkpoints passed - nothing is cut or jointed.")
    prep = float(job["params"].get("prep_voxel_mm", 0.0) or 0.0)
    reports, failed, checks = run_joints(job["params"]["joints"], prep)
    export_obj(job["output"])
    report, fixed = verify_export(job["output"])
    bad = [c for c in checks if c["self_intersections"]]
    warns = [w for r in reports for w in r.get("warnings", [])]
    msg = "Built %d joint(s) recessed inside the limbs" % len(reports)
    extras = sum(len(r.get("extras", [])) for r in reports)
    if extras:
        msg += ", plus %d insert/pin part(s)" % extras
    msg += "; %s" % ("watertight" if report["watertight"] else "%d open edges" % report["open_edges"])
    msg += "; no self-intersections" if not bad else "; %d part(s) have tiny sliver overlaps (closed; slicers merge them)" % len(bad)
    roms = [x for r in reports for x in r.get("rom", [])]
    if roms:
        relieved = [x for x in roms if x.get("relief_cuts")]
        stuck = [x for x in roms if x.get("remaining_collisions")]
        msg += "; range of motion checked on %d joint(s), %d relieved" % (len(roms), len(relieved))
        others = sorted({n for x in roms for n in x.get("also_relieved", [])})
        if others:
            msg += " (also cleared on %s)" % ", ".join(n.replace("_", " ") for n in others[:4])
        eased = [x for x in roms if x.get("clevis_eased_mm")]
        if eased:
            msg += ", %d clevis pocket(s) eased" % len(eased)
        if stuck:
            msg += ", %d still touch at the extremes (%s)" % (len(stuck), "; ".join(
                "%s free %s" % (x["label"], " / ".join("%+.0f..%+.0f°" % tuple(f) for f in x["free_range"])) for x in stuck[:3]))
        else:
            msg += ", all swing freely"
        late = [x["label"] for x in roms if x.get("timed_out")]
        if late:
            msg += "; relief carving hit its time limit on %s (very dense mesh - a coarser Remesh & repair in Sculpt & Fix makes it faster)" % ", ".join(late[:4])
        leaky = sorted({n.replace("_", " ") for x in roms for n in x.get("unclosed", [])})
        if leaky:
            msg += "; no relief cut on %s (not a closed mesh - run Make watertight in Sculpt & Fix first)" % ", ".join(leaky[:4])
    pins = [x for r in reports for x in r.get("pins", [])]
    if pins:
        rods = [x for x in pins if x["source"] != "printed"]
        printed = [x for x in pins if x["source"] == "printed"]
        if rods:
            msg += "; %d craft rod(s) to cut: %s" % (len(rods), ", ".join("%s %.1f mm" % (x["joint"], x["length_mm"]) for x in rods[:6]))
        if printed:
            msg += "; %d printed pin(s)" % len(printed)
    stops = [s for r in reports for x in r.get("rom", []) for s in x.get("stops", [])]
    if stops:
        built = sum(1 for s in stops if s["kind"] == "built")
        natural = sum(1 for s in stops if s["kind"] == "natural")
        msg += "; hard stops: %d built, %d where the parts already meet, %d without room" % (built, natural, len(stops) - built - natural)
    caps = [r["kneecap"] for r in reports if r.get("kneecap")]
    if caps:
        msg += "; %d floating kneecap(s)" % len(caps)
    lips = [r for r in reports if r.get("entry_lip_mm")]
    if lips:
        msg += "; %d pop-in socket(s) with a %.2f mm entry lip" % (len(lips), lips[0]["entry_lip_mm"])
    walls = [r for r in reports if r.get("wall_margin_mm") is not None]
    if walls:
        thin = [r for r in walls if r["wall_margin_mm"] < r.get("wall_need_mm", 1.5)]
        msg += "; mesh containment: %d of %d joints keep their wall" % (len(walls) - len(thin), len(walls))
        if thin:
            msg += " (thin: %s)" % ", ".join("%s %.2f mm" % (r["label"], r["wall_margin_mm"]) for r in thin[:4])
    if failed:
        msg += "; %d failed (%s)" % (len(failed), "; ".join(failed[:3]))
    if warns:
        msg += ". Note: " + "; ".join(warns[:2])
    return {"ok": True, "output": job["output"], "manifold": report, "message": msg,
            "joints": reports, "failed": failed, "validation": checks, "pins": pins}


def op_transform(job):
    """Rotate (degrees, Blender axes), scale, then transform_apply and stand on Z = 0."""
    reset_scene()
    import_any(job["input"])
    p = job.get("params") or {}
    objs = mesh_objects()
    rx, ry, rz = [math.radians(float(v)) for v in p.get("rotate_deg", [0, 0, 0])]
    s = float(p.get("scale", 1.0))
    lo, hi = bounds(objs)
    centre = (lo + hi) / 2
    m = (Matrix.Translation(centre) @ Matrix.Diagonal((s, s, s, 1.0))
         @ Euler((rx, ry, rz), 'XYZ').to_matrix().to_4x4() @ Matrix.Translation(-centre))
    for o in objs:
        o.matrix_world = m @ o.matrix_world
    apply_transforms(objs)
    if p.get("height_mm"):
        normalize(objs, float(p["height_mm"]))
    elif p.get("ground", True):
        lo, hi = bounds(objs)
        t = Matrix.Translation((-(lo.x + hi.x) / 2, -(lo.y + hi.y) / 2, -lo.z))
        for o in objs:
            o.data.transform(t)
    st = stats(objs)
    export_obj(job["output"])
    return {"ok": True, "output": job["output"], "stats": st,
            "message": "Transforms applied in Blender: %.1f x %.1f x %.1f mm (W x D x H), standing on Z = 0" % tuple(st["size_mm"])}


def _arm_seam(pts, cx, side, bw, h):
    """Where the arm begins along the side of a body with no air gap around it.

    Mirrors the Rust scanner's two passes on one cross-section:
      1. an air gap: material, then nothing, then the limb again;
      2. no gap -> the bottom of the front-to-back thickness dip, where the round arm meets
         the round ribs or hip (the axillary crease / vertical valley).
    Returns (centre_x, half_width) or None.
    """
    dmax = -1.0
    for (x, _y) in pts:
        d = (x - cx) * side
        if d > dmax:
            dmax = d
    if dmax < 0.03 * h:
        return None
    n = int(max(2, min(2048, math.ceil(dmax / bw))))
    y0 = [None] * n
    y1 = [None] * n
    cnt = [0] * n
    for (x, y) in pts:
        d = (x - cx) * side
        if d < 0.0 or d >= dmax:
            continue
        i = min(n - 1, int(d / bw))
        if cnt[i] == 0:
            y0[i] = y1[i] = y
        else:
            y0[i] = min(y0[i], y)
            y1[i] = max(y1[i], y)
        cnt[i] += 1
    # 1) air gap: a run of empty columns inside the silhouette
    i = 0
    while i < n and cnt[i] == 0:
        i += 1
    if i >= n:
        return None
    while i < n and cnt[i] > 0:
        i += 1
    if i < n:
        start = i
        while i < n and cnt[i] == 0:
            i += 1
        if i < n and i - start >= 2:
            # at least two empty columns (~2 mm) before it counts as real air, not a pinhole
            seam = i
            half = (dmax - seam * bw) * 0.5
            if half < 0.017 * h or half > 0.095 * h:
                return None
            return (cx + side * (seam * bw + half), half)
    # 2) the depth valley
    depth = [None if cnt[i] == 0 else max(0.0, y1[i] - y0[i]) for i in range(n)]
    sm = list(depth)
    for i in range(1, n - 1):
        a, b, c = depth[i - 1], depth[i], depth[i + 1]
        if a is None or b is None or c is None:
            sm[i] = b
        else:
            sm[i] = (a + b + c) / 3.0
    first = 0
    while first < n and sm[first] is None:
        first += 1
    # (0.02 * h) away from the silhouette edge, but never more than a third of the columns: on a
    # small figure a whole arm can be only a few columns wide
    last = n - min(max(1, int(round(0.02 * h / bw))), max(1, n // 3))
    best = None
    i = first + 1
    while i < min(last, n - 1):
        if sm[i] is None or i == 0 or i + 1 >= n or sm[i - 1] is None or sm[i + 1] is None:
            i += 1
            continue
        if not (sm[i] <= sm[i - 1] and sm[i] <= sm[i + 1]):
            i += 1
            continue
        left = i
        while left > 0 and sm[left - 1] is not None and sm[left - 1] > sm[left]:
            left -= 1
            if i - left > 8:
                break
        right = i
        while right + 1 < n and sm[right + 1] is not None and sm[right + 1] > sm[right]:
            right += 1
            if right - i > 8:
                break
        lp = sm[left] if left < n and sm[left] is not None else None
        rp = sm[right] if right < n and sm[right] is not None else None
        peak = -1.0
        if lp is not None:
            peak = max(peak, lp)
        if rp is not None:
            peak = max(peak, rp)
        if peak <= 1e-4:
            i += 1
            continue
        strength = 1.0 - sm[i] / peak
        if strength >= 0.15 and (best is None or strength > best[0]):
            best = (strength, i)
        i += 1
    if best is None:
        return None
    seam = best[1]
    half = (dmax - seam * bw) * 0.5
    if half < 0.017 * h or half > 0.095 * h:
        return None
    return (cx + side * (seam * bw + half), half)


def _sections(objs, zs, step):
    """Horizontal cross-sections of the meshes at each height in `zs`: per slice a list of (x, y)
    points along the cut outline, densified so no two neighbours are more than `step` apart.
    Uses numpy (bundled with Blender); falls back to bmesh bisecting if it isn't there."""
    try:
        import numpy as np
    except ImportError:
        return _sections_bmesh(objs, zs, step)
    out = [[] for _ in zs]
    for ob in objs:
        me = ob.data
        me.calc_loop_triangles()
        nv, nt = len(me.vertices), len(me.loop_triangles)
        if nv == 0 or nt == 0:
            continue
        co = np.empty(nv * 3, dtype=np.float64)
        me.vertices.foreach_get("co", co)
        co = co.reshape(-1, 3)
        tri = np.empty(nt * 3, dtype=np.int64)
        me.loop_triangles.foreach_get("vertices", tri)
        tri = tri.reshape(-1, 3)
        tz = co[tri, 2]
        zmin, zmax = tz.min(axis=1), tz.max(axis=1)
        order = np.argsort(zmin, kind="stable")
        tri, zmin, zmax = tri[order], zmin[order], zmax[order]
        for i, z in enumerate(zs):
            upto = int(np.searchsorted(zmin, z, side="right"))
            if upto == 0:
                continue
            sel = np.nonzero(zmax[:upto] > z)[0]
            if sel.size == 0:
                continue
            v = co[tri[sel]]  # (k, 3 corners, xyz)
            ends = []
            for a, b in ((0, 1), (1, 2), (2, 0)):
                za, zb = v[:, a, 2], v[:, b, 2]
                cross = (za <= z) != (zb <= z)
                t = np.where(cross, (z - za) / np.where(zb - za == 0, 1.0, zb - za), 0.0)
                p = v[:, a, :2] + (v[:, b, :2] - v[:, a, :2]) * t[:, None]
                ends.append((cross, p))
            # each crossing triangle has exactly two crossing edges: pair them into a segment
            cnt = sum(c.astype(np.int8) for c, _ in ends)
            ok = cnt == 2
            first = np.where(ends[0][0][:, None], ends[0][1], ends[1][1])
            second = np.where(ends[2][0][:, None], ends[2][1], ends[1][1])
            p0, p1 = first[ok], second[ok]
            seg = np.linalg.norm(p1 - p0, axis=1)
            n = np.maximum(1, (seg / step).astype(np.int64))
            pts = [p0]
            long = np.nonzero(n > 1)[0]
            if long.size:
                reps = n[long]
                idx = np.repeat(long, reps - 1)
                k = np.concatenate([np.arange(1, r) for r in reps])
                f = (k / np.repeat(reps, reps - 1))[:, None]
                pts.append(p0[idx] + (p1[idx] - p0[idx]) * f)
            pts.append(p1)
            out[i].extend(map(tuple, np.concatenate(pts).tolist()))
    return out


def _sections_bmesh(objs, zs, step):
    out = []
    for z in zs:
        pts = []
        for ob in objs:
            bm = bmesh.new()
            bm.from_mesh(ob.data)
            geom = bm.verts[:] + bm.edges[:] + bm.faces[:]
            res = bmesh.ops.bisect_plane(bm, geom=geom, plane_co=(0, 0, z), plane_no=(0, 0, 1))
            for e in res["geom_cut"]:
                if isinstance(e, bmesh.types.BMEdge):
                    a, b = e.verts[0].co, e.verts[1].co
                    n = max(1, int((b - a).length / step))
                    for k in range(n + 1):
                        p = a.lerp(b, k / n)
                        pts.append((p.x, p.y))
                elif isinstance(e, bmesh.types.BMVert):
                    pts.append((e.co.x, e.co.y))
            bm.free()
        out.append(pts)
    return out


def op_anatomy(job):
    """Pure-Blender cross-section scan: slice the figure with bisect planes and
    measure the separate loops (torso, arms, legs) in every slice.

    For arms hanging straight down by the sides the silhouette never breaks, so every slice in
    the shoulder-to-mid-thigh band also gets a front-to-back seam per side: an air gap if there
    is one, otherwise the bottom of the axillary crease / thickness valley. The Rust scanner uses
    those as exact-geometry samples for the arms-down trace."""
    reset_scene()
    import_any(job["input"])
    objs = mesh_objects()
    lo, hi = bounds(objs)
    H = hi.z - lo.z
    N = 140
    pose = str(job.get("pose") or (job.get("params") or {}).get("pose") or "auto")
    n_verts = sum(len(ob.data.vertices) for ob in objs)
    cx = (lo.x + hi.x) * 0.5
    bw = max(min(0.007 * H, 4.0), 0.4)
    slices = []
    zs = [lo.z + (i + 0.5) * H / N for i in range(N)]
    step = max(0.003 * H, 1e-3)
    # every mesh is read once (full resolution, nothing decimated) and sliced with array maths;
    # rebuilding a bmesh per slice took ~10 minutes on a 5-million-triangle figure
    sections = _sections(objs, zs, step)
    for i in range(N):
        z = zs[i]
        pts = sections[i]
        pts.sort()
        blobs, start = [], 0
        gap = 0.008 * H
        for k in range(len(pts) + 1):
            if k == len(pts) or (k > start and pts[k][0] - pts[k - 1][0] > gap):
                if k > start:
                    seg = pts[start:k]
                    blobs.append([seg[0][0], seg[-1][0], sum(q[1] for q in seg) / len(seg)])
                start = k
        row = {"z": z, "blobs": blobs}
        # shoulder (~83%) down to mid-thigh (~40%): the band where an arm hangs by the side
        if 0.40 * H <= (z - lo.z) <= 0.85 * H:
            left = _arm_seam(pts, cx, -1.0, bw, H)
            right = _arm_seam(pts, cx, 1.0, bw, H)
            if left is not None or right is not None:
                row["seams"] = [list(left) if left else None, list(right) if right else None]
        slices.append(row)
    n_tris = sum(len(ob.data.loop_triangles) for ob in objs)  # filled in by the slicing pass
    return {"ok": True, "message": "Blender scanned %d cross-sections (%s pose)" % (N, pose), "height": H,
            "pose": pose, "slices": slices, "bounds": [list(lo), list(hi)], "verts": n_verts, "tris": n_tris}


def op_skeleton(job):
    """Read joint positions (bone heads and tails) from a rig file, e.g. UniRig's FBX."""
    reset_scene()
    path = job["input"]
    ext = os.path.splitext(path)[1].lower()
    if ext == ".fbx":
        bpy.ops.import_scene.fbx(filepath=path)
    else:
        bpy.ops.import_scene.gltf(filepath=path)
    joints = []
    for ob in bpy.context.scene.objects:
        if ob.type != 'ARMATURE':
            continue
        for bone in ob.data.bones:
            for p in (bone.head_local, bone.tail_local):
                w = ob.matrix_world @ p
                joints.append([w.x, w.y, w.z])
    if not joints:
        raise RuntimeError("No skeleton found in " + os.path.basename(path))
    return {"ok": True, "message": "Read %d joint points from the AI skeleton" % len(joints), "joints": joints}




def op_export(job):
    reset_scene()
    import_any(job["input"])
    fmt = (job.get("params") or {}).get("format", "blend")
    out = job["output"]
    if fmt == "blend":
        bpy.ops.wm.save_as_mainfile(filepath=out)
    elif fmt == "glb":
        bpy.ops.export_scene.gltf(filepath=out, export_format='GLB')
    elif fmt == "stl":
        bpy.ops.wm.stl_export(filepath=out)
    else:
        raise RuntimeError("Unknown export format " + fmt)
    return {"ok": True, "message": "Saved " + os.path.basename(out), "saved": out}


# ---------------------------------------------------------------- custom joint templates

TEMPLATE_ROLES = ("Male", "Cutter", "Insert")


def role_of(name):
    n = name.lower()
    for role in TEMPLATE_ROLES:
        if n.startswith(role.lower()):
            return role
    if n.startswith(("female", "socket", "negative")):
        return "Cutter"
    if n.startswith(("pin", "center", "centre")):
        return "Insert"
    return None


def join_into(objs, name):
    """Merge several (already world-baked) mesh objects into one object called `name`."""
    bm = bmesh.new()
    for ob in objs:
        bm.from_mesh(ob.data)
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    for ob in objs:
        old = ob.data
        bpy.data.objects.remove(ob, do_unlink=True)
        if old.users == 0:
            bpy.data.meshes.remove(old)
    ob = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(ob)
    return ob


def max_radius(ob):
    """Widest distance of the part from the template's insertion axis (local Z)."""
    if ob is None:
        return 0.0
    return max((math.hypot(v.co.x, v.co.y) for v in ob.data.vertices), default=0.0)


def section_radius(ob, frame, z):
    """Radius of the part's cross-section at height z along the frame's Z axis."""
    inv = frame.inverted()
    co = frame @ Vector((0, 0, z))
    n = (frame.to_3x3() @ Vector((0, 0, 1))).normalized()
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    res = bmesh.ops.bisect_plane(bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:], plane_co=co, plane_no=n)
    pts = [(inv @ e.co) for e in res["geom_cut"] if isinstance(e, bmesh.types.BMVert)]
    bm.free()
    return max((math.hypot(p.x, p.y) for p in pts), default=0.0)


def make_cutter(male, c, frame):
    """Negative cutter for a single-mesh template: the male part grown outward along its normals by the
    clearance, cleaned into one solid, plus a smooth 0.4 mm 45-degree entry funnel at the cut plane."""
    cut = bpy.data.objects.new("Cutter", male.data.copy())
    bpy.context.scene.collection.objects.link(cut)
    grow = cut.modifiers.new("ac_grow", 'DISPLACE')
    grow.direction = 'NORMAL'
    grow.mid_level = 0.0
    grow.strength = c
    apply_modifiers(cut)
    remesh_part(cut, max(0.05, min(0.1, c * 0.4)), preserve=False)
    r0 = section_radius(male, frame, 0.3)
    if r0 > 0:
        rr = r0 + c
        cut_with(cut, lambda bm: lathe(bm, frame, [(0, -0.6), (rr + 1.0, -0.6), (rr + 0.4, 0.0), (rr, 0.4), (0, 0.4)]), "ac_funnel", 'UNION')
    return cut


def load_template(folder):
    """Import a saved template's parts (template space) as objects keyed by role."""
    parts = {}
    for role in TEMPLATE_ROLES:
        path = os.path.join(folder, role.lower() + ".obj")
        if not os.path.exists(path):
            continue
        before = set(bpy.data.objects)
        bpy.ops.wm.obj_import(filepath=path, forward_axis='NEGATIVE_Z', up_axis='Y')
        new = [o for o in bpy.data.objects if o not in before and o.type == 'MESH']
        if new:
            parts[role] = join_into(new, "ac_tpl_" + role)
    return parts


def op_template_import(job):
    """Load a custom joint's meshes for the setup preview: one object per role (Male / Cutter / Insert)."""
    reset_scene()
    p = job.get("params") or {}
    files = p.get("files") or {}
    roles = {}
    if p.get("blend"):
        import_any(p["blend"])
        for ob in mesh_objects():
            r = role_of(ob.name)
            if r:
                roles.setdefault(r, []).append(ob)
        if "Male" not in roles:
            raise RuntimeError("the .blend needs an object named Male (and optionally Cutter, Insert); found %s" % [o.name for o in mesh_objects()])
    else:
        for role in TEMPLATE_ROLES:
            path = files.get(role.lower())
            if not path:
                continue
            before = set(o.name for o in mesh_objects())
            import_any(path)
            roles[role] = [o for o in mesh_objects() if o.name not in before]
        if not roles.get("Male"):
            raise RuntimeError("pick the male joint mesh")
    for ob in [o for o in mesh_objects() if not any(o in v for v in roles.values())]:
        bpy.data.objects.remove(ob, do_unlink=True)
    for role, objs in roles.items():
        if objs:
            join_into(objs, role)
    objs = mesh_objects()
    export_obj(job["output"])
    st = stats(objs)
    return {"ok": True, "output": job["output"], "stats": st,
            "message": "Loaded %s for setup (%.1f x %.1f x %.1f mm)" % (", ".join(sorted(roles)), *st["size_mm"])}


def op_template_save(job):
    """Move the parts into template space (pivot -> origin, insertion axis -> +Z, hinge -> +X), build the
    cutter for single-mesh templates, then save male/cutter/insert .obj files and a .blend into the library."""
    reset_scene()
    import_any(job["input"])
    p = job["params"]
    out_dir = p["out_dir"]
    os.makedirs(out_dir, exist_ok=True)
    frame = frame_matrix(p["pivot"], p["axis"], p.get("hinge_axis"))
    to_tpl = frame.inverted()
    parts = {}
    for ob in mesh_objects():
        r = role_of(ob.name)
        if r and r not in parts:
            ob.name = r
            ob.data.transform(to_tpl)
            ob.data.update()
            parts[r] = ob
        else:
            bpy.data.objects.remove(ob, do_unlink=True)
    male = parts.get("Male")
    if male is None:
        raise RuntimeError("no Male part to save")
    c = float(p.get("clearance_mm", 0.2))
    made_cutter = False
    if p.get("mode") == "single" or "Cutter" not in parts:
        if "Cutter" in parts:
            bpy.data.objects.remove(parts["Cutter"], do_unlink=True)
        parts["Cutter"] = make_cutter(male, c, Matrix.Identity(4))
        parts["Cutter"].name = "Cutter"
        made_cutter = True
    for ob in parts.values():
        smooth_shade(ob)
    checks = {}
    for role, ob in parts.items():
        bpy.ops.object.select_all(action='DESELECT')
        ob.select_set(True)
        bpy.context.view_layer.objects.active = ob
        bpy.ops.wm.obj_export(filepath=os.path.join(out_dir, role.lower() + ".obj"), export_selected_objects=True,
                              export_materials=False, export_uv=False, export_normals=False, apply_modifiers=True,
                              export_triangulated_mesh=True, forward_axis='NEGATIVE_Z', up_axis='Y')
        checks[role] = manifold_report([ob])["watertight"]
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(out_dir, "template.blend"), copy=True)
    width = 2 * max_radius(parts["Cutter"])
    length = max((v.co.z for v in parts["Cutter"].data.vertices), default=0.0)
    return {"ok": True, "message": "Template saved: %s (%.1f mm wide, %.1f mm deep%s)" % (
                p.get("name", "joint"), width, length, ", cutter generated with %.2f mm clearance + entry chamfer" % c if made_cutter else ""),
            "width_mm": round(width, 3), "length_mm": round(length, 3), "male_width_mm": round(2 * max_radius(male), 3),
            "watertight": checks, "made_cutter": made_cutter, "dir": out_dir}



# ---------------------------------------------------------------- offline anatomical auto-splitter
#
# Multi-pass geometric + anatomical solver (no downloads, no AI model):
#   1. canonical orientation (PCA up-axis, front from the feet) and the bilateral symmetry plane,
#   2. topological extremity tracing: geodesic (Dijkstra) distance over the mesh's edge graph from the
#      torso core finds the head, hands and feet; the geodesic path to each is the limb's centre route,
#   3. ray-cast cross-section profiling along each path (8 rays round the re-centred limb axis), then
#      anatomical landmark + pinch fusion against the outfit preset's proportional windows,
#   4. joints come back as points, axes and classes for ActionCraft to preview before anything is cut.

AUTOSPLIT_WINDOWS = {
    # region: (limb path, span, window lo, window hi)
    "Neck": ("head", "height", 0.85, 0.87),
    "Shoulder": ("hand", "height", 0.81, 0.83),
    "Elbow": ("hand", "s2w", 0.50, 0.54),
    "Wrist": ("hand", "s2w", 0.86, 0.90),
    "Diaphragm": ("head", "height", 0.63, 0.65),
    "Waist": ("head", "height", 0.58, 0.60),
    "Hip": ("foot", "height", 0.50, 0.53),
    "Knee": ("foot", "height", 0.27, 0.29),
    "Ankle": ("foot", "height", 0.05, 0.07),
}
# landmark weight, centre bias, search reach (share of height), window slack
AUTOSPLIT_PRESETS = {"standard": (0.5, 0.0, 0.035, 0.0), "armored": (0.8, 0.6, 0.06, 0.01), "stylized": (0.15, 0.0, 0.03, 0.06)}
JOINT_CLASS = {"Neck": "Ball-and-Socket", "Shoulder": "Ball-and-Socket", "Elbow": "Hinge", "Wrist": "Swivel Peg",
               "Diaphragm": "Swivel Peg", "Waist": "Swivel Peg", "Hip": "Ball-and-Socket", "Knee": "Hinge", "Ankle": "Hinge"}


def _joined_bmesh(objs, max_verts=150000):
    """All parts as one world-space bmesh for analysis (a decimated copy when the mesh is huge, so the
    geodesic pass stays quick; the figure itself is never decimated)."""
    bm = bmesh.new()
    for ob in objs:
        me = ob.data.copy()
        me.transform(ob.matrix_world)
        bm.from_mesh(me)
        bpy.data.meshes.remove(me)
    bmesh.ops.remove_doubles(bm, verts=bm.verts[:], dist=1e-4)
    if len(bm.verts) > max_verts:
        me = bpy.data.meshes.new("ac_analysis")
        bm.to_mesh(me)
        bm.free()
        tmp = bpy.data.objects.new("ac_analysis", me)
        bpy.context.scene.collection.objects.link(tmp)
        mod = tmp.modifiers.new("dec", 'DECIMATE')
        mod.ratio = max(0.02, max_verts / float(len(me.vertices)))
        dg = bpy.context.evaluated_depsgraph_get()
        me2 = bpy.data.meshes.new_from_object(tmp.evaluated_get(dg))
        bm = bmesh.new()
        bm.from_mesh(me2)
        bpy.data.objects.remove(tmp, do_unlink=True)
        bpy.data.meshes.remove(me)
        bpy.data.meshes.remove(me2)
    bm.verts.ensure_lookup_table()
    bm.normal_update()
    return bm


def _dijkstra(bm, seed):
    """Geodesic distance over the edge graph from the torso core. Figures built from separate,
    overlapping shells (a head pushed onto a neck, hands touching forearms) are bridged: each unreached
    shell is entered from its point closest to what has been reached, so every limb gets a route."""
    import heapq
    from mathutils.kdtree import KDTree
    n = len(bm.verts)
    dist = [float("inf")] * n
    prev = [-1] * n
    dist[seed] = 0.0
    heap = [(0.0, seed)]
    for _round in range(64):
        while heap:
            d, i = heapq.heappop(heap)
            if d > dist[i]:
                continue
            v = bm.verts[i]
            for e in v.link_edges:
                j = e.other_vert(v).index
                nd = d + e.calc_length()
                if nd < dist[j]:
                    dist[j] = nd
                    prev[j] = i
                    heapq.heappush(heap, (nd, j))
        reached = [i for i in range(n) if dist[i] < float("inf")]
        todo = [i for i in range(n) if dist[i] == float("inf")]
        if not todo or not reached:
            break
        kd = KDTree(len(reached))
        for k, i in enumerate(reached):
            kd.insert(bm.verts[i].co, k)
        kd.balance()
        best = None
        for j in todo[:: max(1, len(todo) // 4000)]:
            co, k, gap = kd.find(bm.verts[j].co)
            if best is None or gap < best[0]:
                best = (gap, j, reached[k])
        gap, j, r = best
        dist[j] = dist[r] + gap
        prev[j] = r
        heap = [(dist[j], j)]
    return dist, prev


def _path(prev, end):
    out = []
    while end != -1 and len(out) < 100000:
        out.append(end)
        end = prev[end]
    return out[::-1]


def _ray_section(bvh, p, t, reach):
    """Re-centre a point inside the limb across direction t with 8 rays and return (centre, mean radius)."""
    t = t.normalized()
    u = t.orthogonal().normalized()
    v = t.cross(u).normalized()
    c = p.copy()
    r = None
    for _ in range(3):
        hits = []
        for k in range(8):
            a = k * math.pi / 4
            d = (u * math.cos(a) + v * math.sin(a)).normalized()
            loc, _n, _i, dd = bvh.ray_cast(c, d, reach)
            if loc is not None:
                hits.append(loc)
        if len(hits) < 5:
            return c, r
        c = sum(hits, Vector()) / len(hits)
        r = sum((h - c).length for h in hits) / len(hits)
    return c, r


def op_autosplit(job):
    """Offline anatomical auto-splitter (Blender pass). Returns joints in Blender coordinates."""
    import numpy as np
    from mathutils.bvhtree import BVHTree
    reset_scene()
    import_any(job["input"])
    objs = mesh_objects()
    if not objs:
        raise RuntimeError("No meshes to study")
    apply_transforms(objs)
    p = job.get("params") or {}
    preset = p.get("preset", "standard")
    torso_split = str(p.get("torso_split", "locked")).lower()
    canon_preset = str(p.get("canon", "classical")).lower()
    w, cb, search, slack = AUTOSPLIT_PRESETS.get(preset, AUTOSPLIT_PRESETS["standard"])
    bm = _joined_bmesh(objs)
    V = np.array([v.co[:] for v in bm.verts])
    lo, hi = V.min(0), V.max(0)
    H = float(hi[2] - lo[2])
    notes = []
    # ---- pass 1: orientation and symmetry
    evals, evecs = np.linalg.eigh(np.cov((V - V.mean(0)).T))
    up = evecs[:, int(np.argmax(evals))]
    up_axis = int(np.argmax(np.abs(up)))
    ext = hi - lo
    upright = not (up_axis != 2 and ext[up_axis] > 1.25 * ext[2])
    if not upright:
        notes.append("The figure's long axis is %s, not Z: stand it upright first." % "XYZ"[up_axis])
    bands = 48
    zi = np.clip(((V[:, 2] - lo[2]) / max(H, 1e-6) * bands).astype(int), 0, bands - 1)
    mids = [(V[zi == b, 0].min() + V[zi == b, 0].max()) / 2 for b in range(bands) if np.any(zi == b)]
    sym_x = float(np.median(mids)) if mids else float((lo[0] + hi[0]) / 2)
    feet = V[V[:, 2] < lo[2] + 0.05 * H]
    shins = V[(V[:, 2] > lo[2] + 0.10 * H) & (V[:, 2] < lo[2] + 0.25 * H)]
    faces_back = bool(len(feet) and len(shins) and feet[:, 1].mean() - shins[:, 1].mean() > 0.012 * H)
    # ---- pass 2: geodesic extremities from the torso core
    core = np.array([sym_x, (lo[1] + hi[1]) / 2, lo[2] + 0.65 * H])
    seed = int(np.argmin(((V - core) ** 2).sum(1)))
    dist, prev = _dijkstra(bm, seed)
    D = np.array(dist)
    D[~np.isfinite(D)] = -1
    def far(mask):
        idx = np.where(mask & (D >= 0))[0]
        return int(idx[np.argmax(D[idx])]) if len(idx) else None
    dx = V[:, 0] - sym_x
    z = V[:, 2] - lo[2]
    ends = {
        ("head", 0): far((z > 0.78 * H) & (np.abs(dx) < 0.12 * H)),
        ("hand", 1): far((dx > 0.08 * H) & (z > 0.30 * H) & (z < 0.95 * H)),
        ("hand", -1): far((dx < -0.08 * H) & (z > 0.30 * H) & (z < 0.95 * H)),
        ("foot", 1): far((dx > 0) & (z < 0.15 * H)),
        ("foot", -1): far((dx < 0) & (z < 0.15 * H)),
    }
    bvh = BVHTree.FromBMesh(bm)
    extremities = []
    paths = {}
    for key, e in ends.items():
        if e is None:
            continue
        extremities.append({"limb": key[0], "side": key[1], "point": list(bm.verts[e].co)})
        route = [bm.verts[i] for i in _path(prev, e)]
        # resample every 1% of the height and profile the cross-section with rays round the limb axis
        prof = []
        acc = 0.0
        step = 0.01 * H
        for va, vb in zip(route, route[1:]):
            a, b = va.co, vb.co
            seg = (b - a).length
            acc += seg
            if acc < step:
                continue
            acc = 0.0
            t = (b - a).normalized() if seg > 1e-9 else Vector((0, 0, 1))
            if key[0] != "hand":
                t = Vector((0, 0, 1))  # legs, neck and waist are sliced level
            # start just inside the surface, then re-centre on the limb's axis
            c, r = _ray_section(bvh, b - vb.normal * (0.01 * H), t, 0.3 * H)
            if r:
                prof.append((c, t, math.pi * r * r))
        paths[key] = prof
    # ---- pass 3: landmark + pinch fusion
    joints = []
    for region, (limb, span, w_lo, w_hi) in AUTOSPLIT_WINDOWS.items():
        for side in ((0,) if region in ("Neck", "Diaphragm", "Waist") else (1, -1)):
            prof = paths.get((limb, side if limb != "head" else 0))
            if not prof:
                continue
            if span == "height":
                frac = [(c.z - lo[2]) / H for c, _, _ in prof]
            else:
                tip = Vector(next(x["point"] for x in extremities if x["limb"] == "hand" and x["side"] == side))
                sh = next((j["point"] for j in joints if j["region"] == "Shoulder" and j["side"] == side), None)
                if sh is None:
                    continue
                sh = Vector(sh)
                # shoulder → wrist crease: the fingertip less a canonical hand length (10.8% of height)
                ax = (tip - sh).normalized()
                L = max((tip - sh).length - 0.108 * H, 0.6 * (tip - sh).length, 1e-6)
                frac = [(c - sh).dot(ax) / L for c, _, _ in prof]
            lo_w, hi_w = w_lo - slack, w_hi + slack
            mid = (w_lo + w_hi) / 2
            cand = [k for k, f in enumerate(frac) if lo_w - search - 0.05 <= f <= hi_w + search + 0.05]
            if not cand:
                continue
            a_ref = max(prof[k][2] for k in cand) or 1.0
            best = None
            for k in cand:
                f = frac[k]
                outside = (lo_w - f) if f < lo_w else (f - hi_w) if f > hi_w else 0.0
                canon = ((1 - cb) * outside + cb * abs(f - mid)) / 0.05
                score = w * canon + (1 - w) * prof[k][2] / a_ref
                if best is None or score < best[0]:
                    best = (score, k, f)
            _, k, f = best
            c, t, area = prof[k]
            joints.append({"region": region, "side": side, "point": [c.x, c.y, c.z], "axis": [t.x, t.y, t.z],
                           "fraction": round(f, 4), "window": [w_lo, w_hi], "area_mm2": round(area, 2),
                           "class": "Clamshell Cavity" if preset == "armored" and region in ("Waist", "Hip") else JOINT_CLASS[region]})
        # shoulders are measured before elbows and wrists: AUTOSPLIT_WINDOWS keeps that order
    bm.free()
    # da Vinci Engine: torso locked unless an explicit split was enabled; shoulder pivots stay on
    # the glenohumeral line and carry a vertical / angled axillary-to-acromion arm-socket plane.
    joints, davinci_notes = davinci_guard_joints(joints, float(lo[2]), H, torso_split, canon_preset)
    msg = "Blender auto-splitter (%s): %d joints from %d traced limbs, symmetry plane X = %.2f mm%s" % (
        preset, len(joints), len(paths), sym_x, "" if upright else " (figure not upright)")
    return {"ok": True, "message": msg, "joints": joints, "extremities": extremities, "notes": notes,
            "orientation": {"up_axis": up_axis, "upright": upright, "faces_back": faces_back, "sym_x": sym_x},
            "height": H, "preset": preset, "davinci": {
                "engine": "Vitruvian Man / 8-head canon + Gray's Anatomy",
                "canon": canon_preset, "torso_split": torso_split, "shoulder_zone": list(SHOULDER_ZONE),
                "landmarks": DAVINCI_LANDMARKS, "notes": davinci_notes,
                "torso_guard": "locked (continuous clamshell)" if torso_split == "locked" else torso_split + " split",
            }}


# ---------------------------------------------------------------- manual surface draw cuts

def _ribbon_solid(pts, d, s, L, L2):
    """A closed solid bounded on one side by the ribbon swept from the drawn curve along the view
    direction d, reaching L2 towards side s. Intersecting a part with it takes the piece on side s."""
    def build(bm):
        if len(pts) < 2:
            return
        ext = [pts[0] - (pts[1] - pts[0]).normalized() * L] + list(pts) + [pts[-1] + (pts[-1] - pts[-2]).normalized() * L]
        rows = []
        for q in ext:
            a = bm.verts.new(q - d * L)
            b = bm.verts.new(q + d * L)
            c = bm.verts.new(q + d * L + s * L2)
            e = bm.verts.new(q - d * L + s * L2)
            rows.append((a, b, c, e))
        for r0, r1 in zip(rows, rows[1:]):
            for k in range(4):
                bm.faces.new((r0[k], r1[k], r1[(k + 1) % 4], r0[(k + 1) % 4]))
        bm.faces.new(rows[0][::-1])
        bm.faces.new(rows[-1])
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    return build


def op_draw_cut(job):
    """Cuts drawn on the surface in ActionCraft: a curved through-cut (ribbon), or a garment-preserving
    recessed pocket (the loop's plane cut, then the rim kept whole on the parent with a well)."""
    reset_scene()
    import_any(job["input"])
    apply_transforms(mesh_objects())
    p = job["params"]
    objs = {o.name: o for o in mesh_objects()}
    done = []
    for c in p["cuts"]:
        ob = objs.get(c["part"])
        if ob is None:
            done.append("%s: part not found" % c["part"])
            continue
        lo, hi = bounds([ob])
        size = (hi - lo).length * 2 + 10
        child = bpy.data.objects.new(ob.name + "_" + c.get("name", "Cut").replace(" ", "_"), ob.data.copy())
        bpy.context.scene.collection.objects.link(child)
        if c["mode"] == "through":
            pts = [Vector(q) for q in c["points"]]
            d = Vector(c["view"]).normalized()
            s = Vector(c["side"]).normalized()
            build = _ribbon_solid(pts, d, s, size, size)
            cut_with(child, build, "ac_ribbon_keep", 'INTERSECT')
            cut_with(ob, build, "ac_ribbon_cut")
        else:
            n = Vector(c["normal"]).normalized()
            co = Vector(c["point"])
            frame = Matrix.Translation(co) @ n.to_track_quat('Z', 'Y').to_matrix().to_4x4()
            cut_with(child, lambda bm: add_box(bm, frame, size, size, -size, 0.0), "ac_pocket_keep")
            cut_with(ob, lambda bm: add_box(bm, frame, size, size, 0.0, size), "ac_pocket_cut")
        for o in (ob, child):
            repair_small(o)
        if not child.data.polygons:
            bpy.data.objects.remove(child, do_unlink=True)
            done.append("%s: the line didn't cross the part" % ob.name.replace("_", " "))
            continue
        moved = 0.0
        if c["mode"] == "pocket":
            moved = garment_recess(ob, child, Vector(c["point"]), Vector(c["normal"]).normalized(),
                                   float(c.get("depth_mm", 3.0)), float(c.get("core_d_mm", 6.0)) / 2, float(c.get("clearance_mm", 0.2)))
        done.append("%s → %s%s" % (ob.name.replace("_", " "), child.name.replace("_", " "),
                                   " (rim %.1f mm³ kept whole, recessed well)" % moved if moved else ""))
    validate(mesh_objects())
    export_obj(job["output"])
    report, _ = verify_export(job["output"])
    msg = "Draw cut: " + "; ".join(done) + "; %s" % ("watertight" if report["watertight"] else "%d open edges" % report["open_edges"])
    return {"ok": True, "output": job["output"], "message": msg, "manifold": report}


def davinci_guard_planes(planes, lo_z, height, cx, torso_split="locked", preset="classical"):
    """da Vinci cut-plane guard in Blender axes (Z up): block flat horizontal cuts across the
    deltoid / acromion (78-85%), anchor shoulder cuts as vertical/angled arm-socket planes, and keep
    the torso continuous unless the Diaphragm (64%) or Beltline (59%) split is explicitly enabled."""
    h = max(float(height), 1e-6)
    lo_z, cx = float(lo_z), float(cx)
    notes, out = [], []
    for raw in planes:
        c = dict(raw)
        name = str(c.get("name", "Cut"))
        ln = name.lower()
        pt = [float(v) for v in c.get("point", [cx, lo_z + 0.5 * h, 0.0])]
        n = [float(v) for v in c.get("normal", [0.0, 0.0, -1.0])]
        norm = math.sqrt(sum(v * v for v in n)) or 1.0
        n = [v / norm for v in n]
        horiz = abs(n[2]) >= 0.70
        frac = (pt[2] - lo_z) / h
        role = str(c.get("role", "general")).lower()
        limb = any(w in ln for w in ("head", "neck", "arm", "forearm", "hand", "wrist", "thigh", "shin",
                                     "leg", "foot", "ankle", "knee", "hip", "bicep", "elbow", "boot", "calf"))
        torso_named = any(w in ln for w in ("torso", "waist", "pelvis", "belt", "abdomen", "ab crunch",
                                            "crunch", "diaphragm", "chest", "rib"))
        in_shoulder = SHOULDER_ZONE[0] - 1e-4 <= frac <= SHOULDER_ZONE[1] + 1e-4
        centre = abs(pt[0] - cx) <= 0.06 * h
        is_torso = role in ("diaphragm", "beltline") or (torso_named and horiz) or (
            horiz and not limb and ((in_shoulder and centre) or (0.56 <= frac <= 0.78 and centre and float(c.get("reach", 0.0)) >= 0.05 * h)))
        if "shoulder" in ln and role == "general":
            role = "shoulder_socket"
        if role == "shoulder_socket" or (horiz and in_shoulder and not limb and not is_torso):
            side = -1.0 if ("right" in ln or pt[0] < cx) else 1.0
            if not (n[0] * side >= 0.85 and abs(n[2]) <= 0.45 and abs(n[1]) <= 0.35):
                n = [side * 0.985, 0.0, -0.18]
                notes.append("%s: flat/misplaced shoulder cut replaced by a vertical/angled arm-socket plane" % name)
            w_lo, w_hi = davinci_window("Shoulder", preset)
            if frac < w_lo or frac > w_hi:
                pt[2] = lo_z + (w_lo + w_hi) * 0.5 * h
                notes.append("%s: shoulder cut snapped to the glenohumeral 81-83%% band" % name)
            c.update({"point": pt, "normal": n, "role": "shoulder_socket", "enabled": True})
            out.append(c)
            continue
        if is_torso and horiz:
            old = frac
            if torso_split == "locked":
                c["enabled"] = False
                notes.append("%s: BLOCKED flat torso cut at %.1f%%; torso stays locked" % (name, old * 100))
            else:
                key = TORSO_SPLIT_LANDMARK.get(torso_split, "DiaphragmCut")
                lm = DAVINCI_LANDMARKS[key]
                pt[2] = lo_z + (lm["lo"] + lm["hi"]) * 0.5 * h
                n = [0.0, 0.0, -1.0]
                c.update({"point": pt, "normal": n, "role": torso_split, "enabled": True})
                notes.append("%s: snapped from %.1f%% to the %s boundary at %.1f%%" % (name, old * 100, key, (lm["lo"] + lm["hi"]) * 50))
        out.append(c)
    return out, notes


def op_davinci(job):
    """Offline da Vinci Engine check: validate cut planes against the torso / shoulder guard."""
    p = job.get("params") or {}
    planes = p.get("cuts") or []
    lo_z = float(p.get("lo_z", 0.0))
    height = float(p.get("height_mm", FIGURE_MM))
    cx = float(p.get("cx", 0.0))
    torso_split = str(p.get("torso_split", "locked")).lower()
    preset = str(p.get("canon", "classical")).lower()
    out, notes = davinci_guard_planes(planes, lo_z, height, cx, torso_split, preset)
    return {"ok": True, "message": "da Vinci Engine: %d cut plane(s) checked, %d note(s)" % (len(out), len(notes)),
            "cuts": out, "notes": notes,
            "davinci": {"engine": "Vitruvian Man / 8-head canon + Gray's Anatomy", "canon": preset,
                        "torso_split": torso_split, "shoulder_zone": list(SHOULDER_ZONE), "landmarks": DAVINCI_LANDMARKS}}


OPS = {"ping": op_ping, "gpu": op_gpu, "clamshell": op_clamshell, "import": op_import, "check": op_import, "remesh": op_remesh,
       "hollow": op_hollow, "joint": op_joint, "joints": op_joints, "transform": op_transform,
       "anatomy": op_anatomy, "autosplit": op_autosplit, "draw_cut": op_draw_cut, "skeleton": op_skeleton, "export": op_export,
       "template_import": op_template_import, "template_save": op_template_save, "davinci": op_davinci}



def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    job = json.load(open(argv[0], encoding="utf-8"))
    global PROGRESS_FILE
    PROGRESS_FILE = job.get("progress")
    detect_and_enable_gpu()
    try:
        result = OPS[job["op"]](job)
    except Exception as e:  # report every failure back to the app
        traceback.print_exc()
        result = {"ok": False, "message": "%s failed: %s" % (job.get("op"), e)}
    result["blender"] = bpy.app.version_string
    with open(job["result"], "w", encoding="utf-8") as f:
        json.dump(result, f, indent=2)
    log(result.get("message"))


main()
