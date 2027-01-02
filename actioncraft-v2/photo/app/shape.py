# ActionCraft V2. Copyright (C) 2026-2027 Arrestis and contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Cut-outs, the no-graphics-card carving engine and export.

Working frame: x = right as you look at the front, y = depth (front is -y), z = up.
A view called "left" is a side photo with the subject facing the left of the picture.
"""
import numpy as np
from PIL import Image, ImageOps
from scipy import ndimage as ndi
from skimage import measure
import trimesh

_session = None


def _ai_cutout(img):
    global _session
    from rembg import new_session, remove
    if _session is None:
        _session = new_session("u2net")
    return remove(img.convert("RGB"), session=_session).convert("RGBA")


def _plain_cutout(img, tol):
    """Remove a plain background by flooding in from the edges. None if it isn't plain."""
    a = np.asarray(img.convert("RGB")).astype(np.float32)
    edge = np.concatenate([a[0], a[-1], a[:, 0], a[:, -1]])
    bg = np.median(edge, 0)
    near = np.abs(edge - bg).max(1) < tol
    if near.mean() < 0.85:
        return None
    like = np.abs(a - bg).max(2) < tol
    lab, _ = ndi.label(like)
    ids = np.unique(np.concatenate([lab[0], lab[-1], lab[:, 0], lab[:, -1]]))
    mask = ~np.isin(lab, ids[ids > 0])
    return Image.fromarray(np.dstack([a.astype(np.uint8), mask.astype(np.uint8) * 255]), "RGBA")


def cutout(img, mode="auto", tol=24):
    """Return an RGBA picture with a clear background, plus how it was done."""
    img = ImageOps.exif_transpose(img).convert("RGBA")
    img.thumbnail((4096, 4096), Image.LANCZOS)   # sections.py uses every pixel it can get
    alpha = np.asarray(img)[..., 3]
    how = "already transparent"
    if (alpha < 128).mean() < 0.01:
        out = None
        if mode in ("auto", "plain"):
            out, how = _plain_cutout(img, tol), "plain background removed"
            if out is None and mode == "plain":
                raise ValueError("That background isn't one plain colour. Use the Photo setting for it.")
        if out is None:
            out, how = _ai_cutout(img), "photo background removed"
        img = out
    a = np.array(img)
    m = a[..., 3] > 127
    m = ndi.binary_opening(m, iterations=1)
    lab, n = ndi.label(m)
    if n == 0:
        raise ValueError("No subject found in that picture.")
    size = np.bincount(lab.ravel())
    size[0] = 0
    keep = np.isin(lab, np.nonzero(size >= size.max() * 0.02)[0])
    if keep.sum() < 400:
        raise ValueError("The subject in that picture is too small.")
    a[..., 3] = np.where(keep, a[..., 3], 0)
    ys, xs = np.nonzero(keep)
    img = Image.fromarray(a, "RGBA").crop((xs.min(), ys.min(), xs.max() + 1, ys.max() + 1))
    return img, how


def _even_cutout(img):
    """Cut out a view from a very even background, telling white cloth from a white page. Else None."""
    a = np.asarray(img.convert("RGB")).astype(np.float32)
    rim = np.concatenate([a[:3].reshape(-1, 3), a[:, :2].reshape(-1, 3), a[:, -2:].reshape(-1, 3)])
    bg = np.median(rim, 0)
    off = np.abs(rim - bg).max(1)
    if np.quantile(off, .97) > 5:
        return None
    a = ndi.gaussian_filter(a, (.7, .7, 0))
    like = np.abs(a - bg).max(2) < 7
    # background is what joins the top and sides; a picture cut off at the bottom keeps its clothes
    like = ndi.binary_opening(like, iterations=2)
    lab, _ = ndi.label(like)
    ids = np.unique(np.concatenate([lab[0], lab[:, 0], lab[:, -1]]))
    m = ~np.isin(lab, ids[ids > 0])
    m = ndi.binary_fill_holes(ndi.binary_opening(m, iterations=2))
    lab, n = ndi.label(m)
    if not n:
        return None
    m = lab == 1 + np.argmax(np.bincount(lab.ravel())[1:])
    m = ndi.binary_erosion(m, iterations=2)
    ys, xs = np.nonzero(m)
    if len(ys) < 400:
        return None
    out = Image.fromarray(np.dstack([np.asarray(img.convert("RGB")), m.astype(np.uint8) * 255]), "RGBA")
    return out.crop((xs.min(), ys.min(), xs.max() + 1, ys.max() + 1))


def _panel_cutout(img, bust=False):
    """One panel: the photo remover finds the subject, and the plain wall tidies its edge."""
    got = _ai_cutout(img)
    m = np.asarray(got)[..., 3] > 110
    a = np.asarray(img.convert("RGB")).astype(np.float32)
    # a picture cut off at the chest: the remover can drop the shoulders, the plain wall shows them
    h, w = m.shape
    y, x = np.mgrid[0:h, 0:w]
    y, x = y / h - .5, x / w - .5
    terms = np.stack([np.ones_like(x), x, y], -1)
    wall = ~ndi.binary_dilation(m, iterations=max(4, h // 50))
    if m.any():
        wall[int(np.nonzero(m.any(1))[0][-1] * .8):] = False    # start beside the hair, above any shoulders
    for _ in range(4 if bust else 0):
        if wall.sum() < 500:
            break
        k = [np.linalg.lstsq(terms[wall][::7], a[..., c][wall][::7], rcond=None)[0] for c in range(3)]
        off = np.abs(a - np.stack([terms @ q for q in k], -1)).max(2)
        wall = (off < 14) & ~m
    if bust and wall.sum() >= 500:
        body = ndi.binary_fill_holes(ndi.binary_closing(ndi.binary_opening(off > 26, iterations=1), iterations=2) | m)
        if body[-3:].any(0).mean() > .35 and body.mean() < .85:
            # shiny cloth can match the wall in a thin band, so join hair and shoulders across it
            q, n = ndi.label(body)
            size = np.bincount(q.ravel())
            size[0] = 0
            big = np.nonzero(size > .04 * body.sum())[0]
            body = np.isin(q, big)
            if len(big) > 1:
                r = max(4, h // 60)
                body = ndi.binary_closing(np.pad(body, r, mode="edge"), iterations=r)[r:-r, r:-r]
            m = ndi.binary_fill_holes(body) | m
    lab, n = ndi.label(ndi.binary_opening(m, iterations=1))
    if not n:
        raise ValueError("No subject found in one of the views.")
    m = ndi.binary_fill_holes(lab == 1 + np.argmax(np.bincount(lab.ravel())[1:])) & ndi.binary_dilation(m, iterations=2)
    ys, xs = np.nonzero(m)
    out = Image.fromarray(np.dstack([a.astype(np.uint8), m.astype(np.uint8) * 255]), "RGBA")
    return out.crop((xs.min(), ys.min(), xs.max() + 1, ys.max() + 1))


def _own(img):
    """The biggest piece of a picture whose background is already clear, cropped. None if it has a background."""
    a = np.array(img.convert("RGBA"))
    if (a[..., 3] < 128).mean() < .01:
        return None
    lab, n = ndi.label(a[..., 3] > 127)
    if not n:
        raise ValueError("No subject found in one of the views.")
    m = lab == 1 + np.argmax(np.bincount(lab.ravel())[1:])
    a[..., 3] = np.where(ndi.binary_dilation(m, iterations=2), a[..., 3], 0)
    ys, xs = np.nonzero(m)
    return Image.fromarray(a, "RGBA").crop((xs.min(), ys.min(), xs.max() + 1, ys.max() + 1))


def two_hands(cut):
    """A cut-out holding a matching pair of hands, as [the one on the left, the one on the right]. Else None."""
    m = np.asarray(cut)[..., 3] > 127
    lab, n = ndi.label(m)
    big = [i for i in range(1, n + 1) if (lab == i).sum() > .25 * m.sum()] if n else []
    if len(big) != 2:
        return None
    boxes = sorted((ndi.find_objects(lab == i)[0] for i in big), key=lambda s: s[1].start)
    tall = [s[0].stop - s[0].start for s in boxes]
    if boxes[0][1].stop > boxes[1][1].start or min(tall) < .75 * max(tall):
        return None
    return [_own(cut.crop((s[1].start, s[0].start, s[1].stop, s[0].stop))) or cut.crop((s[1].start, s[0].start, s[1].stop, s[0].stop)) for s in boxes]


def _grid(img, bust):
    """Four views in two rows of two: front and back are the most symmetrical, and the sides follow in reading order."""
    w, h = img.size
    parts = []
    for y in (0, 1):
        for x in (0, 1):
            q = img.crop((x * w // 2 + 2, y * h // 2 + 2, (x + 1) * w // 2 - 2, (y + 1) * h // 2 - 2))
            flat = Image.new("RGB", q.size, (150, 150, 150))
            flat.paste(q, (0, 0), q)
            parts.append(_own(q) or _even_cutout(flat) or _panel_cutout(flat, bust))

    def lopsided(p):
        m = np.asarray(p)[..., 3] > 127
        m = m[:int(.75 * len(m))]                       # the head says more than the shoulders
        c = np.nonzero(m.any(0))[0]
        m = m[:, c[0]:c[-1] + 1]
        return (m ^ m[:, ::-1]).sum() / m.sum()
    order = sorted(range(4), key=lambda i: lopsided(parts[i]))
    front, back = sorted(order[:2])
    left, right = sorted(order[2:])
    return [parts[i] for i in (front, left, right, back)]


def split_sheet(img, want=4, bust=False):
    """Cut a sheet of `want` views into separate cut-outs, left to right. Words are left behind."""
    img = ImageOps.exif_transpose(img).convert("RGBA")
    img.thumbnail((6000, 6000), Image.LANCZOS)
    flat = Image.new("RGB", img.size, (150, 150, 150))
    flat.paste(img, (0, 0), img)
    small = flat.copy()
    small.thumbnail((1400, 1400))
    k = img.width / small.width
    a = np.asarray(small).astype(np.float32)
    edge = np.concatenate([a[0], a[-1], a[:, 0], a[:, -1]])
    busy = np.abs(a - np.median(edge, 0)).max(2) > 22
    busy = ndi.binary_closing(busy, iterations=2)
    lab, n = ndi.label(busy)
    boxes = [s for s in ndi.find_objects(lab) if s]
    tall = max((s[0].stop - s[0].start for s in boxes), default=0)
    boxes = [s for s in boxes if s[0].stop - s[0].start > .45 * tall and s[1].stop - s[1].start > .12 * tall]
    spans = []
    for s in sorted(boxes, key=lambda s: s[1].start):
        b = [s[1].start, s[1].stop, s[0].start, s[0].stop]
        if spans and b[0] < spans[-1][1] - 2:
            q = spans[-1]
            spans[-1] = [min(q[0], b[0]), max(q[1], b[1]), min(q[2], b[2]), max(q[3], b[3])]
        else:
            spans.append(b)
    wide = [b[1] - b[0] for b in spans]
    cell = small.width / want
    boxed = len(spans) == want and all(i * cell - .05 * cell <= b[0] and b[1] <= (i + 1.05) * cell for i, b in enumerate(spans))
    even = np.quantile(np.abs(edge - np.median(edge, 0)).max(1), .9) < 6    # a plain page, not joined photos
    if len(spans) != want or max(wide) > 3.5 * min(wide) or (boxed and not even):
        if img.width > .45 * want * img.height:         # photos joined edge to edge: equal panels
            cuts, trim = [flat.width * i / want for i in range(want + 1)], max(3, flat.width // 400)
            return [_panel_cutout(flat.crop((round(x0) + trim, 0, round(x1) - trim, flat.height)), bust) for x0, x1 in zip(cuts, cuts[1:])]
    if want == 4 and len(spans) < 4 and .7 < img.width / img.height < 1.45:
        return _grid(img, bust)
    if not 2 <= len(spans) <= 6:
        raise ValueError("That doesn't look like a sheet of separate views. Add the pictures one at a time.")
    out = []
    for i, (x0, x1, y0, y1) in enumerate(spans):
        left = (spans[i - 1][1] + x0) / 2 if i else 0
        right = (spans[i + 1][0] + x1) / 2 if i < len(spans) - 1 else small.width
        m = .06 * (y1 - y0)
        box = [max(left, x0 - m), max(0, y0 - m), min(right, x1 + m), min(small.height, y1 + 2)]
        part = flat.crop([round(v * k) for v in box])
        clear = _own(img.crop([round(v * k) for v in box]))
        out.append(clear or _even_cutout(part) or _panel_cutout(part, bust))
    return out


def _mask(img, height, flip=False):
    """Silhouette resized so the subject is `height` rows tall; row 0 is the top."""
    w = max(4, round(img.width * height / img.height))
    m = np.asarray(img.getchannel("A").resize((w, height), Image.BOX)) > 127
    return m[:, ::-1] if flip else m


def _match(a, width):
    im = Image.fromarray(a.astype(np.uint8) * 255).resize((width, a.shape[0]), Image.BOX)
    return np.asarray(im) > 127


def _runs(row):
    d = np.diff(np.concatenate([[0], row.astype(np.int8), [0]]))
    return list(zip(np.nonzero(d == 1)[0], np.nonzero(d == -1)[0]))


def carve(views, detail=200, roundness=2.3, smooth=1.0, progress=lambda s: None):
    """Build a solid from silhouettes: each level is filled with rounded sections."""
    h = int(detail)
    front = _mask(views["front"], h)
    if "back" in views:
        back = _match(_mask(views["back"], h, flip=True), front.shape[1])
        both = front & back
        # A back view at a slightly different angle should not eat thin parts.
        front = both if both.sum() > 0.93 * front.sum() else front
    side = None
    for name in ("left", "right"):
        if name in views:
            s = _mask(views[name], h, flip=name == "right")
            side = s if side is None else side | _match(s, side.shape[1])
    if side is None:
        side = np.zeros((h, max(4, front.shape[1] // 2)), bool)
        for i in range(h):
            r = _runs(front[i])
            k = max((b - a for a, b in r), default=0)
            d = min(side.shape[1], max(1, int(k * 0.8)))
            o = (side.shape[1] - d) // 2
            side[i, o:o + d] = k > 0
    W, D, pad = front.shape[1], side.shape[1], 4
    field = np.full((h + 2 * pad, D + 2 * pad, W + 2 * pad), -3.0, np.float32)
    X = np.arange(W)[None, :] + 0.5
    Y = np.arange(D)[:, None] + 0.5
    for i in range(h):
        if i % 20 == 0:
            progress(f"Carving, {100 * i // h}%")
        fr, sr = _runs(front[i]), _runs(side[i])
        if not fr or not sr:
            continue
        widest = max(b - a for a, b in fr)
        layer = np.full((D, W), -3.0, np.float32)
        for a, b in fr:
            hw, cx = max((b - a) / 2, 0.6), (a + b) / 2
            for c, d in sr:
                hd, cy = max((d - c) / 2, 0.6), (c + d) / 2
                if b - a < 0.6 * widest:      # an arm or a prop, not the body
                    hd = min(hd, hw * 1.3)
                r = (np.abs((X - cx) / hw) ** roundness + np.abs((Y - cy) / hd) ** roundness) ** (1 / roundness)
                layer = np.maximum(layer, np.clip((1 - r) * min(hw, hd), -3, 3))
        field[pad + h - 1 - i, pad:pad + D, pad:pad + W] = layer
    progress("Smoothing")
    if smooth > 0:
        field = ndi.gaussian_filter(field, (smooth * 1.4, smooth, smooth), mode="nearest")
    v, f, _, _ = measure.marching_cubes(field, 0.0)
    mesh = trimesh.Trimesh(v[:, [2, 1, 0]], f, process=True)
    return tidy(mesh)


def tidy(mesh):
    """Drop floating specks and make the faces point outwards."""
    lab = trimesh.graph.connected_component_labels(mesh.face_adjacency, node_count=len(mesh.faces))
    n = np.bincount(lab)
    mesh.update_faces(np.isin(lab, np.nonzero(n >= n.max() * 0.01)[0]))
    mesh.remove_unreferenced_vertices()
    trimesh.repair.fix_normals(mesh)
    if mesh.volume < 0:
        mesh.invert()
    return mesh


def scale_to(mesh, height_mm):
    lo, hi = mesh.bounds
    mesh.apply_translation([-(lo[0] + hi[0]) / 2, -(lo[1] + hi[1]) / 2, -lo[2]])
    mesh.apply_scale(height_mm / (hi[2] - lo[2]))
    return mesh


def report(mesh):
    s = mesh.extents
    return {"size": [round(float(x), 1) for x in s], "faces": int(len(mesh.faces)),
            "watertight": bool(mesh.is_watertight), "volume": round(abs(float(mesh.volume)) / 1000, 1)}


def export(mesh, folder):
    """STL for slicers, OBJ for sculpting apps. Both in mm, Z up."""
    mesh.export(folder / "model.stl")
    mesh.export(folder / "model.obj")


def pack(mesh):
    """Compact binary for the on-screen viewer: counts, points, 4 spare bytes a point, faces."""
    return (np.array([len(mesh.vertices), len(mesh.faces)], "<u4").tobytes()
            + mesh.vertices.astype("<f4").tobytes() + b"\xb0" * (4 * len(mesh.vertices))
            + mesh.faces.astype("<u4").tobytes())
