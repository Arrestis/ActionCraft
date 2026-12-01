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


def log(*a):
    print("[ActionCraft]", *a, flush=True)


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


def frame_matrix(point, normal):
    n = Vector(normal).normalized()
    rot = n.to_track_quat('Z', 'Y').to_matrix().to_4x4()
    return Matrix.Translation(Vector(point)) @ rot


def add_cyl(bm, frame, r, z0, z1, segs=48, axis='Z'):
    depth = max(z1 - z0, 0.01)
    local = Matrix.Translation((0, 0, (z0 + z1) / 2))
    if axis == 'X':
        local = local @ Matrix.Rotation(math.pi / 2, 4, 'Y')
    bmesh.ops.create_cone(bm, cap_ends=True, cap_tris=False, segments=segs,
                          radius1=r, radius2=r, depth=depth, matrix=frame @ local)


def add_sphere(bm, frame, r, z):
    bmesh.ops.create_uvsphere(bm, u_segments=40, v_segments=20, radius=r,
                              matrix=frame @ Matrix.Translation((0, 0, z)))


def add_box(bm, frame, sx, sy, z0, z1):
    m = frame @ Matrix.Translation((0, 0, (z0 + z1) / 2)) @ Matrix.Diagonal((sx, sy, z1 - z0, 1.0))
    bmesh.ops.create_cube(bm, size=1.0, matrix=m)


def joint_shapes(kind, frame, d, length, c, pin_d):
    """Return (positive builder, negative builder, pin builder or None)."""
    r = d / 2.0
    L = length

    def peg(grow):
        def b(bm):
            if kind in ("peg", "swivel"):
                # universal / stepped swivel peg: shaft plus a retaining step at the tip
                add_cyl(bm, frame, r + grow, -1.0, L + grow)
                add_cyl(bm, frame, r * 1.35 + grow, L - 1.4 - grow, L + grow)
            elif kind == "ball":
                add_cyl(bm, frame, r * 0.55 + grow, -1.0, L * 0.6)
                add_sphere(bm, frame, r + grow, L * 0.6)
            elif kind == "swivelhinge":
                # swivel-hinge shoulder: stepped swivel shaft, then a hinge disc on a pin
                add_cyl(bm, frame, r * 0.8 + grow, -1.0, L * 0.55)
                add_cyl(bm, frame, r * 1.1 + grow, L * 0.55 - 1.2 - grow, L * 0.55 + grow)
                add_cyl(bm, frame, r * 1.05 + grow, L * 0.55 + r * 0.2 - grow, L * 0.55 + r * 0.2 + d * 0.8 + grow, axis='X')
            elif kind == "tbar":
                add_cyl(bm, frame, r * 0.6 + grow, -1.0, L)
                add_cyl(bm, frame, r * 0.75 + grow, L - r * 0.75 - grow, L + r * 0.75 + grow, axis='X')
            elif kind == "hinge":
                # pinned clevis-and-disc hinge: a flat tab ending in a round disc
                add_box(bm, frame, d + 2 * grow, d * 1.6 + 2 * grow, -1.0, L * 0.6 + grow)
                m = frame @ Matrix.Translation((0, 0, L * 0.6)) @ Matrix.Rotation(math.pi / 2, 4, 'Y')
                bmesh.ops.create_cone(bm, cap_ends=True, segments=40, radius1=d * 0.8 + grow, radius2=d * 0.8 + grow,
                                      depth=d + 2 * grow, matrix=m)
        return b

    pin = None
    if kind in ("hinge", "swivelhinge"):
        pin_z = L * 0.6 if kind == "hinge" else L * 0.55 + r * 0.2 + d * 0.4

        def pin(bm):
            m = frame @ Matrix.Translation((0, 0, pin_z)) @ Matrix.Rotation(math.pi / 2, 4, 'Y')
            bmesh.ops.create_cone(bm, cap_ends=True, segments=32, radius1=pin_d / 2, radius2=pin_d / 2,
                                  depth=d * 6, matrix=m)
    if kind == "tbar":
        # T-bar sockets need a slot so the bar can drop in from the front.
        base = peg(c)

        def neg(bm):
            base(bm)
            add_box(bm, frame, r * 1.5 + 2 * c, r * 8, L - r * 0.75 - c, L + r * 0.75 + c)
        return peg(0.0), neg, pin
    return peg(0.0), peg(c), pin


def boolean(target, cutter, op):
    mod = target.modifiers.new("ac_bool", 'BOOLEAN')
    mod.operation = op
    mod.object = cutter
    try:
        mod.solver = 'EXACT'
    except Exception:
        pass
    apply_modifiers(target)


# ---------------------------------------------------------------- operations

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


def op_remesh(job):
    reset_scene()
    import_any(job["input"])
    p = job.get("params") or {}
    voxel = float(p.get("voxel_mm", 0.5))
    only = set(p.get("parts") or [])
    for ob in mesh_objects():
        if only and ob.name not in only:
            continue
        mod = ob.modifiers.new("ac_remesh", 'REMESH')
        mod.mode = 'VOXEL'
        mod.voxel_size = voxel
        mod.use_smooth_shade = False
        apply_modifiers(ob)
    objs = mesh_objects()
    report = manifold_report(objs)
    export_obj(job["output"])
    return {"ok": True, "output": job["output"], "manifold": report, "stats": stats(objs),
            "message": "Remeshed at %.2f mm voxels: %d faces, %s" % (
                voxel, stats(objs)["faces"], "watertight" if report["watertight"] else "still has open edges")}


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


def build_joint(p, by_name):
    a = by_name.get(p["part_a"])
    b = by_name.get(p["part_b"])
    if a is None or b is None:
        raise RuntimeError("Could not find parts %r / %r (have %s)" % (p["part_a"], p["part_b"], list(by_name)))
    frame = frame_matrix(p["point"], p["normal"])
    pos, neg, pin = joint_shapes(p["kind"], frame, float(p["diameter_mm"]), float(p["length_mm"]),
                                 float(p["clearance_mm"]), float(p.get("pin_mm", 1.5)))
    t_pos = tool_object("ac_pos", pos)
    t_neg = tool_object("ac_neg", neg)
    boolean(a, t_pos, 'UNION')
    boolean(b, t_neg, 'DIFFERENCE')
    if pin is not None:
        t_pin = tool_object("ac_pin", pin)
        boolean(a, t_pin, 'DIFFERENCE')
        boolean(b, t_pin, 'DIFFERENCE')
        bpy.data.objects.remove(t_pin, do_unlink=True)
    bpy.data.objects.remove(t_pos, do_unlink=True)
    bpy.data.objects.remove(t_neg, do_unlink=True)
    return a.name, b.name


def op_joint(job):
    reset_scene()
    import_any(job["input"])
    apply_transforms(mesh_objects())
    p = job["params"]
    a, b = build_joint(p, {o.name: o for o in mesh_objects()})
    objs = mesh_objects()
    report = manifold_report(objs)
    export_obj(job["output"])
    return {"ok": True, "output": job["output"], "manifold": report,
            "message": "%s joint built: %s gets the peg, %s gets a %.2f mm clearance socket" % (
                p["kind"], a, b, float(p["clearance_mm"]))}


def op_joints(job):
    """Build many joints in one Blender run (Apply All Suggested Cuts & Joints)."""
    reset_scene()
    import_any(job["input"])
    apply_transforms(mesh_objects())
    done, failed = 0, []
    for p in job["params"]["joints"]:
        try:
            build_joint(p, {o.name: o for o in mesh_objects()})
            done += 1
        except Exception as e:
            failed.append("%s: %s" % (p.get("label", p["part_b"]), e))
    objs = mesh_objects()
    report = manifold_report(objs)
    export_obj(job["output"])
    msg = "Built %d joint(s) in Blender" % done
    if failed:
        msg += "; %d failed (%s)" % (len(failed), "; ".join(failed[:3]))
    return {"ok": True, "output": job["output"], "manifold": report, "message": msg, "failed": failed}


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


def op_anatomy(job):
    """Pure-Blender cross-section scan: slice the figure with bisect planes and
    measure the separate loops (torso, arms, legs) in every slice."""
    reset_scene()
    import_any(job["input"])
    objs = mesh_objects()
    lo, hi = bounds(objs)
    H = hi.z - lo.z
    N = 140
    slices = []
    for i in range(N):
        z = lo.z + (i + 0.5) * H / N
        pts = []
        for ob in objs:
            bm = bmesh.new()
            bm.from_mesh(ob.data)
            geom = bm.verts[:] + bm.edges[:] + bm.faces[:]
            res = bmesh.ops.bisect_plane(bm, geom=geom, plane_co=(0, 0, z), plane_no=(0, 0, 1))
            step = max(0.003 * H, 1e-3)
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
        pts.sort()
        blobs, start = [], 0
        gap = 0.008 * H
        for k in range(len(pts) + 1):
            if k == len(pts) or (k > start and pts[k][0] - pts[k - 1][0] > gap):
                if k > start:
                    seg = pts[start:k]
                    blobs.append([seg[0][0], seg[-1][0], sum(q[1] for q in seg) / len(seg)])
                start = k
        slices.append({"z": z, "blobs": blobs})
    return {"ok": True, "message": "Blender scanned %d cross-sections" % N, "height": H,
            "slices": slices, "bounds": [list(lo), list(hi)]}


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


OPS = {"ping": op_ping, "import": op_import, "check": op_import, "remesh": op_remesh,
       "hollow": op_hollow, "joint": op_joint, "joints": op_joints, "transform": op_transform,
       "anatomy": op_anatomy, "skeleton": op_skeleton, "export": op_export}



def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    job = json.load(open(argv[0], encoding="utf-8"))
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
