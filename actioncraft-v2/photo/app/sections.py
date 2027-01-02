# ActionCraft V2. Copyright (C) 2026-2027 Arrestis and contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Super high detail: sculpt a figure section by section, then fuse the sections into one solid.

The AI sees every picture at about 500 pixels, so a head that fills the picture gets far more
detail than a head in a full-body picture. Each section is a volume, lined up with the pictures'
outlines and blended into one volume, so the finished mesh has no seams.

Working frame, as in shape.py: mm, x right as you look at the front, front is -y, z up.
"""
import hashlib

import numpy as np
from PIL import Image
from scipy import ndimage as ndi
from scipy import optimize

SIDES = ("left", "right")


def alpha(img):
    return np.asarray(img)[..., 3] > 127


def _rows(views, name, n=400):
    """Width of the outline at n heights, bottom first, as a share of the height."""
    a = alpha(views[name])
    w = a.sum(1)[::-1] / a.shape[0]
    return np.interp((np.arange(n) + 0.5) / n, (np.arange(len(w)) + 0.5) / len(w), w)


def plan(views):
    """Choose the sections: a list of (name, bottom, top) as shares of the height, top first."""
    w = _rows(views, "front")
    n = len(w)
    wide = max(w.max(), *(_rows(views, k).max() for k in views))
    band = w[int(.76 * n):int(.92 * n)]
    neck = (int(.76 * n) + int(np.argmin(band)) + .5) / n
    head = w[int(neck * n):].max()
    shoulders = w[int((neck - .14) * n):int(neck * n)].max()
    if wide < .62 and band.min() < .8 * head and band.min() < .6 * shoulders:
        cut = neck - .01
        return [("Head", cut, 1.0), ("Upper body", .50, cut), ("Legs", .26, .50), ("Feet", 0.0, .26)]
    k = int(np.clip(round(1 / wide), 1, 5))
    return [(f"Section {i + 1}", 1 - (i + 1) / k, 1 - i / k) for i in range(k)]


class Crop:
    """One section cut out of every picture, with its outlines in mm."""

    def __init__(self, views, lo, hi, H, masks=None):
        self.images, self.edges, self.masks, self.pixels = {}, {}, {}, 0
        for name, img in views.items():
            a = np.array(img)
            if masks and name in masks:
                a[..., 3] = np.where(masks[name], a[..., 3], 0)
            h, w = a.shape[:2]
            r0, r1 = max(0, int(round((1 - hi) * h))), min(h, int(round((1 - lo) * h)))
            solid = a[r0:r1, :, 3] > 127
            if solid.sum() < 50:
                continue
            c = np.nonzero(solid.any(0))[0]
            part = Image.fromarray(a[r0:r1, c[0]:c[-1] + 1], "RGBA")
            self.pixels = max(self.pixels, *part.size) if name == "front" else self.pixels
            k = max(1, 1100 / max(part.size))
            self.images[name] = part.resize((round(part.width * k), round(part.height * k)), Image.LANCZOS)
            # outline points, leaving out the straight edges made by the cut itself
            mm = H / h
            full = np.pad(solid, 1)
            if r0 > 0:
                full[0] = full[1]
            if r1 < h:
                full[-1] = full[-2]
            rim = full & ~ndi.binary_erosion(full, border_value=1)
            y, x = np.nonzero(rim[1:-1, 1:-1])
            flip = name in ("back", "right")
            across = ((x + .5) - w / 2) * mm * (-1 if flip else 1)
            up = (h - (y + r0 + .5)) * mm
            pts = np.column_stack([across, up])
            self.edges[name] = pts[:: max(1, len(pts) // 2500)]
            self.masks[name] = (solid, r0, mm, h, w, flip)
        if "front" not in self.images:
            raise ValueError("A section of the pictures is empty.")



def to_mm(grid):
    """AI volume (x, up, towards the front) -> (x, y, z) in the working frame, positive inside."""
    return np.ascontiguousarray(np.transpose(grid, (0, 2, 1))[:, ::-1, :])


def outline_distance(shadow):
    return np.where(shadow, ndi.distance_transform_edt(shadow), ndi.distance_transform_edt(~shadow)).astype(np.float32)


def align(vol, crop, H, lo, hi):
    """Scale and position of a section: centre and mm per voxel for x, y, z, from the outlines."""
    inside = vol > 0
    if inside.sum() < 1000:
        raise ValueError("empty")
    shade = {"front": inside.any(1), "side": inside.any(0)}        # (x, z) and (y, z)
    dist = {k: outline_distance(v) for k, v in shade.items()}
    box = [np.nonzero(inside.any(tuple(a for a in range(3) if a != k)))[0][[0, -1]] for k in range(3)]
    front = np.concatenate([e for k, e in crop.edges.items() if k in ("front", "back")])
    side = [e for k, e in crop.edges.items() if k in SIDES]
    side = np.concatenate(side) if side else None

    def span(e):
        return e.min(), e.max()
    want = [span(front[:, 0]), None, (max(lo, 0) * H, min(hi, 1) * H)]
    sx = (want[0][1] - want[0][0]) / max(box[0][1] - box[0][0], 1)
    sz = (want[2][1] - want[2][0]) / max(box[2][1] - box[2][0], 1)
    want[1] = span(side[:, 0]) if side is not None else None
    sy = (want[1][1] - want[1][0]) / max(box[1][1] - box[1][0], 1) if want[1] else (sx * sz) ** .5
    even = np.median([sx, sy, sz])                 # the AI keeps proportions, so start from one scale
    mid = [np.mean(want[0]), np.mean(want[1]) if want[1] else 0.0, np.mean(want[2])]
    start = np.array([even, even, even, *[m - even * b.mean() for m, b in zip(mid, box)]])
    cap = .02 * H
    limit = np.array([.12, .12, .12, .06, .06, .06])

    def cost(q):
        over = np.maximum(np.abs(q) - limit, 0).sum()
        if not np.isfinite(over) or over > 0:
            return 1e3 * (1 + min(over, 1e3))
        s, t = start[:3] * (1 + q[:3]), start[3:] + q[3:] * H
        c = 0
        for pts, key, a in ((front, "front", 0), (side, "side", 1)):
            if pts is None:
                continue
            uv = [(pts[:, 0] - t[a]) / s[a], (pts[:, 1] - t[2]) / s[2]]
            d = ndi.map_coordinates(dist[key], uv, order=1, mode="nearest") * s[a]
            off = sum(np.maximum(0, -u) + np.maximum(0, u - dist[key].shape[i] + 1) for i, u in enumerate(uv)) * s[a]
            c += np.minimum(d + off, cap).mean()
        # the AI keeps proportions well, and the cut ends are at known heights
        shape = np.abs(q[:3] - np.median(q[:3])).sum()
        ends = sum(abs(s[2] * b + t[2] - e) for b, e in zip(box[2], want[2]))
        return c + .012 * H * shape + .03 * ends + (0.02 * H * abs(q[1]) if side is None else 0)
    best = None
    for z in (-.02, 0, .02):
        simplex = np.zeros((7, 6)) + [0, 0, 0, 0, 0, z]
        simplex[1:4, :3] += np.eye(3) * .05
        simplex[1, 1] = simplex[1, 2] = .05
        simplex[4:, 3:] += np.eye(3) * .012
        r = optimize.minimize(cost, simplex[0], method="Nelder-Mead",
                              options=dict(initial_simplex=simplex, maxiter=900, xatol=1e-5, fatol=1e-5))
        best = r if best is None or r.fun < best.fun else best
    r = optimize.minimize(cost, best.x, method="Powell", bounds=list(zip(-limit, limit)), options=dict(maxiter=6, xtol=1e-5, ftol=1e-6))
    q = r.x if r.fun < best.fun else best.x
    return start[:3] * (1 + q[:3]), start[3:] + q[3:] * H


def match(vol, s, t, crop, only=None):
    """How well the section's outline covers the pictures' outlines: 1 is perfect."""
    inside, score = vol > 0, []
    for name, (solid, r0, mm, h, w, flip) in crop.masks.items():
        a = 1 if name in SIDES else 0
        if only and name not in only:
            continue
        shade = inside.any(0) if a else inside.any(1)
        r, c = np.mgrid[0:solid.shape[0]:2, 0:solid.shape[1]:2]
        across = ((c + .5) - w / 2) * mm * (-1 if flip else 1)
        up = (h - (r + r0 + .5)) * mm
        got = ndi.map_coordinates(shade.astype(np.float32), [(across - t[a]) / s[a], (up - t[2]) / s[2]], order=1) > .5
        pic = solid[::2, ::2]
        score.append((got & pic).sum() / max((got | pic).sum(), 1))
    return float(np.mean(score))


def as_distance(vol, s):
    """Turn the AI's own units into roughly mm from the surface, kept within 1 mm."""
    sub = vol[::2, ::2, ::2]
    near = np.abs(sub) < .5
    near[[0, -1]] = near[:, [0, -1]] = near[:, :, [0, -1]] = False
    i = np.argwhere(near)
    if len(i) > 200000:
        i = i[np.random.default_rng(0).choice(len(i), 200000, replace=False)]
    j = i * 2
    j = j[((j > 0) & (j < np.array(vol.shape) - 1)).all(1)]
    g2 = 0
    for k in range(3):
        d = np.eye(3, dtype=int)[k]
        g2 = g2 + ((vol[tuple((j + d).T)] - vol[tuple((j - d).T)]) / (2 * s[k])) ** 2
    slope = float(np.median(np.sqrt(g2))) or 1.0
    return slope


def reach(layer, v):
    """True distance to the outline across one layer, in mm. The AI's own values level off a
    fraction of a mm from the surface, too short to blend two sections that differ by more."""
    inside = layer > 0
    if not inside.any():
        return np.full_like(layer, -6)
    d1, i1 = ndi.distance_transform_edt(inside, return_indices=True)
    d0, i0 = ndi.distance_transform_edt(~inside, return_indices=True)
    # measured to the surface itself, which lies between two voxels, or the blend would show steps
    far = np.where(inside, np.maximum(d1 * v + layer[i1[0], i1[1]], 0), -np.maximum(d0 * v - layer[i0[0], i0[1]], 0))
    far = ndi.gaussian_filter(far.astype(np.float32), 1.2)
    top = float(layer.max())                          # where the AI's values level off
    k = np.clip((np.abs(layer) / top - .4) / .4, 0, 1)
    return np.clip(layer * (1 - k) + far * k, -6, 6)


class Canvas:
    """The finished figure's volume."""

    def __init__(self, views, H, voxel):
        self.H, self.v = H, voxel
        f = views["front"]
        X = f.width / f.height * H
        ds = [views[k].width / views[k].height * H for k in SIDES if k in views]
        Y = max(ds) if ds else X * .7
        pad = 2.5
        self.lo = np.array([-X / 2 - pad, -Y / 2 - pad, -pad])
        self.n = np.ceil((np.array([X, Y, H]) + 2 * pad) / voxel).astype(int) + 1
        self.f = np.full(self.n[::-1], -1, np.float32)              # (z, y, x)

    def axis(self, k):
        return self.lo[k] + np.arange(self.n[k]) * self.v

    def sample(self, vol, s, t, slope, zi, box=None):
        """A section's distance on layers zi, in working units. box = x and y index ranges."""
        ax = [(self.axis(k) - t[k]) / s[k] for k in range(3)]
        xs = ax[0] if box is None else ax[0][box[0]:box[1]]
        ys = ax[1] if box is None else ax[1][box[2]:box[3]]
        out = np.empty((len(zi), len(ys), len(xs)), np.float32)
        ix = np.clip(np.floor(xs).astype(int), 0, vol.shape[0] - 2)
        iy = np.clip(np.floor(ys).astype(int), 0, vol.shape[1] - 2)
        fx, fy = (xs - ix).astype(np.float32)[None], (ys - iy).astype(np.float32)[:, None]
        okx, oky = (xs >= 0) & (xs <= vol.shape[0] - 1), (ys >= 0) & (ys <= vol.shape[1] - 1)
        ok = oky[:, None] & okx[None]
        for a, k in enumerate(zi):
            z = ax[2][k]
            if z < 0 or z > vol.shape[2] - 1:
                out[a] = -1
                continue
            iz = min(int(z), vol.shape[2] - 2)
            fz = np.float32(z - iz)
            p = vol[:, :, iz] * (1 - fz) + vol[:, :, iz + 1] * fz   # (x, y)
            q = (p[ix][:, iy] * (1 - fx.T) + p[ix + 1][:, iy] * fx.T).T
            r = (p[ix][:, iy + 1] * (1 - fx.T) + p[ix + 1][:, iy + 1] * fx.T).T
            layer = (q * (1 - fy) + r * fy) / slope
            out[a] = np.where(ok, np.clip(layer, -1, 1), -1)
        return out

    def lay(self, vol, s, t, slope, lo, hi, blend):
        """Blend a section in between heights lo and hi (mm); None means it runs to the end."""
        z = self.axis(2)
        w = np.ones(len(z))
        if lo is not None:
            w *= np.clip((z - (lo - blend[0])) / (2 * blend[0]), 0, 1)
        if hi is not None:
            w *= np.clip(((hi + blend[1]) - z) / (2 * blend[1]), 0, 1)
        w = w * w * (3 - 2 * w)
        for k in np.nonzero(w > 0)[0]:
            new = self.sample(vol, s, t, slope, [k])[0]
            if w[k] >= 1 or not hasattr(self, "used") or not self.used[k]:
                self.f[k] = new
            else:
                self.f[k] = reach(self.f[k], self.v) * (1 - w[k]) + reach(new, self.v) * w[k]
        if not hasattr(self, "used"):
            self.used = np.zeros(len(z), bool)
        self.used |= w > 0


def neck_row(img):
    """Rows from the top of a head picture down to the narrowest part of the neck."""
    w = ndi.uniform_filter1d(alpha(img).sum(1).astype(float), max(3, img.height // 80))
    n = len(w)
    wide = int(np.argmax(w[int(.15 * n):int(.65 * n)])) + int(.15 * n)
    end = min(n, wide + max(int(.45 * n), 2))
    # stop at the shoulders: once it is wider than the hair again, the neck is behind us
    past = np.nonzero(w[wide:end] > 1.08 * w[wide])[0]
    end = wide + (past[0] if len(past) and past[0] > 3 else end - wide)
    return wide + int(np.argmin(w[wide:end]))


def head_close(close, neck, lo):
    """Close-ups of the head, cut at the same place below the neck as the full-length pictures."""
    out, reach_ = {}, lo
    front = neck_row(close["front"])
    for name, img in close.items():
        # views off one sheet share a scale, and the front shows the neck best
        same = abs(img.height / close["front"].height - 1) < .07
        n = round(front / close["front"].height * img.height) if same else neck_row(img)
        if not .6 < (n / img.height) / (front / close["front"].height) < 1.6:
            n = round(front / close["front"].height * img.height)
        want = n * (1 + (neck - lo) / (1 - neck))
        if want > img.height:
            reach_ = max(reach_, neck - (img.height / n - 1) * (1 - neck))
        part = img.crop((0, 0, img.width, min(img.height, round(want))))
        out[name] = enlarge(part.crop(part.getchannel("A").point(lambda v: 255 if v > 127 else 0).getbbox()))
    return out, reach_


def hand_close(close, low, wrist, top):
    """Close-ups of a hand hanging down, cut the same distance above the wrist."""
    out = {}
    for name, img in close.items():
        w = ndi.uniform_filter1d(alpha(img).sum(1).astype(float), max(3, img.height // 60))[::-1]
        a, b = int(.4 * len(w)), max(int(.9 * len(w)), int(.4 * len(w)) + 2)
        n = a + int(np.argmin(w[a:b]))
        want = min(img.height, round(n * (1 + (top - wrist) / (wrist - low))))
        part = img.crop((0, img.height - want, img.width, img.height))
        out[name] = enlarge(part.crop(part.getchannel("A").point(lambda v: 255 if v > 127 else 0).getbbox()))
    return out


def enlarge(img):
    k = max(1, 1100 / max(img.size))
    return img.resize((round(img.width * k), round(img.height * k)), Image.LANCZOS)


def both_hands(close):
    """A hand with no close-ups borrows the other one, mirrored."""
    from PIL import ImageOps
    flip = {"front": "front", "back": "back", "left": "right", "right": "left"}
    for a, b in (("Left hand", "Right hand"), ("Right hand", "Left hand")):
        if "front" in close.get(a, {}) and not close.get(b):
            close[b] = {flip[k]: ImageOps.mirror(v) for k, v in close[a].items()}
    return close


def portrait(vol):
    """A plain grey picture of a section from the front and both sides, for the AI helper to judge."""
    shots = []
    for flat in (vol, np.transpose(vol, (1, 0, 2))[:, ::-1], np.transpose(vol, (1, 0, 2))[::-1]):
        hit = flat > 0                                   # across, away from the viewer, up
        seen = hit.any(1)
        j = np.clip(hit.argmax(1), 1, None)
        i, k = np.indices(seen.shape)
        a, b = flat[i, j - 1, k], flat[i, j, k]
        depth = (j - b / np.where(b - a == 0, 1, b - a)).astype(np.float32)
        depth[~seen] = np.nan
        d = ndi.gaussian_filter(np.where(seen, depth, np.nanmax(depth) if seen.any() else 0), .8)
        gx, gz = np.gradient(d)
        light = (.45 * gx + .55 * gz + .7) / np.sqrt(gx**2 + gz**2 + 1)
        g = np.where(seen, np.clip(70 + 165 * light, 20, 250), 40).astype(np.uint8)
        shots.append(g.T[::-1])
    used = np.nonzero(np.concatenate([s != 40 for s in shots], 1).any(1))[0]
    return Image.fromarray(np.concatenate(shots, 1)[used[0]:used[-1] + 1] if len(used) else shots[0])


def find_hands(views, H):
    """Hands hanging clear of the body in the front picture: (side, bottom, wrist) as shares of height."""
    a = alpha(views["front"])
    h, w = a.shape
    found = {}
    for side in (-1, 1):                                # -1: left edge of the picture
        b = a if side < 0 else a[:, ::-1]
        first = np.where(b.any(1), b.argmax(1), w)      # the outermost limb on each row
        lo, hi = int(.38 * h), int(.68 * h)
        r = lo + int(np.argmin(first[lo:hi]))

        def run(r, x0, x1):
            on = np.nonzero(b[r, x0:x1])[0]
            if not len(on):
                return None
            s0 = x0 + on[0]
            while s0 > 0 and b[r, s0 - 1]:
                s0 -= 1
            gap = np.nonzero(~b[r, s0:])[0]
            return s0, (s0 + gap[0] if len(gap) else w)
        here = run(r, first[r], first[r] + 1)
        if here is None or here[1] >= .6 * w:
            continue
        track = {r: here}
        for step in (1, -1):
            q, at = r, here
            while 0 < q + step < h:
                q += step
                nxt = run(q, *at)
                if nxt is None or nxt[1] - nxt[0] > 1.5 * (at[1] - at[0]) + .01 * h:
                    break                               # the limb ended, or joined the body
                track[q], at = nxt, nxt
        bottom, top = max(track), min(track)
        if bottom > .72 * h or bottom - top < .09 * h:
            continue
        rows = [q for q in track if .06 * h < bottom - q < .115 * h]
        if not rows:
            continue
        wrist = min(rows, key=lambda q: track[q][1] - track[q][0] + .1 * abs(bottom - q - .08 * h))
        found["right" if side < 0 else "left"] = (1 - (bottom + 1) / h, 1 - wrist / h)
    return found


def component(a, seed_side):
    """The separate piece nearest one side of a cropped picture."""
    lab, n = ndi.label(a)
    best, where = 0, None
    for i in range(1, n + 1):
        ys, xs = np.nonzero(lab == i)
        if len(xs) < .02 * a.sum():
            continue
        x = xs.mean() if seed_side < 0 else a.shape[1] - xs.mean()
        if where is None or x < where:
            best, where = i, x
    return lab == best


def side_mask(views, name, masks, got, a, r0, r1):
    """The hand in a side picture, where it hangs in front of the leg. `got` is where the body sculpt
    has it; its colour in the front and back pictures, where it is clear of the body, settles the edge."""
    from scipy.spatial import cKDTree
    h = views[name].height

    def hue(c):                                         # mostly hue, so a shadow is not a new colour
        c = np.asarray(c)[..., :3].astype(np.float32)
        total = c.sum(-1, keepdims=True) + 30
        return np.concatenate([600 * c / total, .12 * total], -1)
    rgb = hue(np.asarray(views[name])[r0:r1])
    zone = ndi.binary_dilation(got, iterations=max(3, round(.035 * h))) & a
    core = ndi.binary_erosion(got, iterations=max(1, round(.003 * h))) & a
    m = core.copy()
    pick = np.random.default_rng(0).permutation
    n = a.shape[0]
    for lo in range(0, n, max(4, n // 10)):             # compare like heights: cuff with cuff, skin with skin
        hi = min(n, lo + max(4, n // 10))
        wide = slice(max(0, lo - n // 20), min(n, hi + n // 20))
        clear = []
        for k in ("front", "back"):
            if k in masks:
                hk = views[k].height
                rows = slice(int((r0 + wide.start) * hk / h), int((r0 + wide.stop) * hk / h))
                clear.append(hue(np.asarray(views[k])[rows])[masks[k][rows]])
        clear = np.concatenate(clear).astype(np.float32) if clear else np.zeros((0, 4))
        other = rgb[wide][(a & ~zone)[wide]]
        here = np.zeros_like(a)
        here[lo:hi] = zone[lo:hi]
        if len(other) < 50 or len(clear) < 50 or not here.any():
            continue
        tree = cKDTree(clear[pick(len(clear))[:4000]])
        if np.median(tree.query(other[pick(len(other))[:800]])[0]) < 12:
            m[lo:hi] = (ndi.binary_dilation(got, iterations=max(1, round(.003 * h))) & a)[lo:hi]
            continue                                    # cuff and leg are the same colour: trust the sculpt
        near = tree.query(rgb[here], k=4)[0].mean(1) + 1
        far = cKDTree(other[pick(len(other))[:4000]]).query(rgb[here], k=4)[0].mean(1) + 1
        m[here] = np.where(near < .7 * far, True, np.where(far < .7 * near, False, core[here]))
    clear = [np.nonzero(masks[k].any(1))[0][-1] / views[k].height * h - r0 for k in ("front", "back") if k in masks]
    if clear:
        m[int(max(clear) + .012 * h):] = False          # nothing below the fingertips
    m = ndi.binary_fill_holes(ndi.binary_closing(ndi.binary_opening(m, iterations=1), iterations=2)) & a
    lab, k = ndi.label(m)
    return lab == 1 + np.argmax(np.bincount(lab.ravel())[1:]) if k else got & a


def add_hand(canvas, views, side, lo, wrist, sculpt, say, close=None):
    """Re-sculpt one hand on its own and put it on the arm. Returns a note for the report."""
    H = canvas.H
    top = min(wrist + .03, 1)
    low = max(lo - .012, 0)
    z = canvas.axis(2)
    zi = np.nonzero((z > low * H) & (z < top * H))[0]
    block = canvas.f[zi[0]:zi[-1] + 1]
    lab, n = ndi.label(block > 0)
    s = 1 if side == "left" else -1                     # the figure's left hand is on +x
    x = canvas.axis(0)
    best, far = 0, -1e9
    size = np.bincount(lab.ravel())
    for i, sl in enumerate(ndi.find_objects(lab), 1):
        if sl is None or size[i] * canvas.v**3 < 1e-5 * H**3:
            continue
        m = s * x[(sl[2].start + sl[2].stop - 1) // 2]
        if m > far:
            best, far = i, m
    if not best:
        return f"{side} hand: not found, kept from the body"
    hand = lab == best
    sl = ndi.find_objects(hand.astype(int))[0]
    wide = (sl[2].stop - sl[2].start) * canvas.v
    if wide > .17 * H:
        return f"{side} hand: joined to the body, kept from the body"
    # pictures of this hand only: front and back by connection, its own side by the sculpt's shadow
    masks, pics = {}, {}
    for name in ("front", "back", side):
        if name not in views:
            continue
        a = alpha(views[name])
        h, w = a.shape
        r0, r1 = int((1 - top) * h), int(np.ceil((1 - low) * h))
        m = np.zeros_like(a)
        if name in ("front", "back"):
            edge = (-1 if side == "right" else 1) * (1 if name == "front" else -1)
            m[r0:r1] = component(a[r0:r1], edge)
        else:
            shadow = hand.any(2)                        # (z, y)
            r, c = np.mgrid[r0:r1, 0:w]
            y = ((c + .5) - w / 2) * H / h * (-1 if name == "right" else 1)
            up = (h - (r + .5)) * H / h
            got = ndi.map_coordinates(shadow.astype(np.float32), [(up - z[zi[0]]) / canvas.v, (y - canvas.lo[1]) / canvas.v], order=1) > .4
            m[r0:r1] = side_mask(views, name, masks, got, a[r0:r1], r0, r1)
        masks[name] = m
        pics[name] = views[name]
    crop = Crop(pics, low, top, H, masks)
    title = f"{side.capitalize()} hand"
    vol, sc, t, score = sculpt(title, crop, low, top, hand_close(close, low, wrist, top) if close else None)
    score = match(vol, sc, t, crop, ("front", "back"))   # the clear outlines are the fair test
    now = match(hand.transpose(2, 1, 0).astype(np.float32), np.full(3, canvas.v), [canvas.lo[0], canvas.lo[1], z[zi[0]]], crop, ("front", "back"))
    print(f"  {side} hand on the body matches {now:.1%}", flush=True)
    if score < .7 or score < now - .06:
        return f"{side} hand: the close-up did not fit ({score:.0%}), kept from the body"
    grow = ndi.binary_dilation(hand, iterations=3)
    rest = np.where(grow, -1, block)
    pad = int(3 / canvas.v)
    box = [max(0, sl[2].start - pad), min(len(x), sl[2].stop + pad), max(0, sl[1].start - pad), min(canvas.n[1], sl[1].stop + pad)]
    new = canvas.sample(vol, sc, t, as_distance(vol, sc), zi, box)
    b = .007 * H
    w = np.clip(((wrist * H + b) - z[zi]) / (2 * b), 0, 1)
    w = (w * w * (3 - 2 * w)).astype(np.float32)[:, None, None]
    sub = (slice(None), slice(box[2], box[3]), slice(box[0], box[1]))
    old = np.where(grow, block, -1)[sub]
    for k in np.nonzero((w[:, 0, 0] > 0) & (w[:, 0, 0] < 1))[0]:
        old[k], new[k] = reach(old[k], canvas.v), reach(new[k], canvas.v)
    mixed = np.maximum(rest[sub], old * (1 - w) + new * w)
    block = block.copy()
    block[sub] = np.where(w > 0, mixed, block[sub])
    canvas.f[zi[0]:zi[-1] + 1] = block
    return f"{side} hand: sculpted from {'your close-ups' if close else 'the full-length pictures'} ({score:.0%} match)"


def build(views, H, volume, folder, tries=2, seed=1234, hands=True, say=lambda s: None, close=None, judge=None, pick=None, show=None, head_tries=None):
    """volume(images, seed) returns an AI volume. Finished sections are kept in `folder` to resume from."""
    notes, parts = [], plan(views)
    close = both_hands(dict(close or {}))
    total = len(parts) + (2 if hands and len(parts) == 4 and parts[0][0] == "Head" else 0)
    done = [0]

    def sculpt(name, crop, lo, hi, pictures=None):
        done[0] += 1
        runs, chosen = [], (pick or {}).get(name)
        pictures = pictures or crop.images
        goes = list(range(head_tries if head_tries and name == "Head" else tries))
        if chosen is not None and int(chosen) - seed not in goes:
            goes.append(int(chosen) - seed)
        for k in goes:
            say(f"{name} (section {done[0]} of {total}), try {goes.index(k) + 1} of {len(goes)}: ", True)
            key = hashlib.sha1(b"".join(np.asarray(i).tobytes() for i in pictures.values()) + f"{seed + k}".encode()).hexdigest()[:12]
            keep = folder / f"{name} {k + 1} {key}.npz"
            if keep.exists():
                vol = np.load(keep)["v"].astype(np.float32)
            else:
                vol = to_mm(volume(pictures, seed + k))
                np.savez_compressed(keep, v=np.clip(vol, -4, 4).astype(np.float16))
            say("lining it up with your pictures")
            try:
                s, t = align(vol, crop, H, lo, hi)
            except ValueError:
                continue
            score = match(vol, s, t, crop)
            print(f"  {name}, try {k + 1}: {score:.1%} match, scale {np.round(s / s.mean(), 3)}", flush=True)
            runs.append((vol, s, t, score, seed + k))
        if not runs:
            say("", True)
            raise RuntimeError(f"{name} came out empty. Try another seed or sharper pictures.")
        best = max(range(len(runs)), key=lambda i: runs[i][3])
        if show:
            for r in runs:
                show(name, r[4], portrait(r[0]))
        mine = [i for i, r in enumerate(runs) if chosen is not None and r[4] == int(chosen)]
        if mine:
            best = mine[0]
            notes.append(f"{name}: seed {chosen}, your choice")
        elif judge and len(runs) > 1 and (name == "Head" or name.endswith("hand")):
            fit = [i for i in range(len(runs)) if runs[i][3] > runs[best][3] - .06]
            say("the AI helper is choosing the best try")
            try:
                n, why = judge(name, [portrait(runs[i][0]) for i in fit], pictures)
                best = fit[n]
                notes.append(f"{name}: the helper chose seed {runs[best][4]}. {why}")
            except Exception as e:                       # never lose a long run to the helper
                print(f"  helper: {e}", flush=True)
                notes.append(f"{name}: the helper could not choose ({e}), so the best outline was used")
        say("", True)
        return runs[best][:4]

    canvas = Canvas(views, H, H / 1875)
    for i, (name, lo, hi) in enumerate(parts):
        # The AI sees each cut edge as the end of a garment and gives it a hem, so sections overlap
        # well past the join and the false hems are thrown away.
        wide = max(_rows(views, k)[int(lo * 400):max(int(hi * 400), 1)].max() for k in views)
        room = float(np.clip((wide * 1.05 - (hi - lo)) / 2, .075, .15))
        under, over = (room if i < len(parts) - 1 else 0), (room if i else 0)
        if name == "Head":
            under = .055
        if i == 1 and name == "Upper body":
            over = .022                                  # no higher, or the hair would be cut through
        a, b = max(0, lo - under), min(1, hi + over)
        crop = Crop(views, a, b, H)
        near = None
        if name == "Head" and "front" in close.get("Head", {}):
            near, a = head_close(close["Head"], lo + .01, a)
        vol, s, t, score = sculpt(name, crop, a, b, near)
        notes.append(f"{name}: {score:.0%} match, " + ("from your close-ups" if near else f"{crop.pixels} pixels across in your picture"))
        soft = [.007 if parts[0][0] == "Head" and j == 0 else .025 for j in (i, i - 1)]
        canvas.lay(vol, s, t, as_distance(vol, s), lo * H if i < len(parts) - 1 else None, hi * H if i else None,
                   [b * H for b in soft])
        del vol
    if total > len(parts):
        found = find_hands(views, H)
        for side in ("left", "right"):
            if side not in found:
                notes.append(f"{side} hand: not clear of the body in the front picture, kept from the body")
                done[0] += 1
                continue
            try:
                notes.append(add_hand(canvas, views, side, *found[side], sculpt, say, close.get(f"{side.capitalize()} hand")))
            except (ValueError, RuntimeError) as e:
                notes.append(f"{side} hand: kept from the body ({e})")
    return canvas, notes


def mesh_of(canvas, say=lambda s: None):
    """One closed surface from the fused volume."""
    from skimage import measure
    import trimesh
    say("Joining the sections into one solid")
    f = canvas.f
    f[[0, -1]] = f[:, [0, -1]] = f[:, :, [0, -1]] = -1
    v, t, _, _ = measure.marching_cubes(f, 0.0)
    v = v[:, [2, 1, 0]] * canvas.v + canvas.lo
    return trimesh.Trimesh(v, t, process=False)


def thin(mesh, faces):
    """Fewer triangles where the surface is flat; fine ones stay where there is detail."""
    if len(mesh.faces) <= faces:
        return mesh
    import pymeshlab
    import trimesh
    ms = pymeshlab.MeshSet()
    ms.add_mesh(pymeshlab.Mesh(mesh.vertices, mesh.faces))
    ms.meshing_decimation_quadric_edge_collapse(targetfacenum=int(faces), preservenormal=True, preservetopology=True,
                                                optimalplacement=True, planarquadric=True, qualitythr=0.4)
    m = ms.current_mesh()
    return trimesh.Trimesh(m.vertex_matrix(), m.face_matrix(), process=False)
