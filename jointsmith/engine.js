// JointSmith engine: turns one static sculpt into posable parts.
// Millimetres, Z up, the figure faces -Y, its left hand is on +X. Needs the Manifold geometry kernel.

import { KINDS, typeInfo, kindOf } from './types.js';

export const V = {
  add: (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]],
  sub: (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]],
  mul: (a, s) => [a[0] * s, a[1] * s, a[2] * s],
  dot: (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2],
  cross: (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]],
  len: a => Math.hypot(a[0], a[1], a[2]),
  norm: a => { const l = Math.hypot(a[0], a[1], a[2]) || 1; return [a[0] / l, a[1] / l, a[2] / l]; },
  lerp: (a, b, t) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t],
};
const RAD = Math.PI / 180;
const clamp = (x, a, b) => Math.min(Math.max(x, a), b);
const r2 = x => Math.round(x * 100) / 100;
const jointLabel = id => KINDS[kindOf(id)].name + (KINDS[kindOf(id)].pair ? (id.endsWith('L') ? ' left' : ' right') : '');
const r1 = x => Math.round(x * 10) / 10;

// Column-major matrix from three axes and an origin
const frame = (x, y, z, o) => [...x, 0, ...y, 0, ...z, 0, ...o, 1];
export function rotAbout(p, axis, deg) {
  const a = V.norm(axis), c = Math.cos(deg * RAD), s = Math.sin(deg * RAD), t = 1 - c, [x, y, z] = a;
  const X = [t * x * x + c, t * x * y + s * z, t * x * z - s * y];
  const Y = [t * x * y - s * z, t * y * y + c, t * y * z + s * x];
  const Z = [t * x * z + s * y, t * y * z - s * x, t * z * z + c];
  const q = V.add(V.add(V.mul(X, p[0]), V.mul(Y, p[1])), V.mul(Z, p[2]));
  return frame(X, Y, Z, V.sub(p, q));
}
export function matMul(a, b) {
  const o = new Array(16);
  for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) {
    let s = 0; for (let k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k];
    o[c * 4 + r] = s;
  }
  return o;
}

export const MATERIALS = {
  resin: { label: 'Resin', accuracy: 0.05, spare: 0.05, gap: 0.2, wall: 1.2, rodSnug: 0.05, rodFree: 0.15 },
  filament: { label: 'Filament', accuracy: 0.15, spare: 0.08, gap: 0.35, wall: 1.6, rodSnug: 0.15, rodFree: 0.35 },
};
export const DEFAULTS = {
  material: 'resin', gap: 0.2, rod: 1.5, shoulder: 'universal',
  on: { neck: true, waist: true, shoulder: true, bicep: true, elbow: true, wrist: true, hip: true, thigh: true, knee: true, boot: true },
  elbowBend: 90, kneeBend: 90, raise: 55, kick: 80, spread: 20, swivelPin: 'auto', torso: 'whole', torsoWall: 0,
};

/** The gap each side that suits a joint: the printer's accuracy, room to move, and a little more on bigger joints. Balls are kept closer, so they hold a pose. */
export function plannedGap(type, material, accuracy) {
  const m = MATERIALS[material] || MATERIALS.resin, acc = accuracy ?? m.accuracy, size = { ball: 5, barbell: 6 }[type] || 4;
  return r2(size > 4 ? acc + m.spare * 0.5 + 0.004 * size : acc + m.spare + 0.008 * size);
}

export function makeEngine(wasm) {
  const { Manifold, Mesh, CrossSection } = wasm;
  let pool = [];
  const T = m => { pool.push(m); return m; };
  const flush = keep => { const k = new Set(keep); for (const m of pool) if (!k.has(m)) try { m.delete(); } catch { } pool = []; };

  // ------------------------------------------------------------------ rays
  function hits(m, o, d, reach) {
    return m.rayCast(o, V.add(o, V.mul(d, reach))).map(h => ({ t: h.distance * reach, c: h.crossing }));
  }
  /** Distance from an inside point to the skin along d. */
  function exit(m, o, d, reach = 80) {
    for (const h of hits(m, o, d, reach)) if (h.c < 0) return h.t;
    return reach;
  }
  /** The solid stretch of the line through p along d that holds p, or the nearest one. */
  function span(m, p, d, reach = 200) {
    const hs = hits(m, V.sub(p, V.mul(d, reach)), d, 2 * reach);
    let w = 0, a = 0, best = null;
    for (const h of hs) {
      if (w === 0 && h.c > 0) a = h.t;
      w += h.c;
      if (w === 0 && h.c < 0 && h.t - a > 0.4) {
        const off = reach < a ? a - reach : reach > h.t ? reach - h.t : 0;
        if (!best || off < best.off) best = { off, a: a - reach, b: h.t - reach };
      }
    }
    return best;
  }
  /** Move a point to the middle of the limb along a view direction. */
  function centre(m, p, d) {
    const s = span(m, p, d);
    return s ? V.add(p, V.mul(d, (s.a + s.b) / 2)) : null;
  }
  const inside = (m, p) => m.windingNumber([p])[0] > 0;

  // ------------------------------------------------------------------ loading and repair
  function weld(pos) {
    // positions: flat triangle soup -> shared vertices
    let lo = [1e9, 1e9, 1e9], hi = [-1e9, -1e9, -1e9];
    for (let i = 0; i < pos.length; i++) { const k = i % 3; if (pos[i] < lo[k]) lo[k] = pos[i]; if (pos[i] > hi[k]) hi[k] = pos[i]; }
    const size = Math.max(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]) || 1, q = 2e6 / size;
    const map = new Map(), verts = [], n = pos.length / 3, idx = new Uint32Array(n);
    for (let i = 0; i < n; i++) {
      const x = Math.round((pos[3 * i] - lo[0]) * q), y = Math.round((pos[3 * i + 1] - lo[1]) * q), z = Math.round((pos[3 * i + 2] - lo[2]) * q);
      const key = (x * 2097152 + y) + ':' + z;
      let v = map.get(key);
      if (v === undefined) { v = verts.length / 3; map.set(key, v); verts.push(pos[3 * i], pos[3 * i + 1], pos[3 * i + 2]); }
      idx[i] = v;
    }
    const tris = [];
    for (let i = 0; i < n; i += 3) if (idx[i] !== idx[i + 1] && idx[i + 1] !== idx[i + 2] && idx[i] !== idx[i + 2]) tris.push(idx[i], idx[i + 1], idx[i + 2]);
    return { verts: new Float32Array(verts), tris: new Uint32Array(tris), lo, hi };
  }

  function tryManifold(verts, tris) {
    try {
      const m = new Manifold(new Mesh({ numProp: 3, vertProperties: verts, triVerts: tris }));
      if (m.isEmpty() || Math.abs(m.volume()) < 1e-9) { m.delete(); return null; }
      return m;
    } catch { return null; }
  }

  /** Signed distance on a grid (positive inside), exact to `band` mm from the skin: winding count for the inside. */
  function distanceField(verts, tris, h, band, say) {
    const lo = [1e9, 1e9, 1e9], hi = [-1e9, -1e9, -1e9];
    for (let i = 0; i < verts.length; i++) { const k = i % 3; lo[k] = Math.min(lo[k], verts[i]); hi[k] = Math.max(hi[k], verts[i]); }
    const pad = 3 * h, o = lo.map(x => x - pad), n = lo.map((x, k) => Math.ceil((hi[k] - x + 2 * pad) / h) + 1);
    const N = n[0] * n[1] * n[2], sx = 1, sy = n[0], sz = n[0] * n[1], st = [sx, sy, sz];
    const votes = new Int8Array(N), far = Math.max(2.5 * h, band), dist = new Float32Array(N).fill(far * far);
    const nt = tris.length / 3;
    say?.('Finding the inside of the sculpt');
    for (let ax = 0; ax < 3; ax++) {
      const u = (ax + 1) % 3, w = (ax + 2) % 3, cols = new Map();
      for (let t = 0; t < nt; t++) {
        const p = [0, 1, 2].map(k => { const v = tris[3 * t + k] * 3; return [verts[v + u], verts[v + w], verts[v + ax]]; });
        const area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
        if (Math.abs(area) < 1e-12) continue;
        // a small fixed offset keeps the rays off edges and vertices
        const ou = o[u] + h * 0.0137, ow = o[w] + h * 0.0231;
        const u0 = Math.max(0, Math.ceil((Math.min(p[0][0], p[1][0], p[2][0]) - ou) / h)), u1 = Math.min(n[u] - 1, Math.floor((Math.max(p[0][0], p[1][0], p[2][0]) - ou) / h));
        const w0 = Math.max(0, Math.ceil((Math.min(p[0][1], p[1][1], p[2][1]) - ow) / h)), w1 = Math.min(n[w] - 1, Math.floor((Math.max(p[0][1], p[1][1], p[2][1]) - ow) / h));
        for (let i = u0; i <= u1; i++) for (let j = w0; j <= w1; j++) {
          const x = ou + i * h, y = ow + j * h;
          const a = ((p[1][0] - x) * (p[2][1] - y) - (p[1][1] - y) * (p[2][0] - x)) / area;
          const b = ((p[2][0] - x) * (p[0][1] - y) - (p[2][1] - y) * (p[0][0] - x)) / area, c = 1 - a - b;
          if (a < 0 || b < 0 || c < 0) continue;
          const key = i * n[w] + j; let l = cols.get(key); if (!l) cols.set(key, l = []);
          l.push([a * p[0][2] + b * p[1][2] + c * p[2][2], area > 0 ? -1 : 1]);
        }
      }
      for (const [key, l] of cols) {
        l.sort((a, b) => a[0] - b[0]);
        const base = Math.floor(key / n[w]) * st[u] + (key % n[w]) * st[w];
        const total = l.reduce((s, x) => s + x[1], 0);
        let k = 0, wn = 0;
        for (let i = 0; i < n[ax]; i++) {
          const z = o[ax] + i * h;
          while (k < l.length && l[k][0] <= z) wn += l[k++][1];
          const id = base + i * st[ax];
          if (wn > 0) votes[id]++;               // counted from one end
          if (wn - total > 0) votes[id]++;       // and from the other
        }
      }
    }
    say?.('Measuring the surface');
    for (let t = 0; t < nt; t++) {
      const A = tris[3 * t] * 3, B = tris[3 * t + 1] * 3, C = tris[3 * t + 2] * 3;
      const a = [verts[A], verts[A + 1], verts[A + 2]], b = [verts[B], verts[B + 1], verts[B + 2]], c = [verts[C], verts[C + 1], verts[C + 2]];
      const r = band, i0 = [], i1 = [];
      for (let k = 0; k < 3; k++) {
        i0[k] = Math.max(0, Math.ceil((Math.min(a[k], b[k], c[k]) - r - o[k]) / h)); i1[k] = Math.min(n[k] - 1, Math.floor((Math.max(a[k], b[k], c[k]) + r - o[k]) / h));
      }
      for (let z = i0[2]; z <= i1[2]; z++) for (let y = i0[1]; y <= i1[1]; y++) for (let x = i0[0]; x <= i1[0]; x++) {
        const d = triDist2(o[0] + x * h, o[1] + y * h, o[2] + z * h, a, b, c), id = x + y * sy + z * sz;
        if (d < dist[id]) dist[id] = d;
      }
    }
    for (let i = 0; i < N; i++) dist[i] = Math.sqrt(dist[i]) * (votes[i] >= 3 ? 1 : -1);
    const sdf = p => {
      const fx = clamp((p[0] - o[0]) / h, 0, n[0] - 1.001), fy = clamp((p[1] - o[1]) / h, 0, n[1] - 1.001), fz = clamp((p[2] - o[2]) / h, 0, n[2] - 1.001);
      const x = fx | 0, y = fy | 0, z = fz | 0, a = fx - x, b = fy - y, c = fz - z, i = x + y * sy + z * sz;
      const l = (p, q, t) => p + (q - p) * t;
      return l(l(l(dist[i], dist[i + 1], a), l(dist[i + sy], dist[i + sy + 1], a), b), l(l(dist[i + sz], dist[i + sz + 1], a), l(dist[i + sz + sy], dist[i + sz + sy + 1], a), b), c);
    };
    return { sdf, box: { min: o.map(x => x + h), max: o.map((x, k) => x + (n[k] - 2) * h) } };
  }

  /** Rebuild any broken mesh as one closed skin. */
  function voxelRepair(verts, tris, h, say) {
    const f = distanceField(verts, tris, h, 1.6 * h, say); say?.('Building a clean skin');
    const m = Manifold.levelSet(f.sdf, f.box, h * 1.05), s = m.simplify(0.02); m.delete();
    return s;
  }

  /** Places where the surface touches itself once points are joined, as a slicer joins them. */
  function pinches(m) {
    const { pos, idx } = meshOf(m), ids = new Map(), id = new Uint32Array(pos.length / 3), edges = new Map(), at = [];
    for (let i = 0; i < id.length; i++) { const k = pos[3 * i] + ',' + pos[3 * i + 1] + ',' + pos[3 * i + 2]; let v = ids.get(k); if (v === undefined) ids.set(k, v = ids.size); id[i] = v; }
    if (ids.size === id.length) return at; // no two points share a place, so nothing can touch
    for (let t = 0; t < idx.length; t += 3) for (let k = 0; k < 3; k++) {
      const p = idx[t + k], q = idx[t + (k + 1) % 3], a = id[p], b = id[q], e = Math.min(a, b) * 4294967 + Math.max(a, b), c = (edges.get(e) || 0) + 1; edges.set(e, c);
      if (a === b || c > 2) at.push([[pos[3 * p], pos[3 * p + 1], pos[3 * p + 2]], [pos[3 * q], pos[3 * q + 1], pos[3 * q + 2]]]);
    }
    return at;
  }
  /** Fill each touching edge with a sliver of material. `keep` trims the result back, so a mating face stays flat. */
  function tidy(m, keep) {
    let r = 0.12;
    for (let i = 0; i < 6; i++, r *= 1.25) {
      const at = pinches(m); if (!at.length) return m;
      const dots = at.map(([a, b]) => T(Manifold.hull([a, b].map(p => T(T(Manifold.sphere(r, 12)).rotate([17 + i * 9, 31, 11])).translate(p)))));
      let q = T(Manifold.union([m, ...dots])); if (keep) q = keep(q);
      const c = q.decompose().map(T); m = c.length > 1 ? c.reduce((a, b) => b.volume() > a.volume() ? b : a) : q;
    }
    return m;
  }

  /** The space inside a part that is at least `wall` from every surface, sockets included. */
  function insideSpace(m, wall) {
    const lean = T(m.simplify(0.04)), q = meshOf(lean), h = 0.4, f = distanceField(q.pos, q.idx, h, wall + 1.5 * h);
    const raw = Manifold.levelSet(f.sdf, f.box, h * 1.05, wall), s = T(raw.simplify(0.03)); raw.delete();
    const big = s.decompose().map(T).filter(x => x.volume() > 15);
    return big.length ? T(Manifold.union(big)) : null;
  }

  /** Triangle soup in, one solid out. */
  function load(pos, opt = {}, say) {
    say?.('Reading the mesh');
    const w = weld(pos), notes = [];
    const ext = [0, 1, 2].map(k => w.hi[k] - w.lo[k]);
    // stand it up: the longest side is the height, unless it was already turned by hand
    let up = opt.up ?? (ext[2] >= 0.8 * Math.max(...ext) ? 2 : ext[1] >= ext[0] ? 1 : 0);
    const map = up === 2 ? p => p : up === 1 ? ([x, y, z]) => [x, -z, y] : ([x, y, z]) => [-z, y, x];
    const vs = new Float32Array(w.verts.length);
    for (let i = 0; i < vs.length; i += 3) { const q = map([w.verts[i], w.verts[i + 1], w.verts[i + 2]]); vs[i] = q[0]; vs[i + 1] = q[1]; vs[i + 2] = q[2]; }
    const lo = [1e9, 1e9, 1e9], hi = [-1e9, -1e9, -1e9];
    for (let i = 0; i < vs.length; i++) { const k = i % 3; lo[k] = Math.min(lo[k], vs[i]); hi[k] = Math.max(hi[k], vs[i]); }
    const s = (opt.height || 140) / (hi[2] - lo[2]), c = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, lo[2]];
    for (let i = 0; i < vs.length; i++) { const k = i % 3; vs[i] = (vs[i] - c[k]) * s; }
    let m = opt.rebuild ? null : tryManifold(vs, w.tris), rebuilt = false;
    if (m && m.volume() < 0) { m.delete(); m = null; notes.push('The surface was inside out, so it was rebuilt.'); }
    if (m) {
      const shells = m.decompose();
      if (shells.length > 1) {
        const solid = shells.filter(x => x.volume() > 0.5), hollow = shells.some(x => x.volume() < -5);
        if (hollow) notes.push('This sculpt is hollow. The hollow was filled, because joints need solid material.');
        if (solid.length > 60) m = null;
        else { say?.('Joining overlapping pieces'); m = Manifold.union(solid); notes.push(`${solid.length} overlapping pieces were joined into one solid.`); }
      }
    }
    if (!m) {
      m = voxelRepair(vs, w.tris, Math.max(opt.voxel || 0.35, 0.2), say); rebuilt = true;
      const c = m.decompose().filter(x => x.volume() > 1);
      if (c.length) m = c.length > 1 ? Manifold.union(c) : c[0];
      notes.push('The mesh had holes or bad edges, so a clean skin was rebuilt from it. Detail finer than about 0.4 mm is softened.');
    }
    if (m.numTri() > 700000) { m = m.simplify(0.01); }
    const loose = m.decompose();
    if (loose.length > 1) notes.push(`${loose.length} separate pieces don't touch each other. Joints are cut in the piece they sit in.`);
    return { solid: m, notes, rebuilt, up };
  }

  // ------------------------------------------------------------------ finding the joints
  function slices(m, z) {
    const cs = m.slice(z), out = [];
    for (const c of cs.decompose()) {
      const a = c.area(), b = c.bounds();
      if (a > 2.5) {
        let sx = 0, sy = 0, A = 0;
        for (const p of c.toPolygons()) for (let i = 0; i < p.length; i++) { const q = p[(i + 1) % p.length], k = p[i][0] * q[1] - q[0] * p[i][1]; A += k; sx += (p[i][0] + q[0]) * k; sy += (p[i][1] + q[1]) * k; }
        out.push({ a, x: sx / (3 * A), y: sy / (3 * A), x0: b.min[0], x1: b.max[0], y0: b.min[1], y1: b.max[1], z });
      }
      c.delete();
    }
    cs.delete();
    return out;
  }

  /** Joint positions read from the shape itself; only what cannot be seen falls back to proportions. */
  function detect(m) {
    const bb = m.boundingBox(), H = bb.max[2] - bb.min[2], step = H / 110, notes = [], rows = [];
    for (let z = step / 2; z < H; z += step) rows.push({ z, c: slices(m, z) });
    const at = f => rows[clamp(Math.round(f * H / step - 0.5), 0, rows.length - 1)];
    // the midline, from the middle of the outline at every height
    const mids = rows.filter(r => r.c.length).map(r => (Math.min(...r.c.map(c => c.x0)) + Math.max(...r.c.map(c => c.x1))) / 2).sort((a, b) => a - b);
    const mx = mids[mids.length >> 1] ?? 0;
    const core = r => r.c.filter(c => c.x0 < mx && c.x1 > mx).sort((a, b) => b.a - a.a)[0];
    const L = { }, sure = {};
    // legs: two separate outlines either side of the midline
    let crotch = null;
    for (const r of rows) {
      if (r.z > 0.62 * H) break;
      const big = core(r);
      if (r.z > 0.2 * H && !big && r.c.length >= 2) crotch = r.z;
    }
    const legs = crotch !== null;
    if (!legs) { crotch = 0.47 * H; notes.push('The legs are joined (a robe, coat or skirt), so the leg joints are switched off. Turn them on only if the legs show.'); }
    const legAt = (z, s) => at(z / H).c.filter(c => (c.x - mx) * s > 0 && !(c.x0 < mx && c.x1 > mx)).sort((a, b) => Math.abs(a.x - mx) - Math.abs(b.x - mx))[0];
    const hipZ = crotch + 0.04 * H;
    // narrowest row of the body in a height band
    const narrow = (f0, f1) => { let b = null; for (const r of rows) { if (r.z < f0 * H || r.z > f1 * H) continue; const c = core(r); if (c && (!b || c.a < b.a)) b = c; } return b; };
    const nk = narrow(0.78, 0.92), neck = nk ? [nk.x, nk.y, nk.z] : [mx, 0, 0.86 * H];
    const wa = narrow(0.585, 0.635);
    L.neck = neck; L.waist = wa ? [mx, wa.y, Math.max(wa.z, hipZ + 0.1 * H)] : [mx, 0, 0.62 * H];
    const width = bb.max[0] - bb.min[0];
    for (const [k, s] of [['L', 1], ['R', -1]]) {
      const top = legAt(crotch - 0.04 * H, s), g = at(hipZ / H), body = core(g);
      const lx = top ? top.x : mx + s * 0.045 * H;
      L['hip' + k] = [lx, body ? body.y : 0, hipZ];
      const pt = z => { const c = legAt(z, s); return c ? [c.x, c.y, z] : [lx, 0, z]; };
      // the knee sits a fixed share of the way from hip to floor; the boot joint at the narrowest shin above the foot
      L['knee' + k] = pt((hipZ * 0.55 + 0.28 * H) / 2);
      let bt = null;
      for (const r of rows) { if (r.z < 0.055 * H || r.z > 0.13 * H) continue; const c = legAt(r.z, s); if (c && (!bt || c.a < bt.a)) bt = { ...c }; }
      L['ankle' + k] = bt ? [bt.x, bt.y, bt.z] : pt(0.08 * H);
      // arms hanging or held out: outlines outside the body, followed up to the armpit
      let path = [];
      for (const r of rows) {
        if (r.z < 0.25 * H || r.z > 0.86 * H) continue;
        const c = r.c.filter(c => (c.x - mx) * s > 0 && !(c.x0 < mx && c.x1 > mx)).sort((a, b) => Math.abs(b.x - mx) - Math.abs(a.x - mx))[0];
        const lg = legAt(r.z, s);
        if (!c || (r.z < crotch && lg && c.x === lg.x)) continue;
        if (path.length && Math.hypot(c.x - path.at(-1).x, c.y - path.at(-1).y) > 0.07 * H) continue;
        path.push(c);
      }
      let S, E, W, how = 'free';
      const horizontal = width > 0.55 * H;
      if (!horizontal && path.length * step > 0.17 * H) {
        const tip = path[0], pit = path.at(-1), r = Math.sqrt(pit.a / Math.PI), q = path[Math.max(0, path.length - 6)];
        const d = V.norm([pit.x - q.x, pit.y - q.y, pit.z - q.z]);
        // follow the arm's own line up until the skin above is one arm-radius away
        S = [pit.x, pit.y, pit.z];
        for (let i = 0; i < 24; i++) {
          const roof = m.rayCast([S[0], S[1], H + 5], [S[0], S[1], 0])[0]?.position[2] ?? 0.82 * H, gap = roof - 1.02 * r - S[2];
          if (gap < 0.3) break;
          S = V.add(S, V.mul(d, Math.min(gap, 0.6) / Math.max(d[2], 0.4)));
        }
        const all = [[tip.x, tip.y, tip.z - step / 2], ...path.map(c => [c.x, c.y, c.z]), S], len = [0];
        for (let i = 1; i < all.length; i++) len.push(len[i - 1] + V.len(V.sub(all[i], all[i - 1])));
        const tot = len.at(-1), go = f => { const t = tot * (1 - f); let i = 1; while (i < len.length - 1 && len[i] < t) i++; return V.lerp(all[i - 1], all[i], (t - len[i - 1]) / (len[i] - len[i - 1])); };
        E = go(0.43);
        // the wrist is the thinnest place near three quarters of the way down
        let b = null; path.forEach((c, i) => { const f = 1 - len[i + 1] / tot; if (f > 0.66 && f < 0.84) { const v = c.a * (1 + 4 * Math.abs(f - 0.75)); if (!b || v < b.v) b = { v, p: [c.x, c.y, c.z] }; } });
        W = b ? b.p : go(0.75);
      } else if (horizontal) {
        // arms straight out: slice across the figure instead
        how = 'out';
        const t = m.transform(frame([0, 0, -s], [0, 1, 0], [s, 0, 0], [0, 0, 0])), e = s > 0 ? bb.max[0] : -bb.min[0], p = [];
        for (let x = e - step / 2; x > 0.03 * H; x -= step) {
          const c = slices(t, x).filter(c => Math.abs(c.x) > 0.6 * H).sort((a, b) => b.a - a.a)[0];
          if (!c) continue;
          const h = c.x1 - c.x0, z = Math.abs(c.x);
          if (p.length > 6 && h > 1.7 * Math.max(...p.slice(-6, -2).map(q => q.h)) + 1) break;
          p.push({ p: [s * x, c.y, s > 0 ? -c.x * -1 * Math.sign(c.x) : z], h, a: c.a, z });
          p.at(-1).p[2] = z;
        }
        t.delete();
        const n = p.length; S = p[Math.max(0, n - 1 - Math.round(0.022 * H / step))]?.p ?? [mx + s * 0.11 * H, 0, 0.78 * H];
        const tot = n; E = p[Math.round(tot * 0.57)]?.p ?? S;
        let b = null; for (let i = Math.round(tot * 0.16); i < tot * 0.34; i++) if (!b || p[i].a < b.a) b = p[i];
        W = b?.p ?? S;
      } else {
        how = 'guess';
        const edge = z => { const c = at(z / H).c; return c.length ? s * (s > 0 ? Math.max(...c.map(c => c.x1)) : -Math.min(...c.map(c => c.x0))) : mx + s * 0.13 * H; };
        const r = 0.034 * H, y = z => { const h = span(m, [edge(z) - s * r, 0, z], [0, 1, 0]); return h ? (h.a + h.b) / 2 : 0; };
        const P = (f, k) => { const z = f * H, x = edge(z) - s * r * k; return [x, y(z), z]; };
        S = P(0.78, 1.15); E = P(0.605, 1); W = P(0.465, 0.75);
      }
      L['shoulder' + k] = S; L['elbow' + k] = E; L['wrist' + k] = W; sure['arm' + k] = how;
    }
    // a standing figure is near enough symmetrical: even out small left/right differences
    for (const j of ['hip', 'knee', 'ankle', 'shoulder', 'elbow', 'wrist']) {
      const a = L[j + 'L'], b = L[j + 'R'], q = [2 * mx - b[0], b[1], b[2]];
      if (V.len(V.sub(a, q)) < 0.035 * H) { const c = V.lerp(a, q, 0.5); L[j + 'L'] = c; L[j + 'R'] = [2 * mx - c[0], c[1], c[2]]; }
    }
    if (sure.armL === 'guess' || sure.armR === 'guess') notes.push("An arm is pressed against the body, so its joints are a guess from proportions. Check and drag them before building.");
    // which way do the toes point?
    const low = at(0.02).c, shin = at(0.1).c, my = l => l.reduce((s, c) => s + c.y * c.a, 0) / (l.reduce((s, c) => s + c.a, 0) || 1);
    const backwards = legs && my(low) - my(shin) > 0.008 * H;
    return { points: L, notes, legs, arms: sure, backwards, height: H };
  }

  // ------------------------------------------------------------------ joint parts
  const ext2 = (cs, e1, e2, o, w) => { // extrude a 2-D outline (along e1, e2) centred across the third axis
    const x = T(T(Manifold.extrude(cs, w, 0, 0, [1, 1], true)).transform(frame(e1, e2, V.cross(e1, e2), o))); return x;
  };
  const circle = (r, n = 96) => T(CrossSection.circle(r, n));
  const poly = p => { let a = 0; p.forEach((q, i) => { const n = p[(i + 1) % p.length]; a += q[0] * n[1] - n[0] * q[1]; }); return T(new CrossSection([a < 0 ? [...p].reverse() : p])); };
  const along = (m, d, o) => { // tool built on +Z, aimed along d from o
    const z = V.norm(d), x = V.norm(V.cross(Math.abs(z[2]) < 0.9 ? [0, 0, 1] : [0, 1, 0], z));
    return T(m.transform(frame(x, V.cross(z, x), z, o)));
  };
  // the space the lower part may use: everything below a V that opens by a degrees in front and b behind
  const below = (a, b, up) => { const s = up ? 1 : -1, B = 400, q = x => s * B * Math.tan(Math.min(x, 75) * RAD); return poly([[0, 0], [B, q(a)], [B, -4 * B], [-B, -4 * B], [-B, q(b)]]); };
  const rod = (d, r, from, to, o) => along(T(T(Manifold.cylinder(to - from, r, r, 48)).translate([0, 0, from])), d, o);
  const U = (...a) => T(Manifold.union(a)), minus = (a, ...b) => T(Manifold.difference([a, ...b])), and = (a, b) => T(a.intersect(b));

  function largest(m, rep, what) {
    const c = m.decompose().map(T);
    if (!c.length) throw new Error(`${what}: nothing left after the cut. Move the dot into the middle of the limb.`);
    if (c.length === 1) return m;
    c.sort((a, b) => b.volume() - a.volume());
    const lost = c.slice(1).reduce((s, x) => s + x.volume(), 0);
    if (lost > 3) rep.warn.push(`${what}: ${r1(lost)} mm³ of loose scraps were removed.`);
    return c[0];
  }
  function nearest(m, seed) {
    const c = m.decompose().map(T); if (c.length <= 1) return c[0];
    const hit = c.find(x => inside(x, seed)); if (hit) return hit;
    let b = null; for (const x of c) { const q = x.boundingBox(), d = V.len([0, 1, 2].map(k => Math.max(q.min[k] - seed[k], 0, seed[k] - q.max[k]))) - Math.cbrt(x.volume()) * 0.01; if (!b || d < b.d) b = { d, x }; }
    return b.x;
  }
  /** Smallest distance from the axis to the skin over a stretch of limb. */
  function roomAround(m, o, d, len) {
    const z = V.norm(d), x = V.norm(V.cross(Math.abs(z[2]) < 0.9 ? [0, 0, 1] : [0, 1, 0], z)), y = V.cross(z, x); let r = 99;
    for (const t of [0.3, len / 2, len]) for (let a = 0; a < 16; a++) {
      const q = V.add(V.mul(x, Math.cos(a * Math.PI / 8)), V.mul(y, Math.sin(a * Math.PI / 8)));
      r = Math.min(r, exit(m, V.add(o, V.mul(z, t)), q, 40) ?? 0);
    }
    return r;
  }

  /** Captive swivel: a flanged peg held by a split collar that is glued into the socket. */
  function swivelSize(room, cfg) {
    const g = cfg.gap, w = cfg.wall, ring = cfg.material === 'filament' ? 1.2 : 0.9;
    const neck = cfg.neck || clamp(0.36 * room, 1.25, 2.3), bore = neck + ring + g, lc = 2, lf = 1.2, z0 = 0.15;
    return { neck, flange: neck + ring, bore, lc, lf, z0, depth: z0 + lc + g + lf + g, ok: room - bore >= w, wall: room - bore };
  }
  function swivelTools(s, g, d, o, root) {
    const peg = along(U(T(T(Manifold.cylinder(root + s.z0 + s.lc + g + 0.1, s.neck, s.neck, 64)).translate([0, 0, -root])),
      T(T(Manifold.cylinder(s.lf, s.flange, s.flange, 64)).translate([0, 0, s.z0 + s.lc + g]))), d, o);
    const socket = along(T(T(Manifold.cylinder(s.depth + 1, s.bore, s.bore, 72)).translate([0, 0, -1])), d, o);
    const ring = minus(T(Manifold.cylinder(s.lc, s.bore - 0.06, s.bore - 0.06, 72)), T(T(Manifold.cylinder(s.lc + 2, s.neck + g, s.neck + g, 64)).translate([0, 0, -1])));
    // when the part is made in two halves they close round the peg themselves, so the socket is cut to its shape and needs no collar
    const clam = along(U(T(T(Manifold.cylinder(s.z0 + s.lc + 1.1, s.neck + g, s.neck + g, 72)).translate([0, 0, -1])),
      T(T(Manifold.cylinder(s.depth - s.z0 - s.lc, s.flange + g, s.flange + g, 72)).translate([0, 0, s.z0 + s.lc]))), d, o);
    const at = T(ring.translate([0, 0, s.z0]));
    const halves = [1, -1].map(k => along(T(at.trimByPlane([k, 0, 0], 0.04)), d, o));
    return { peg, socket, halves, clam };
  }

  // ------------------------------------------------------------------ build
  function build(solid, points, cfgIn, say) {
    const mat = MATERIALS[cfgIn.material] || MATERIALS.resin;
    const cfg = { ...DEFAULTS, ...cfgIn, wall: mat.wall, on: { ...DEFAULTS.on, ...(cfgIn.on || {}) } }, G = { ...points }; let g = cfg.gap;
    const parts = {}, nodes = [], hardware = [], rods = [], joints = [], warn = [];
    const rep0 = { warn };
    // rod holes: measured from printed kits when a library is given (never tighter than this material needs)
    const lib = cfg.fits || {}, acc = cfg.accuracy ?? mat.accuracy, ringMin = 1;
    const snug = cfg.rod / 2 + Math.max(mat.rodSnug / 2, acc * 0.7, lib.snug || 0), free = cfg.bore ? cfg.bore / 2 : cfg.rod / 2 + Math.max(mat.rodFree / 2, acc + 0.03, lib.free || 0);
    // which joint goes where; a joint can be switched off with 'none'
    const typeOf = id => { const k = kindOf(id); if (cfg.on[k === 'ankle' ? 'boot' : k] === false) return 'none'; const t = cfg.types?.[id]; return KINDS[k].types.includes(t) ? t : k === 'shoulder' && cfg.shoulder === 'simple' ? 'collar' : KINDS[k].types[0]; };
    const uses = id => typeOf(id) !== 'none';
    /** The gap each side for one joint: printer accuracy, room to move, and a little more on bigger parts. A ball is kept closer so it holds a pose. */
    const autoGap = type => plannedGap(type, cfg.material, acc);
    const setGap = (id, type) => { const hand = cfg.gaps?.[id]; g = cfg.exactGap ?? (hand > 0 ? clamp(hand, 0.03, 1) : autoGap(type)); };
    /** What the printer's error does to a fit: every size can be off by the accuracy, so the gap can shrink or grow by that much. */
    const fitOf = (name, gap, grips) => { const f = { name, gap: r2(gap), least: r2(gap - acc), most: r2(gap + acc), grips: !!grips }; f.state = grips ? 'ok' : f.least <= 0 ? 'binds' : f.least < 0.03 ? 'tight' : 'ok'; return f; };
    const addJoint = (id, type, o) => {
      const { fits, reach, ...rest } = o, main = fits.find(f => !f.grips) || fits[0], play = reach ? Math.round(10 * Math.atan(2 * main.gap / reach) / RAD) / 10 : 0;
      const worst = fits.find(f => !f.grips && f.state === 'binds') || fits.find(f => !f.grips && f.state === 'tight'), hand = cfg.gaps?.[id] > 0, loose = play > 8;
      const advice = worst ? `${worst.name}: ${worst.state === 'binds' ? 'may bind' : 'could be stiff'}. Use a gap of at least ${(acc + 0.03).toFixed(2)} mm.` : loose ? (hand ? 'It will move, but expect some wobble. Try a smaller gap.' : 'It will move, but expect some wobble at this printer accuracy.') : 'Should move freely.';
      joints.push({ id, key: type, type: typeInfo(id, type).name, label: jointLabel(id), ok: true, accuracy: acc, byHand: hand, fits, play, advice, state: worst ? worst.state : loose ? 'loose' : 'ok', ...rest });
    };
    const node = (id, parent, dofs, name) => nodes.push({ id, parent, dofs, name });
    const attempt = (label, fn, id) => { say?.(label); const mark = { h: hardware.length, r: rods.length, n: nodes.length, w: warn.length }; const keep = { ...parts }; try { fn(); return true; } catch (e) { hardware.length = mark.h; rods.length = mark.r; nodes.length = mark.n; for (const k in parts) delete parts[k]; Object.assign(parts, keep); for (const i of [].concat(id || [])) joints.push({ id: i, key: typeOf(i), label: jointLabel(i), type: 'skipped', ok: false, note: String(e.message || e) }); if (!id) joints.push({ label, type: 'skipped', ok: false, note: String(e.message || e) }); return false; } };
    const side = k => k === 'L' ? 1 : -1, word = k => k === 'L' ? 'left' : 'right';
    const FRONT = [0, -1, 0], UP = [0, 0, 1];
    const root = cfg.limb ? 'Upper arm left' : 'Torso'; parts[root] = solid; node(root, null, []);
    // two-part torso: the seam runs through the shoulder axes, and the neck and waist pegs are moved onto it
    const shell = cfg.torso === 'halves' || cfg.torso === 'hollow', one = cfg.sides?.length === 1;
    const seam = shell ? (uses('shoulderL') ? (one ? G['shoulder' + cfg.sides[0]][1] : (G.shoulderL[1] + G.shoulderR[1]) / 2) : G.waist[1]) : 0;
    const onSeam = y => shell && Math.abs(y - seam) <= 0.3;
    if (shell) for (const k of ['neck', 'waist']) { const q = [G[k][0], seam, G[k][2]]; if (inside(solid, q)) G[k] = q; }
    const tip = (a, b, n) => V.add(b, V.mul(V.norm(V.sub(b, a)), n));

    /** Plane cut and swivel between two parts. n points to the child. host keeps the socket. */
    function swivel({ id, parent, child, p, n, host, label, range, seed, axisName, clear = 99 }) {
      const want = typeOf(id); if (want === 'ball') return ballCut({ id, parent, child, p, n, label, seed });
      setGap(id, 'collar');
      n = V.norm(n);
      const P = parts[parent], off = V.dot(n, p);
      if (!inside(P, p)) throw new Error('the dot is outside the sculpt');
      let kid = T(P.trimByPlane(n, off)), dad;
      if (seed) {
        const all = kid.decompose().map(T), pick = nearest(kid, seed), box = m => JSON.stringify(m.boundingBox()), rest = all.filter(m => m.volume() > 0.5 && box(m) !== box(pick));
        kid = pick; dad = T(P.trimByPlane(V.mul(n, -1), -off)); if (rest.length) dad = U(dad, ...rest); dad = largest(dad, rep0, label);
      }
      else { kid = largest(kid, rep0, label); dad = largest(T(P.trimByPlane(V.mul(n, -1), -off)), rep0, label); }
      kid = T(kid.trimByPlane(n, off + Math.max(0.1, g * 0.7))); // running gap at the seam
      const hostM = host === 'child' ? kid : dad, dir = host === 'child' ? n : V.mul(n, -1);
      const s0 = V.add(p, V.mul(dir, 0.15)), room0 = roomAround(hostM, s0, dir, 3.8), s = swivelSize(room0, { ...cfg, gap: g });
      const deep = exit(hostM, s0, dir, 60) ?? 0;
      const fits = s.ok && deep > s.depth + 1 && clear > s.depth + 0.8;
      if (clear < 2) throw new Error('there is not enough limb between the two joints beside it');
      if (want !== 'rodpin' && fits) {
        const t = swivelTools(s, g, dir, p, 1.8);
        const clam = host === 'parent' && parent === 'Torso' && onSeam(p[1]);
        if (host === 'child') { kid = minus(kid, t.socket); dad = U(dad, t.peg); } else { dad = minus(dad, clam ? t.clam : t.socket); kid = U(kid, t.peg); }
        if (!clam) t.halves.forEach((h, i) => hardware.push({ name: `${label} collar ${i + 1}`, m: h, node: host === 'child' ? child : parent, glue: `the socket in the ${host === 'child' ? child : parent}` }));
        addJoint(id, 'collar', { wall: r1(s.wall), size: `peg ${r1(2 * s.neck)} mm`, reach: s.lc + s.lf, fits: [fitOf('Peg in its collar', g)] });
      } else {
        const room = Math.min(roomAround(kid, V.add(p, V.mul(n, 0.2)), n, 3), roomAround(dad, V.sub(p, V.mul(n, 0.2)), V.mul(n, -1), 3));
        if (room < snug + 0.7) throw new Error(`the limb is only ${r1(2 * room)} mm thick here, too thin for a ${cfg.rod} mm rod`);
        const L = Math.min(4, clear - 0.5, (exit(kid, V.add(p, V.mul(n, 0.2)), n, 20) ?? 0) - 0.8, (exit(dad, V.sub(p, V.mul(n, 0.2)), V.mul(n, -1), 20) ?? 0) - 0.8);
        if (L < 1.5) throw new Error('no depth for a rod here');
        kid = minus(kid, rod(n, snug, -1, L, p)); dad = minus(dad, rod(n, free, -L, 1, p));
        rods.push({ joint: label, mm: r1(2 * L - 0.4), glue: `into the ${child} only` });
        hardware.push({ name: `${label} rod`, m: rod(n, cfg.rod / 2, -L + 0.2, L - 0.2, p), node: child, metal: true });
        addJoint(id, 'rodpin', { wall: r1(room - free), size: `rod ${cfg.rod} mm`, reach: L, fits: [fitOf('Rod, turning side', free - cfg.rod / 2), fitOf('Rod, glued side', snug - cfg.rod / 2, true)], swapped: want !== 'rodpin' ? s.ok ? 'There is not enough length here for a captive swivel, so a rod swivel was used.' : `A captive swivel needs ${(Math.ceil(20 * (s.bore + cfg.wall)) / 10 + 0.1).toFixed(1)} mm of thickness and there is ${(Math.floor(20 * room0) / 10).toFixed(1)} mm, so a rod swivel was used.` : undefined });
      }
      parts[parent] = dad; parts[child] = kid;
      node(child, parent, [{ id: child + '.turn', name: axisName || 'Turn', p, axis: n, min: range[0], max: range[1] }], label);
    }

    /** Knuckle hinge on a metal rod. F is the way the lower part folds. */
    function hinge({ id, parent, child, p, up, down, F, label, bend, inner, rear = 0 }) {
      if (typeOf(id) === 'collar') return swivel({ id, parent, child, p: centreIn(parts[parent], p, down), n: down, host: 'parent', label, range: [-90, 90] });
      setGap(id, 'hinge');
      const P = parts[parent]; up = V.norm(up); down = V.norm(down);
      let Z = V.norm(V.sub(up, down)); const already = Math.acos(clamp(-V.dot(up, down), -1, 1)) / RAD;
      const fold = V.add(up, down);
      if (already > 14 && V.dot(V.norm(fold), F) > 0.2) F = fold; // follow a bend that is already sculpted
      F = V.norm(V.sub(F, V.mul(Z, V.dot(F, Z)))); const A = V.cross(F, Z);
      const s0 = span(P, p, A, 40), s1 = span(P, p, F, 40);
      if (!s0 || !s1 || s0.off > 2) throw new Error('the dot is outside the sculpt');
      p = V.add(p, V.mul(A, (s0.a + s0.b) / 2)); const s2 = span(P, p, F, 40); if (!s2) throw new Error('could not measure the limb');
      const wide = s0.b - s0.a, deep = s2.b - s2.a;
      const thick = clamp(0.36 * wide, cfg.material === 'filament' ? 2.4 : 1.8, 5), cheek = (wide - thick - 2 * g) / 2;
      if (cheek < 0.9) throw new Error(`the limb is only ${r1(wide)} mm wide here, too thin for a hinge`);
      // sit the pivot a little towards the fold, so the notch there stays small
      const back = Math.max(deep * 0.4, free + ringMin), O = V.add(p, V.mul(F, s2.b - back));
      let R = 0; for (const q of [-0.35, 0, 0.35]) for (const z of [-0.12, 0, 0.12]) { const e = span(P, V.add(O, V.add(V.mul(A, q * wide), V.mul(Z, z * deep))), F, 40); if (e && e.off < 1) R = Math.max(R, -e.a); }
      R = Math.min(R + 0.05, deep * 0.72); if (R < free + ringMin) throw new Error('the limb is too thin for a rod');
      const go = Math.max(10, bend - (already > 14 ? already : 0)), B = 400;
      const lowGap = T(below(go / 2, rear / 2).translate([0, -g / 2])), high = T(below(go / 2, rear / 2, true).translate([0, g / 2])), disc = circle(R), discG = circle(R + g);
      const X = (cs, w) => ext2(cs, F, Z, O, w);
      const kidShape = U(X(T(lowGap.subtract(discG)), B), X(T(below(go / 2, rear / 2).add(disc)), thick));
      const dadCut = U(X(T(high.subtract(disc)), B), X(T(high.add(discG)), thick + 2 * g));
      let kid = largest(and(P, kidShape), rep0, label), dad = largest(minus(P, dadCut), rep0, label);
      // rod from the hidden side, stopping short of the outer skin
      const sgn = inner, wi = span(P, O, A, 40), outE = sgn > 0 ? -wi.a : wi.b, inE = sgn > 0 ? wi.b : -wi.a, dir = V.mul(A, sgn);
      const start = -(outE - Math.max(0.8, cheek * 0.35));
      dad = minus(dad, rod(dir, snug, start, inE + 3, O)); kid = minus(kid, rod(dir, free, -wide, wide, O));
      const mm = r1(inE - start - 0.5);
      rods.push({ joint: label, mm, glue: 'with one drop at the open end only' });
      hardware.push({ name: `${label} rod`, m: rod(dir, cfg.rod / 2, start + 0.05, start + mm, O), node: parent, metal: true });
      parts[parent] = dad; parts[child] = kid;
      node(child, parent, [{ id: child + '.bend', name: rear ? 'Tip' : 'Bend', p: O, axis: V.cross(V.mul(Z, -1), F), min: -rear, max: go }], label);
      addJoint(id, rear ? 'rocker' : 'hinge', { wall: r1(cheek), size: `tongue ${r1(thick)} mm`, reach: thick, fits: [fitOf('Rod, turning side', free - cfg.rod / 2), fitOf('Each side of the tongue', g), fitOf('Rod, gripped side', snug - cfg.rod / 2, true)] });
    }

    /** A ball on a stem. o is the ball's centre in the host; d points from it to the part that carries the stem. */
    function ballTools(b, d, o, tilt) {
      const ring = cfg.material === 'filament' ? 1.2 : 0.9, n = Math.max(1.05, 0.46 * b), OR = b + g + ring, lc = 0.78 * b, slope = Math.min(Math.tan(tilt * RAD), (0.88 * b - g - n) / lc), far = 40;
      const ball = z => T(Manifold.sphere(b + z, 80)), cone = (r, len) => T(Manifold.cylinder(len, r, r + len * slope, 80));
      const seat = along(U(ball(g), T(Manifold.cylinder(far, OR + 0.06, OR + 0.06, 80)), cone(n + g, far)), d, o);
      const collar = minus(T(T(Manifold.cylinder(lc - 0.02, OR, OR, 80)).translate([0, 0, 0.02])), ball(g), cone(n + g, far));
      return { seat, halves: [1, -1].map(q => along(T(collar.trimByPlane([q, 0, 0], 0.04)), d, o)), ball: T(ball(0).translate(o)), stem: len => rod(d, n, 0, len, o), n, b, OR, lc, tilt: Math.floor(Math.atan(slope) / RAD) };
    }
    const ballSize = room => { const skin = cfg.wall - 0.3, extra = skin + (cfg.material === 'filament' ? 1.2 : 0.9) + g + 0.06, b = Math.min(3.2, room - extra); if (b < 1.9) throw new Error(`a ball needs ${(Math.ceil(20 * (1.9 + extra)) / 10).toFixed(1)} mm of thickness and there is ${(Math.floor(20 * room) / 10).toFixed(1)} mm. Try a swivel here`); return b; };
    const collars = (t, label, node, where) => t.halves.forEach((h, i) => hardware.push({ name: `${label} collar ${i + 1}`, m: h, node, glue: where }));

    /** Neck, waist, wrist and boot: the seam is part of a sphere round the ball, so the parts slide over each other as they tilt. */
    function ballCut({ id, parent, child, p, n, label, seed }) {
      n = V.norm(n); setGap(id, 'ball'); const P = parts[parent], off = V.dot(n, p); if (!inside(P, p)) throw new Error('the dot is outside the sculpt');
      const x = V.norm(V.cross(Math.abs(n[2]) < 0.9 ? [0, 0, 1] : [0, 1, 0], n)), y = V.cross(n, x); let far = 0, room = 99;
      for (let a = 0; a < 24; a++) { const q = V.add(V.mul(x, Math.cos(a * Math.PI / 12)), V.mul(y, Math.sin(a * Math.PI / 12))); const e = exit(P, p, q, 40); far = Math.max(far, e); room = Math.min(room, e); }
      const up = 0.8 * far, o = V.sub(p, V.mul(n, up)), rho = Math.hypot(up, far) + 0.1; if (!inside(P, o)) throw new Error('there is no solid material for the ball seat');
      room = Math.min(room, roomAround(P, o, n, up)); const b = ballSize(room), t = ballTools(b, n, o, far > 7 ? 14 : 22);
      const cap = z => T(T(Manifold.sphere(rho + z, 128)).translate(o));
      let kid = T(P.trimByPlane(n, off)); kid = seed ? nearest(kid, seed) : largest(kid, rep0, label);
      let dad = largest(U(minus(P, kid), and(kid, cap(0))), rep0, label); kid = largest(minus(kid, cap(g)), rep0, label);
      dad = minus(dad, t.seat); kid = U(kid, t.ball, t.stem(rho + g + 2.2));
      parts[parent] = dad; parts[child] = kid; collars(t, label, parent, `the seat in the ${parent}`);
      node(child, parent, [{ id: child + '.turn', name: 'Turn', p: o, axis: n, min: id === 'neck' || id === 'waist' ? -80 : -180, max: id === 'neck' || id === 'waist' ? 80 : 180 },
        { id: child + '.nod', name: 'Tilt forward and back', p: o, axis: [-1, 0, 0], min: -t.tilt, max: t.tilt }, { id: child + '.lean', name: 'Tilt sideways', p: o, axis: [0, 1, 0], min: -t.tilt, max: t.tilt }], label);
      addJoint(id, 'ball', { wall: r1(room - t.OR), size: `ball ${r1(2 * b)} mm`, fits: [fitOf('Ball in its seat', g), fitOf('Between the two parts', g)] });
    }

    /** Shoulder ball: the seat is in the arm, on a stud glued into the chest. */
    function shoulderBall({ id, k, s, S, H, R, P, kid, cut, label }) {
      const b = ballSize(Math.min(R, 6)), t = ballTools(b, H, S, 26), nm = 'Upper arm ' + word(k), into = 4.5;
      if ((exit(P, S, H, 90) ?? 0) < R + g + into + 1) throw new Error('not enough chest for the stud');
      let dad = largest(minus(P, ...cut), rep0, label); dad = minus(dad, rod(H, t.n + 0.07, 0, R + g + into, S));
      kid = largest(minus(largest(kid, rep0, label), t.seat), rep0, label); if ((R + 0.1) < t.lc + 0.2) throw new Error('the shoulder is too small for a ball');
      parts.Torso = dad; parts[nm] = kid; collars(t, label, nm, `the seat in the ${nm}`);
      hardware.push({ name: `${label} stud`, m: U(t.ball, t.stem(R + g + into - 0.2)), node: 'Torso', block: true, glue: 'the hole in the chest' });
      node(nm, 'Torso', [{ id: 'arm' + k + '.swing', name: 'Swing forward', p: S, axis: [-1, 0, 0], min: -50, max: 170 }, { id: 'arm' + k + '.raise', name: 'Lift sideways', p: S, axis: [0, -s, 0], min: 0, max: t.tilt }], label);
      addJoint(id, 'ball', { size: `ball ${r1(2 * b)} mm`, wall: r1(R - t.OR), fits: [fitOf('Ball in its seat', g)] });
    }

    /** The middle of the body that stays clear of both legs through every swing and spread, and while the legs are slid on from the sides. */
    function keepUnswept(P, body, legs, S, { half, R, C, tilt }) {
      const slack = 0.2, pad = g + slack, box = Manifold.cube([2 * (half + 6), 60, 2 * R + 4], true);
      // only what the cut threw away is tested, plus a thin overlap with the body so the two join cleanly
      const core = body.simplify(0.05), inner = T(T(T(T(core).translate([0, 0, 0.15])).intersect(T(T(core).translate([0, 0.15, 0])))).intersect(T(T(core).translate([0, -0.15, 0]))));
      let keep = T(minus(and(P, T(T(box).translate(V.add(C, [0, 0, 1])))), inner).simplify(0.02));
      legs.forEach((leg, i) => {
        const q = i ? -1 : 1, o = S[i], grow = 1 + pad / R, reach = T(T(Manifold.cube([2 * (half + 11), 2 * R + 8, 2 * R + 8], true)).translate(C));
        const raw = T(T(and(leg, reach).simplify(0.1)).translate(V.mul(o, -1))), l = T(U(raw, T(raw.scale(grow)), T(raw.scale(2 - grow))).simplify(0.05));
        const pose = (k, z, dx) => T(T(l.transform(matMul(rotAbout([0, 0, 0], [-1, 0, 0], k), rotAbout([0, 0, 0], [0, -q, 0], z)))).translate([o[0] + dx, o[1], o[2]]));
        const cut = m => { if (!keep.isEmpty()) keep = minus(keep, m); };
        cut(pose(0, 0, 0)); cut(pose(0, 0, q * pad));
        for (let x = 1; x <= 2 * half + 8; x += 1) cut(pose(0, 0, q * x));
        for (const k of [cfg.kick + 2, ...Array.from({ length: Math.floor((cfg.kick + 30) / 5) + 1 }, (_, i) => 5 * i - 30)]) for (const z of [0, tilt / 2, tilt]) cut(pose(k, z, -q * pad));
      });
      return keep.isEmpty() ? [] : keep.decompose().map(T).filter(m => m.volume() > 2);
    }

    /** T-joint: a flat link hinges on a rod inside the thigh, and its peg swivels in the crotch, held by a split collar. */
    function pinnedHip({ k, q, nm, label, leg, o, L, half, sw, eye, spread, pockets, C }) {
      const IN = [-q, 0, 0], thick = cfg.material === 'filament' ? 2.8 : 2.4, hw = sw.neck, seat = V.add(C, [q * half, 0, 0]), t = swivelTools(sw, g, IN, seat, -g), X = (cs, w) => ext2(cs, IN, UP, o, w), nl = `Hip link ${word(k)}`;
      let link = U(X(circle(eye), thick), X(poly([[0, -hw], [L + g + 0.08, -hw], [L + g + 0.08, hw], [0, hw]]), thick), t.peg);
      const fan = [circle(eye + g)], bar = [[0, -hw - g], [L + 6, -hw - g], [L + 6, hw + g], [0, hw + g]]; for (let a = -3; a <= spread + 3; a += 3) fan.push(T(poly(bar).rotate(a)));
      let kid = largest(minus(leg, X(T(CrossSection.union(fan)), thick + 2 * g)), rep0, label);
      const fr = exit(leg, o, FRONT, 40), bk = exit(leg, o, [0, 1, 0], 40), st = -(fr - 1.1); kid = minus(kid, rod([0, 1, 0], snug, st, bk + 3, o)); link = minus(link, rod([0, 1, 0], free, -12, 12, o));
      const mm = r1(bk - st - 0.5); rods.push({ joint: label, mm, glue: 'with one drop at the open end only' });
      parts[nl] = link; parts[nm] = kid; pockets.push(t.socket);
      node(nl, trunk, [{ id: nm + '.kick', name: 'Swing forward', p: o, axis: [-1, 0, 0], min: -28, max: cfg.kick }], label);
      node(nm, nl, [{ id: nm + '.spread', name: 'Spread sideways', p: o, axis: [0, -q, 0], min: 0, max: spread }], label);
      hardware.push({ name: `${label} rod`, m: rod([0, 1, 0], cfg.rod / 2, st + 0.05, st + mm, o), node: nm, metal: true });
      t.halves.forEach((h, i) => hardware.push({ name: `${label} collar ${i + 1}`, m: h, node: trunk, glue: `the hole through the crotch, on the ${word(k)}` }));
      addJoint('hip' + k, 'tdisc', { size: `disc ${r1(2 * eye)} mm, peg ${r1(2 * sw.neck)} mm`, wall: r1(Math.min(fr, bk) - eye - g), reach: sw.lc + sw.lf, fits: [fitOf('Peg in the body', g), fitOf('Each side of the disc', g), fitOf('Rod, turning side', free - cfg.rod / 2), fitOf('Rod, gripped side', snug - cfg.rod / 2, true)] });
    }

    /** Ball hips, with a ball at the centre of each thigh top: on one bar through the crotch, or on a separate stud for each leg. */
    function barbellHips() {
      const kindH = typeOf('hipL'), studs = kindH === 'ball', pinned = kindH === 'tdisc'; setGap('hipL', kindH); let half = 2.2; const P = parts[trunk], a = G.hipL, b0 = G.hipR, C = V.lerp(a, b0, 0.5), sx = Math.abs(a[0] - b0[0]) / 2, spread = cfg.spread;
      if (!inside(P, C)) throw new Error('the hip dots are outside the body');
      let front = 0; for (const x of [a[0], b0[0], C[0]]) for (const d of [FRONT, [0, 1, 0]]) front = Math.max(front, exit(P, [x, C[1], C[2]], d, 40));
      const top = trunk === 'Pelvis' ? parts[trunk].boundingBox().max[2] - C[2] - 1.6 : 99, R = Math.min(front / Math.cos(cfg.kick / 2 * RAD) + 0.1, 14, top);
      const S = [1, -1].map(q => [C[0] + q * sx, C[1], C[2]]), room = Math.min(...S.flatMap(o => [FRONT, [0, 1, 0]].map(d => exit(P, o, d, 40)))), b = pinned ? 3 : ballSize(Math.min(room, R));
      const T0 = S.map((o, i) => ballTools(b, [i ? 1 : -1, 0, 0], o, spread));
      // separate studs get a wider crotch, so each one has a deep pocket to be glued into
      if (studs) half = Math.min(3.6, sx - T0[0].lc - 0.4);
      const sw0 = swivelSize(5, { ...cfg, gap: g }), sw = { ...sw0, z0: sw0.z0 + g, depth: sw0.depth + g }, eye = Math.min(free + 1.5, 2.6); if (pinned) half = sw.z0 + sw.lc + g + sw.lf + 0.12;
      const L = sx - half; if (pinned && L < eye + g) throw new Error('the hips are too close together for a T-joint. Move the hip dots outwards, or use the T-bar');
      if (studs && half < 2.4) throw new Error('the hips are too close together for separate studs. Move the hip dots outwards, or use the barbell ball');
      if (!pinned && L < T0[0].lc + 0.3) throw new Error('the hips are too close together for a ball. Move the hip dots outwards, or use the T-bar');
      if (R < b + 3) throw new Error('not enough height between the waist and hips. Raise the waist or lower the hips');
      const B = 200, X = (cs, w, x) => ext2(cs, FRONT, UP, [x, C[1], C[2]], w), low = below(cfg.kick / 2, 14), high = T(below(cfg.kick / 2, 14, true).translate([0, g / 2])), ang = (pinned ? spread : T0[0].tilt) * RAD;
      const shapes = S.map((o, i) => { const q = i ? -1 : 1, ball = z => T(T(Manifold.sphere(R + z, 128)).translate(o));
        // the inner face leans back above the ball, so the thigh can spread without meeting the crotch
        const face = T(T(poly([[-L, -B], [B, -B], [B, B], [-L, B]])).intersect(poly([[-L / Math.cos(ang) - B * Math.tan(ang), -B], [B, -B], [B, B], [-L / Math.cos(ang) + B * Math.tan(ang), B]])));
        const leg = U(and(ball(0), ext2(face, [q, 0, 0], UP, o, B)), X(low, B, C[0] + q * (half + B / 2)), minus(X(low, B, C[0] + q * (0.2 + B / 2)), ball(g)));
        const gone = U(and(ball(g), X(T(CrossSection.square(2 * B, true)), B, C[0] + q * (half - g + B / 2))), minus(X(high, B, C[0] + q * B / 2), ball(0)));
        return { leg: nearest(and(P, leg), G['knee' + (i ? 'R' : 'L')]), gone };
      });
      // between the legs only the crotch inside both spheres stays with the body
      let body = largest(minus(P, ...shapes.map(x => x.gone)), rep0, 'Hips');
      // the cut also frees a ring between the two spheres that belongs to neither leg: the body keeps whatever part of it no leg ever passes through
      body = largest(U(body, ...keepUnswept(P, body, shapes.map(x => x.leg), S, { half, R, C, tilt: ang / RAD })), rep0, 'Hips');
      { const bb = body.boundingBox(), hull3 = T(T(Manifold.cube(V.sub(bb.max, bb.min).map(x => x + 4))).translate(bb.min.map(x => x - 2))), specks = minus(hull3, body).decompose().map(T).filter(m => m.volume() < 1).filter(m => { const x = m.boundingBox(); return x.min.every((v, i) => v > bb.min[i] - 1.9); }).map(m => m.boundingBox()); if (specks.length) body = U(body, ...specks.map(x => T(T(Manifold.cube(V.sub(x.max, x.min).map(d => d + 0.04))).translate(x.min.map(d => d - 0.02))))); }
      const bar = studs ? [] : [rod([1, 0, 0], b, -half + 0.15, half - 0.15, C)], pockets = [], deep = half - 0.4;
      shapes.forEach(({ leg }, i) => { const k = i ? 'R' : 'L', nm = 'Thigh ' + word(k), t = T0[i], label = `Hip ${word(k)}`, q = i ? -1 : 1;
        if (!inside(leg, S[i])) throw new Error('the leg is too thin at the hip');
        if (pinned) { pinnedHip({ k, q, nm, label, leg, o: S[i], L, half, sw, eye, spread, pockets, C }); return; }
        parts[nm] = largest(minus(leg, t.seat), rep0, label); if (studs) {
          const mouth = V.add(C, [q * half, 0, 0]);
          hardware.push({ name: `${label} stud`, m: U(t.ball, t.stem(sx - half + 0.5), rod([-q, 0, 0], b, 0.15, deep - 0.05, mouth)), node: trunk, block: true, glue: `the pocket on the ${word(k)} of the crotch` });
          pockets.push(rod([-q, 0, 0], b + 0.08, -1, deep, mouth));
        } else bar.push(t.ball, t.stem(sx - half + 0.5));
        collars(t, label, nm, `the seat in the ${nm}`);
        node(nm, trunk, [{ id: nm + '.kick', name: 'Swing forward', p: S[i], axis: [-1, 0, 0], min: -28, max: cfg.kick }, { id: nm + '.spread', name: 'Spread sideways', p: S[i], axis: [0, -q, 0], min: 0, max: t.tilt }], label);
        addJoint('hip' + k, studs ? 'ball' : 'barbell', { size: `ball ${r1(2 * b)} mm`, wall: r1(room - t.OR), fits: [fitOf('Ball in its seat', g), fitOf('Between leg and body', g)] });
      });
      parts[trunk] = minus(body, ...(studs || pinned ? pockets : [rod([1, 0, 0], b + 0.08, -half - 1, half + 1, C)]));
      if (!studs && !pinned) hardware.push({ name: 'Hip barbell', m: U(...bar), node: trunk, block: true, glue: 'the hole through the crotch' });
    }

    // ---- shoulders
    for (const k of cfg.sides || ['L', 'R']) if (uses('shoulder' + k)) attempt(`Shoulder ${word(k)}`, () => {
      const id = 'shoulder' + k, want = typeOf(id); setGap(id, want);
      const s = side(k), S = G['shoulder' + k], E = G['elbow' + k], W = G['wrist' + k], label = `Shoulder ${word(k)}`, P = parts.Torso, H = [-s, 0, 0];
      if (!inside(P, S)) throw new Error('the dot is outside the sculpt');
      const arm = V.norm(V.sub(E, S)), flat = Math.abs(arm[0]) > 0.75;
      // radius of the shoulder ball: enough to cover the skin above, in front and behind
      const reach = [exit(P, S, UP, 30), exit(P, S, FRONT, 30), exit(P, S, [0, 1, 0], 30)].map(x => x ?? 5);
      const need = Math.max(...reach.slice(1), Math.min(reach[0], 1.4 * Math.max(reach[1], reach[2])));
      const inward = exit(P, S, H, 90) ?? 0, sw = swivelSize(5, { ...cfg, gap: g });
      const universal = want !== 'collar';
      let R = clamp(need + 0.2, 3.6, 9);
      const roomIn = Math.min(inward, Math.abs(S[0] - G.neck[0]) - 0.3);
      if (universal) R = Math.min(R, roomIn - sw.depth - 0.2);
      if (universal && R < 3.6) throw new Error('not enough chest beside this shoulder for a two-way joint. Try the simple swivel');
      const plane = universal ? S : V.add(S, V.mul(H, Math.min(0.35 * R, 2)));
      // the arm's own space: outside the shoulder, and below it out to the arm's inner side, so no sliver of arm stays on the body
      const hang = Math.abs(arm[0]) < 0.7 && arm[2] < 0, tilt = hang ? Math.max(0, s * arm[0]) / -arm[2] : 0;
      const half = universal && hang ? Math.min(clamp(exit(P, V.lerp(S, E, 0.6), H, 30), 2.5, exit(P, V.lerp(S, E, 0.6), [s, 0, 0], 30) * 1.25) + 0.15, R * 0.98) : 0, big = 300;
      // how far the arm reaches in past the shoulder centre at a given drop: nothing beside the ball, all of it below the armpit
      const inset = z => half * clamp((z / R - 0.6) / 0.9, 0, 1) - tilt * z, drops = [0, 0.6, 0.8, 1, 1.25, 1.5].map(q => q * R);
      const zone = pad => ext2(poly([[-pad, big], ...drops.map(z => [-inset(z) - pad, -z]), [-inset(big) - pad, -big], [big * 4, -big], [big * 4, big]]), [s, 0, 0], UP, S, big);
      // the chest is cleared by a turned shape round the swing axis, so the arm's inner side never catches it
      const turned = (pad, rho) => { const l = [[0, 60], [0, -pad]]; for (let q = 1; q <= 14; q++) { const r = rho * q / 14, z0 = Math.sqrt(Math.max(r * r - (R + 1) ** 2, 0)); let m = -99; for (let t = 0; t <= 6; t++) m = Math.max(m, inset(z0 + (r - z0) * t / 6)); l.push([r, -m - pad]); } l.push([rho, 60]); return along(T(Manifold.revolve(poly(l), 128)), [s, 0, 0], S); };
      const claim = (m, pad) => half ? and(m, zone(pad)) : T(m.trimByPlane([s, 0, 0], s * plane[0] - pad));
      let kid = nearest(claim(P, 0), V.lerp(S, E, 0.6)), slit = null;
      // an arm that is still stuck to the body: free it along its own outline
      const pts = [S, E, W, tip(E, W, V.len(V.sub(E, W)) * 0.55)], rs = pts.map((q, i) => {
        if (i === 3) return null; const o = [exit(P, q, [s, 0, 0], 30), exit(P, q, FRONT, 12), exit(P, q, [0, 1, 0], 12)].map(x => x ?? 3); return clamp(Math.max(o[0], Math.min(o[1], 1.3 * o[0]), Math.min(o[2], 1.3 * o[0])) + 0.25, 2, 10);
      }); rs[3] = rs[2] * 1.2;
      const sleeve = pad => { const l = []; for (let i = 0; i < 3; i++) { const b = []; for (const q of [i, i + 1]) for (const x of [0, 40]) b.push(T(T(Manifold.sphere(rs[q] + pad, 32)).translate(V.add(pts[q], [s * x * (flat ? 0 : 1), 0, 0])))); l.push(T(Manifold.hull(b))); } return U(...l); };
      // touching area between the arm and the rest of the body below the armpit: push the arm in a little and see what it hits
      const nudge = 0.3, low = T(T(kid.translate([-s * nudge, 0, 0])).trimByPlane([0, 0, -1], -(S[2] - 2.3 * R))), touch = flat ? 0 : and(low, minus(P, kid)).volume() / nudge;
      if (touch > 12) {
        const tight = sleeve(0); kid = nearest(and(kid, tight), V.lerp(S, E, 0.6));
        slit = claim(sleeve(Math.max(g, 0.3)), 0);
        warn.push(`${label}: the arm is joined to the body, so it was cut free along a smooth line. Check the inside of the sleeve.`);
      }
      const cut = [kid]; if (slit) cut.push(slit);
      if (universal) {
        const ball = z => T(T(Manifold.sphere(R + z, 96)).translate(S));
        const lump = and(P, ball(0));
        kid = U(kid, lump); cut.push(ball(g)); if (half && !slit) cut.push(nearest(claim(P, g), V.lerp(S, E, 0.6)));
        if (half) cut.push(turned(g, 0.85 * V.len(V.sub(E, S))));
        if (want === 'ball') { shoulderBall({ id, k, s, S, H, R, P, kid, cut, label }); return; }
        const thick = cfg.material === 'filament' ? 2.8 : 2.4, eye = Math.min(free + 1.5, 0.5 * R), hw = sw.neck, V2 = UP;
        const seat = V.add(S, V.mul(H, R + g)), t = swivelTools(sw, g, H, seat, 0);
        const X = (cs, w) => ext2(cs, H, V2, S, w);
        let link = U(X(circle(eye), thick), X(poly([[0, -hw], [R + g + 0.1, -hw], [R + g + 0.1, hw], [0, hw]]), thick), t.peg);
        // the slot the link swings through as the arm lifts
        const fan = [circle(eye + g)], bar = [[0, -hw - g], [R + 2, -hw - g], [R + 2, hw + g], [0, hw + g]];
        const lean = Math.acos(clamp(-arm[2], -1, 1)) / RAD, drop = lean > 12 ? Math.round(Math.min(lean, 85)) : 0, lift = Math.round(Math.max(cfg.raise - (lean > 45 ? lean : 0), 15));
        for (let q = -3 - drop; q <= lift + 3; q += 4) fan.push(T(poly(bar).rotate(q)));
        kid = minus(kid, X(T(CrossSection.union(fan)), thick + 2 * g));
        let dad = largest(minus(P, ...cut), rep0, label); // the flat part of the link has corners, so the mouth of a closed-round socket is opened a little to clear them
        const mouth = along(T(T(Manifold.cylinder(1.8 + g, Math.hypot(hw, thick / 2) + g, Math.hypot(hw, thick / 2) + g, 72)).translate([0, 0, -1])), H, seat);
        dad = minus(dad, ...(onSeam(S[1]) ? [t.clam, mouth] : [t.socket]));
        kid = largest(kid, rep0, label);
        const fr = exit(P, S, FRONT, 30) ?? R, bk = exit(P, S, [0, 1, 0], 30) ?? R, st = -(fr - 1.1);
        kid = minus(kid, rod([0, 1, 0], snug, st, bk + 3, S)); link = minus(link, rod([0, 1, 0], free, -9, 9, S));
        const mm = r1(bk - st - 0.5), nm = `Shoulder link ${word(k)}`;
        rods.push({ joint: label, mm, glue: 'with one drop at the open end only' });
        parts.Torso = dad; parts['Upper arm ' + word(k)] = kid; parts[nm] = link;
        node(nm, 'Torso', [{ id: nm + '.swing', name: 'Swing forward', p: S, axis: [-1, 0, 0], min: -50, max: 170 }], label);
        node('Upper arm ' + word(k), nm, [{ id: 'arm' + k + '.raise', name: 'Lift sideways', p: S, axis: [0, -s, 0], min: -drop, max: lift }], label);
        hardware.push({ name: `${label} rod`, m: rod([0, 1, 0], cfg.rod / 2, st + 0.05, st + mm, S), node: 'Upper arm ' + word(k), metal: true });
        if (!onSeam(S[1])) t.halves.forEach((h, i) => hardware.push({ name: `${label} collar ${i + 1}`, m: h, node: 'Torso', glue: 'the shoulder socket in the Torso' }));
        addJoint(id, 'disc', { size: `disc ${r1(2 * eye)} mm, peg ${r1(2 * sw.neck)} mm`, reach: sw.lc + sw.lf, fits: [fitOf('Peg in the body', g), fitOf('Each side of the disc', g), fitOf('Rod, turning side', free - cfg.rod / 2), fitOf('Rod, gripped side', snug - cfg.rod / 2, true)] });
      } else {
        let dad = largest(minus(P, ...cut), rep0, label); kid = largest(T(kid.trimByPlane([s, 0, 0], s * plane[0] + 0.1)), rep0, label);
        const z = swivelSize(Math.min(6, need), { ...cfg, gap: g }), t = swivelTools(z, g, H, plane, 1.8);
        if ((exit(dad, V.add(plane, V.mul(H, 0.2)), H, 60) ?? 0) < z.depth + 1) throw new Error('not enough chest for the socket');
        parts.Torso = minus(dad, onSeam(plane[1]) ? t.clam : t.socket); parts['Upper arm ' + word(k)] = U(kid, t.peg);
        node('Upper arm ' + word(k), 'Torso', [{ id: 'arm' + k + '.swing', name: 'Swing forward', p: plane, axis: [-1, 0, 0], min: -180, max: 180 }], label);
        if (!onSeam(S[1])) t.halves.forEach((h, i) => hardware.push({ name: `${label} collar ${i + 1}`, m: h, node: 'Torso', glue: 'the shoulder socket in the Torso' }));
        addJoint(id, 'collar', { size: `peg ${r1(2 * z.neck)} mm`, reach: z.lc + z.lf, fits: [fitOf('Peg in the body', g)] });
      }
    }, 'shoulder' + k);

    // ---- neck and waist
    if (uses('neck')) attempt('Neck', () => swivel({ id: 'neck', parent: 'Torso', child: 'Head', p: G.neck, n: UP, host: shell ? 'parent' : 'child', label: 'Neck', range: [-90, 90], seed: V.add(G.neck, [0, 0, 9]) }), 'neck');
    let trunk = 'Torso';
    if (uses('waist')) if (attempt('Waist', () => swivel({ id: 'waist', parent: 'Torso', child: 'Pelvis', p: G.waist, n: [0, 0, -1], host: 'parent', label: 'Waist', range: [-90, 90], seed: V.sub(G.waist, [0, 0, 9]) }), 'waist')) trunk = 'Pelvis';

    // ---- hips: both legs on one hidden axle through a crotch piece
    let hips = false;
    const hipType = typeOf('hipL');
    if (hipType !== 'tbar' && hipType !== 'none') hips = attempt('Hips', barbellHips, ['hipL', 'hipR']);
    if (hipType === 'tbar') hips = attempt('Hips', () => {
      setGap('hipL', 'collar');
      const P = parts[trunk], a = G.hipL, b = G.hipR, C = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2], half = 2.5;
      if (!inside(P, C)) throw new Error('the hip dots are outside the body');
      let R = 0; for (const x of [a[0], b[0], C[0]]) for (const d of [FRONT, [0, 1, 0]]) R = Math.max(R, exit(P, [x, C[1], C[2]], d, 40) ?? 0);
      const top = V.sub(trunk === 'Pelvis' ? G.waist : V.add(C, [0, 0, 60]), C)[2];
      R = Math.min(R / Math.cos(cfg.kick / 2 * RAD) + 0.1, 14, top - (trunk === 'Pelvis' ? 1.5 : 0));
      const s = swivelSize(5, { ...cfg, gap: g }); if (R < s.bore + cfg.wall) throw new Error('not enough height between the waist and hips. Raise the waist or lower the hips');
      const X = (cs, w, x) => ext2(cs, FRONT, UP, [x, C[1], C[2]], w), B = 200;
      const low = below(cfg.kick / 2, 14), high = T(below(cfg.kick / 2, 14, true).translate([0, g / 2])), disc = circle(R), discG = circle(R + g), legShape = T(low.add(disc)), outer = T(low.subtract(discG));
      const legs = [1, -1].map(q => {
        const shape = U(X(legShape, B, C[0] + q * (half + B / 2)), X(outer, B, C[0] + q * (0.2 + B / 2)));
        return nearest(and(P, shape), G['knee' + (q > 0 ? 'L' : 'R')]);
      });
      const wide = T(high.add(discG)), cutL = [1, -1].map(q => X(wide, B, C[0] + q * (half - 0.15 + B / 2)));
      let body = largest(minus(P, ...cutL, X(T(high.subtract(disc)), B, C[0])), rep0, 'Hips');
      const axle = [], names = [];
      legs.forEach((leg, i) => {
        const q = i ? -1 : 1, k = i ? 'R' : 'L', o = [C[0] + q * half, C[1], C[2]], t = swivelTools(s, g, [q, 0, 0], o, half), nm = 'Thigh ' + word(k);
        if (!inside(leg, V.add(o, [q * (s.depth / 2), 0, 0]))) throw new Error('the leg is too thin at the hip');
        parts[nm] = largest(minus(leg, t.socket), rep0, `Hip ${word(k)}`); axle.push(t.peg); names.push(nm);
        t.halves.forEach((h, j) => hardware.push({ name: `Hip ${word(k)} collar ${j + 1}`, m: h, node: nm, glue: `the socket in the ${nm}` }));
        node(nm, trunk, [{ id: nm + '.kick', name: 'Swing forward', p: C, axis: [-1, 0, 0], min: -28, max: cfg.kick }], `Hip ${word(k)}`);
        addJoint('hip' + k, 'tbar', { size: `axle ${r1(2 * s.neck)} mm`, reach: s.lc + s.lf, fits: [fitOf('Axle in its collar', g)] });
      });
      const core = rod([1, 0, 0], s.flange, -half + 0.2, half - 0.2, C);
      parts[trunk] = minus(body, rod([1, 0, 0], s.flange + 0.08, -half - 2, half + 2, C));
      hardware.push({ name: 'Hip axle', m: U(core, ...axle), node: trunk, glue: 'the hole through the crotch' });
    }, ['hipL', 'hipR']);

    // ---- limbs
    for (const k of ['L', 'R']) {
      const w = word(k), s = side(k);
      if (nodes.some(n => n.id === 'Upper arm ' + w)) {
        let at = 'Upper arm ' + w; const S = G['shoulder' + k], E = G['elbow' + k], W = G['wrist' + k];
        if (uses('bicep' + k) && attempt(`Bicep ${w}`, () => swivel({ id: 'bicep' + k, parent: at, child: 'Lower bicep ' + w, p: centreIn(parts[at], G['bicep' + k] || V.lerp(S, E, 0.56), V.sub(E, S)), n: V.sub(E, S), host: 'parent', label: `Bicep ${w}`, clear: between(S, E, G['bicep' + k], 0.56, 5.5, 5.6), range: [-90, 90] }), 'bicep' + k)) at = 'Lower bicep ' + w;
        if (uses('elbow' + k) && attempt(`Elbow ${w}`, () => hinge({ id: 'elbow' + k, parent: at, child: 'Forearm ' + w, p: E, up: V.sub(S, E), down: V.sub(W, E), F: FRONT, label: `Elbow ${w}`, bend: cfg.elbowBend, inner: innerSign(V.sub(S, E), V.sub(W, E), FRONT, [-s, 0, -0.2]) }), 'elbow' + k)) at = 'Forearm ' + w;
        if (uses('wrist' + k)) attempt(`Wrist ${w}`, () => typeOf('wrist' + k) === 'rocker'
          ? hinge({ id: 'wrist' + k, parent: at, child: 'Hand ' + w, p: W, up: V.sub(E, W), down: V.sub(W, E), F: FRONT, label: `Wrist ${w}`, bend: 40, rear: 40, inner: innerSign(V.sub(E, W), V.sub(W, E), FRONT, [-s, 0, -0.2]) })
          : swivel({ id: 'wrist' + k, parent: at, child: 'Hand ' + w, p: centreIn(parts[at], W, V.sub(W, E)), n: V.sub(W, E), host: 'parent', label: `Wrist ${w}`, range: [-180, 180] }), 'wrist' + k);
      }
      if (hips && nodes.some(n => n.id === 'Thigh ' + w)) {
        let at = 'Thigh ' + w; const H = G['hip' + k], K = G['knee' + k], A = G['ankle' + k];
        if (uses('thigh' + k) && attempt(`Thigh ${w}`, () => swivel({ id: 'thigh' + k, parent: at, child: 'Lower thigh ' + w, p: centreIn(parts[at], G['thigh' + k] || V.lerp(H, K, 0.45), V.sub(K, H)), n: V.sub(K, H), host: 'child', label: `Thigh ${w}`, clear: between(H, K, G['thigh' + k], 0.45, 6, 6), range: [-60, 60] }), 'thigh' + k)) at = 'Lower thigh ' + w;
        if (uses('knee' + k) && attempt(`Knee ${w}`, () => hinge({ id: 'knee' + k, parent: at, child: 'Shin ' + w, p: K, up: V.sub(H, K), down: V.sub(A, K), F: [0, 1, 0], label: `Knee ${w}`, bend: cfg.kneeBend, inner: innerSign(V.sub(H, K), V.sub(A, K), [0, 1, 0], [-s, 0, 0]) }), 'knee' + k)) at = 'Shin ' + w;
        if (uses('ankle' + k)) attempt(`Boot top ${w}`, () => typeOf('ankle' + k) === 'rocker'
          ? hinge({ id: 'ankle' + k, parent: at, child: 'Foot ' + w, p: A, up: V.sub(K, A), down: V.sub(A, K), F: FRONT, label: `Boot top ${w}`, bend: 25, rear: 25, inner: innerSign(V.sub(K, A), V.sub(A, K), FRONT, [-s, 0, 0]) })
          : swivel({ id: 'ankle' + k, parent: at, child: 'Foot ' + w, p: centreIn(parts[at], A, V.sub(A, K)), n: V.sub(A, K), host: 'parent', label: `Boot top ${w}`, range: [-60, 60] }), 'ankle' + k);
      }
    }

    for (const k of cfg.limb ? [] : cfg.sides || ['L', 'R']) for (const [root, kids] of [['shoulder', ['bicep', 'elbow', 'wrist']], ['hip', ['thigh', 'knee', 'ankle']]]) for (const c of kids)
      if (uses(c + k) && !joints.some(j => j.id === c + k)) joints.push({ id: c + k, key: typeOf(c + k), label: jointLabel(c + k), type: 'skipped', ok: false, note: `it needs the ${root} joint, which is ${uses(root + k) ? 'not built' : 'switched off'}` });
    g = cfg.exactGap ?? autoGap('collar');

    // ---- check the movement of every joint
    say?.('Checking how far each joint moves');
    const kidsOf = id => nodes.filter(n => n.parent === id).flatMap(n => [n.id, ...kidsOf(n.id)]);
    for (const n of nodes) for (const d of n.dofs) {
      const rest = [n.parent]; let up = nodes.find(x => x.id === n.parent)?.parent; if (up && / link /.test(n.parent)) rest.push(up);
      const fixed = T(Manifold.union([...rest.map(r => parts[r]), ...hardware.filter(h => h.block && rest.includes(h.node)).map(h => h.m)])), move = / link /.test(n.id) ? T(Manifold.union([parts[n.id], ...nodes.filter(x => x.parent === n.id).map(x => parts[x.id])])) : parts[n.id];
      const base = and(move, fixed).volume(); d.limit = [d.min, d.max]; d.base = base;
      for (const e of [0, 1]) {
        const end = d.limit[e]; if (!end) continue; const steps = Math.max(2, Math.ceil(Math.abs(end) / 15)); let ok = 0;
        for (let i = 1; i <= steps; i++) { const q = end * i / steps; if (and(T(move.transform(rotAbout(d.p, d.axis, q))), fixed).volume() > base + 0.35) break; ok = q; }
        d.limit[e] = Math.round(ok);
      }
      if (base > 0.05) warn.push(`${n.id}: touches its neighbour by ${r1(base)} mm³ at rest. Sand to fit.`);
    }
    say?.('Measuring the gaps');
    for (const j of joints) { if (!j.ok) continue; const n = nodes.filter(n => n.name === j.label).at(-1); if (n && parts[n.id] && parts[n.parent]) j.measured = r2(parts[n.id].minGap(parts[n.parent], 1.5)); }
    for (const n of Object.keys(parts)) if (parts[n].decompose().map(T).length > 1) parts[n] = largest(parts[n], rep0, n);
    const nodeOf = {}; let hollow = null;
    if (shell) { say?.('Splitting the torso'); splitTorso(); }
    say?.('Checking every part is sealed');
    const flat = { 'Torso front': m => T(m.trimByPlane(FRONT, -seam)) };
    for (const n in parts) parts[n] = tidy(parts[n], flat[n]);
    for (const h of hardware) h.m = tidy(h.m);
    for (const n in parts) if (pinches(parts[n]).length) warn.push(`${n}: two surfaces touch along an edge. Let your slicer repair it if it asks.`);
    const out = { parts: { ...parts }, nodeOf, hollow, hardware, nodes, rods, joints, warn, points: G };
    flush([solid, ...Object.values(parts), ...hardware.map(h => h.m)]);
    return out;

    /** Front and back halves, with pegs that line them up for gluing. */
    function splitTorso() {
      let P = parts.Torso; const r = 1, long = 2.4, whole = P;
      let front = largest(T(P.trimByPlane(FRONT, -seam)), rep0, 'Torso front'), back = largest(T(P.trimByPlane([0, 1, 0], seam)), rep0, 'Torso back');
      // look for solid spots on the seam, clear of the skin and of every socket, and take the ones furthest apart
      const face = T(T(P.transform(frame([1, 0, 0], [0, 0, -1], [0, 1, 0], [0, 0, 0]))).slice(-seam)), safe = T(face.offset(-(r + 1.1), 'Round')), spots = [];
      const all = safe.toPolygons().flat().map(([x, y]) => [x, seam, y]).filter(q => inside(front, V.add(q, [0, -0.1, 0])) && inside(back, V.add(q, [0, 0.1, 0])) && exit(front, V.add(q, [0, -0.1, 0]), FRONT, 40) > long + 1.2 && exit(back, V.add(q, [0, 0.1, 0]), [0, 1, 0], 40) > 1.6);
      if (all.length) { spots.push(all.reduce((a, b) => b[2] - Math.abs(b[0]) * 0.01 > a[2] - Math.abs(a[0]) * 0.01 ? b : a)); while (spots.length < 4) { let best = null; for (const q of all) { const d = Math.min(...spots.map(p => V.len(V.sub(p, q)))); if (d > 5 && (!best || d > best.d)) best = { d, q }; } if (!best) break; spots.push(best.q); } }
      if (cfg.torso === 'hollow') {
        // an even wall that follows the sculpt: 6% of the torso's width, between 1.2 and 2.5 mm, unless it was set by hand
        const b = whole.boundingBox(), wall = cfg.torsoWall > 0 ? clamp(cfg.torsoWall, 1, 4) : clamp(0.06 * (b.max[0] - b.min[0]), 1.2, 2.5), least = cfg.material === 'filament' ? Math.max(wall, 1.6) : wall;
        say?.('Hollowing the torso'); let core = insideSpace(whole, least);
        if (core) {
          for (const q of spots) core = minus(core, rod([0, 1, 0], r + 1.6, -60, 60, q)); // solid posts carry the locating pegs
          const v = front.volume() + back.volume(); front = largest(minus(front, core), rep0, 'Torso front'); back = largest(minus(back, core), rep0, 'Torso back');
          hollow = { wall: Math.round(least * 100) / 100, saved: Math.round(100 * (1 - (front.volume() + back.volume()) / v)) };
        } else warn.push('The torso is too thin to hollow, so it was left solid.');
      }
      front = tidy(front, m => T(m.trimByPlane(FRONT, -seam))); back = tidy(back, m => T(m.trimByPlane([0, 1, 0], seam)));
      const slack = Math.min(g * 0.6, 0.2);
      for (const q of spots) {
        back = U(back, along(U(T(T(Manifold.cylinder(1.2 + long - 0.4, r, r, 40)).translate([0, 0, -1.2])), T(T(Manifold.cylinder(0.4, r, r - 0.3, 40)).translate([0, 0, long - 0.4]))), FRONT, q));
        front = minus(front, rod(FRONT, r + slack, -1, long + 0.25, q));
      }
      if (spots.length < 2) warn.push('Torso halves: there was room for fewer than two locating pegs, so line the halves up by eye when gluing.');
      delete parts.Torso; parts['Torso front'] = front; parts['Torso back'] = back; nodeOf['Torso front'] = nodeOf['Torso back'] = 'Torso';
    }
    /** Free limb either side of a swivel that sits between two joints. */
    function between(a, b, at, f, ra, rb) { const p = at || V.lerp(a, b, f); return Math.min(V.len(V.sub(p, a)) - ra, V.len(V.sub(b, p)) - rb); }
    function innerSign(up, down, F, toward) {
      const Z = V.norm(V.sub(V.norm(up), V.norm(down))), f = V.norm(V.sub(F, V.mul(Z, V.dot(F, Z)))); return V.dot(V.cross(f, Z), toward) >= 0 ? 1 : -1;
    }
    function centreIn(m, p, n) {
      const z = V.norm(n), x = V.norm(V.cross(Math.abs(z[1]) < 0.9 ? [0, 1, 0] : [1, 0, 0], z)), y = V.cross(z, x);
      for (let i = 0; i < 3; i++) for (const d of [x, y]) p = centre(m, p, d) || p;
      return p;
    }
  }

  /** A small chest block with one arm: every joint type in one quick print, made with the current settings. */
  function testPiece(cfg, say) {
    const hull = l => T(Manifold.hull(l.map(([p, r]) => T(T(Manifold.sphere(r, 64)).translate(p))))), S = [16, 0, 40], E = [21, 0, 17], W = [25, 0, -4];
    const solid = Manifold.union([hull([[[-4, 0, 8], 7], [[5, 0, 8], 7], [[-4, 0, 38], 7], [[6, 0, 38], 7]]), hull([[S, 6], [E, 4.8]]), hull([[E, 4.8], [W, 4]])]);
    const points = { neck: [0, 0, 60], waist: [0, 0, 0], shoulderL: S, elbowL: E, wristL: V.lerp(E, W, 0.7) }, on = {};
    for (const k in DEFAULTS.on) on[k] = ['shoulder', 'bicep', 'elbow', 'wrist'].includes(k);
    pool = []; return { solid, ...build(solid, points, { ...cfg, on, sides: ['L'] }, say) };
  }

  /** One joint of each type on a plain stand-in, used to draw its picture. */
  function demo(type, cfg = {}) {
    const hull = l => T(Manifold.hull(l.map(([p, r]) => T(T(Manifold.sphere(r, 64)).translate(p))))), on = {}; for (const k in DEFAULTS.on) on[k] = false;
    if (type === 'disc' || type === 'shoulder-ball') { const S = [15, 0, 30], E = [18, 0, 6]; on.shoulder = true; const m = Manifold.union([hull([[[-3, 0, 12], 7], [[4, 0, 12], 7], [[-3, 0, 29], 7], [[5, 0, 29], 7]]), hull([[S, 6], [E, 4.8]])]); pool = []; return build(m, { neck: [0, 0, 60], waist: [0, 0, 0], shoulderL: S, elbowL: E, wristL: [20, 0, -10] }, { ...cfg, on, sides: ['L'], types: { shoulderL: type === 'disc' ? 'disc' : 'ball' } }); }
    if (type === 'barbell' || type === 'tbar' || type === 'tdisc' || type === 'hip-ball') { on.hip = true; const leg = q => hull([[[q * 7, 0, 22], 6.6], [[q * 7.6, 0, 0], 5.6]]), m = Manifold.union([hull([[[-6, 0, 38], 7], [[6, 0, 38], 7], [[-7, 0, 24], 6.8], [[7, 0, 24], 6.8]]), leg(1), leg(-1)]); pool = []; return build(m, { neck: [0, 0, 60], waist: [0, 0, 50], hipL: [7, 0, 22], hipR: [-7, 0, 22], kneeL: [7.6, 0, 0], kneeR: [-7.6, 0, 0], ankleL: [7.6, 0, -30], ankleR: [-7.6, 0, -30], shoulderL: [0, 0, 99], shoulderR: [0, 0, 99] }, { ...cfg, on, torso: 'whole', types: { hipL: type === 'hip-ball' ? 'ball' : type } }); }
    const bend = type === 'hinge'; on[bend ? 'elbow' : 'wrist'] = true; const m = Manifold.union([hull([[[0, 0, -15], 5], [[0, 0, 15], 5]])]); pool = [];
    return build(m, { shoulderL: [0, 0, 20], elbowL: [0, 0, bend ? 0 : 20], wristL: [0, 0, bend ? -20 : 0], neck: [0, 0, 0], waist: [0, 0, 0] }, { on, limb: true, sides: ['L'], types: { wristL: type } });
  }

  /** Build one recorded joint on a plain limb at its recorded size, and measure the result. */
  function testSample(kind, j, base) {
    const peg = kind === 'peg', bore = peg ? 0 : j.hole, collar = clamp(peg ? 0 : j.wall, 1.2, 4), R = peg ? Math.max(j.d / 2 + 0.9 + base.gap + 1.6, 4.5) : Math.max(bore / 2 + collar, 4.5, bore * 1.2), L = Math.max(24, R * 5);
    const ball = z => T(T(Manifold.sphere(R, 64)).translate([0, 0, z])), solid = T(Manifold.hull([ball(-L), ball(L)])), on = {};
    for (const k in DEFAULTS.on) on[k] = k === (peg ? 'wrist' : 'elbow');
    const points = { shoulderL: [0, 0, L], elbowL: [0, 0, peg ? L / 2 : 0], wristL: [0, 0, peg ? 0 : -L], neck: [0, 0, 0], waist: [0, 0, 0] };
    const keepSolid = Manifold.union([solid]); // build() clears the working set
    const b = build(keepSolid, points, { ...base, on, limb: true, exactGap: base.gap, sides: ['L'], ...(peg ? { neck: j.d / 2, types: { wristL: 'collar' } } : { rod: Math.max(j.pin, 0.5), bore, elbowBend: 90 }) });
    const bad = b.joints.find(x => !x.ok), out = { ok: false, note: '' };
    if (bad || !b.joints.length) out.note = bad?.note || 'no joint was built';
    else {
      const node = b.nodes.find(n => n.parent), d = node.dofs[0], up = b.parts[node.parent], low = b.parts[node.id], full = d.limit[0] === d.min && d.limit[1] === d.max, single = Object.values(b.parts).every(m => { const c = m.decompose(), k = c.length; c.forEach(x => x.delete()); return k === 1; });
      const metal = b.hardware.find(h => h.metal); out.gap = Math.round((peg ? up : low).minGap(peg ? low : metal.m, 2) * 1000) / 1000; out.move = d.limit;
      out.type = b.joints[0].type; out.ok = full && single && low.minGap(up, 2) > 0.05 && (peg ? out.type === 'Captive swivel' : out.gap > 0);
      if (!out.ok) out.note = !full ? 'movement is blocked' : !single ? 'a part came apart' : 'the clearance is too small';
    }
    for (const m of [...Object.values(b.parts), ...b.hardware.map(h => h.m), keepSolid]) try { m.delete(); } catch { }
    return out;
  }

  function meshOf(m) {
    const q = m.getMesh(), np = q.numProp, vp = q.vertProperties, n = vp.length / np, pos = new Float32Array(n * 3);
    for (let i = 0; i < n; i++) { pos[3 * i] = vp[np * i]; pos[3 * i + 1] = vp[np * i + 1]; pos[3 * i + 2] = vp[np * i + 2]; }
    return { pos, idx: new Uint32Array(q.triVerts) };
  }
  return { load, detect, build, testPiece, testSample, demo, meshOf, centre, span, inside, exit, turn: (m, x, y, z) => { const t = m.rotate([x, y, z]), b = t.boundingBox(); return t.translate([-(b.min[0] + b.max[0]) / 2, -(b.min[1] + b.max[1]) / 2, -b.min[2]]); } };
}

function triDist2(px, py, pz, a, b, c) {
  const abx = b[0] - a[0], aby = b[1] - a[1], abz = b[2] - a[2], acx = c[0] - a[0], acy = c[1] - a[1], acz = c[2] - a[2];
  const apx = px - a[0], apy = py - a[1], apz = pz - a[2];
  const d1 = abx * apx + aby * apy + abz * apz, d2 = acx * apx + acy * apy + acz * apz;
  const D = (x, y, z) => { const i = px - x, j = py - y, k = pz - z; return i * i + j * j + k * k; };
  if (d1 <= 0 && d2 <= 0) return D(a[0], a[1], a[2]);
  const bpx = px - b[0], bpy = py - b[1], bpz = pz - b[2], d3 = abx * bpx + aby * bpy + abz * bpz, d4 = acx * bpx + acy * bpy + acz * bpz;
  if (d3 >= 0 && d4 <= d3) return D(b[0], b[1], b[2]);
  const vc = d1 * d4 - d3 * d2;
  if (vc <= 0 && d1 >= 0 && d3 <= 0) { const v = d1 / (d1 - d3); return D(a[0] + v * abx, a[1] + v * aby, a[2] + v * abz); }
  const cpx = px - c[0], cpy = py - c[1], cpz = pz - c[2], d5 = abx * cpx + aby * cpy + abz * cpz, d6 = acx * cpx + acy * cpy + acz * cpz;
  if (d6 >= 0 && d5 <= d6) return D(c[0], c[1], c[2]);
  const vb = d5 * d2 - d1 * d6;
  if (vb <= 0 && d2 >= 0 && d6 <= 0) { const w = d2 / (d2 - d6); return D(a[0] + w * acx, a[1] + w * acy, a[2] + w * acz); }
  const va = d3 * d6 - d5 * d4;
  if (va <= 0 && d4 - d3 >= 0 && d5 - d6 >= 0) { const w = (d4 - d3) / (d4 - d3 + d5 - d6); return D(b[0] + w * (c[0] - b[0]), b[1] + w * (c[1] - b[1]), b[2] + w * (c[2] - b[2])); }
  const k = 1 / (va + vb + vc), v = vb * k, w = vc * k;
  return D(a[0] + abx * v + acx * w, a[1] + aby * v + acy * w, a[2] + abz * v + acz * w);
}
