// JointSmith engine: turns one static sculpt into posable parts.
// Millimetres, Z up, the figure faces -Y, its left hand is on +X. Needs the Manifold geometry kernel.

import { KINDS, typeInfo, kindOf, setBody, setFix } from './types.js';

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
const r3 = x => Math.round(x * 1000) / 1000;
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
  mix: { label: 'Hard and flexible resin mix', accuracy: 0.05, spare: 0.05, gap: 0.2, wall: 1.2, rodSnug: 0.05, rodFree: 0.15 },
  filament: { label: 'Filament', accuracy: 0.15, spare: 0.08, gap: 0.35, wall: 1.6, rodSnug: 0.15, rodFree: 0.35 },
};
/** Snap joints. bend: how far the plastic may stretch each time a joint is pressed in. hold: how far the catch stands proud of the hole it is pushed through. pin: the same for the split end of a hinge pin. */
export const SNAPS = {
  resin: { bend: 0.035, hold: 0.28, pin: 0.18, slot: 0.6, lip: 1.0, neck: [1.15, 2], wall: 0.7 },
  mix: { bend: 0.08, hold: 0.4, pin: 0.22, slot: 0.7, lip: 1.0, neck: [1.15, 2], wall: 0.7 },
  filament: { bend: 0.04, hold: 0.5, pin: 0.3, slot: 0.9, lip: 1.2, neck: [1.6, 2.6], wall: 1.2 },
};
export const DEFAULTS = {
  fix: 'snap',
  material: 'resin', gap: 0.2, rod: 1.5, shoulder: 'universal',
  on: { neck: true, waist: true, shoulder: true, bicep: true, elbow: true, wrist: true, hip: true, thigh: true, knee: true, boot: true },
  elbowBend: 90, kneeBend: 90, raise: 55, kick: 80, spread: 12, swivelPin: 'auto', torso: 'whole', torsoWall: 0,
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
    // an open hash table in typed arrays: a sculpt can have millions of triangles, and a Map of strings would need gigabytes
    const n = pos.length / 3, idx = new Uint32Array(n); let bits = 12; while ((1 << bits) < n / 2 && bits < 26) bits++;
    let mask = (1 << bits) - 1, table = new Int32Array(mask + 1).fill(-1), verts = new Float32Array(3 * Math.max(1024, Math.ceil(n / 5))), grid = new Int32Array(verts.length), count = 0;
    const spot = (x, y, z) => { let h = Math.imul(x, 73856093) ^ Math.imul(y, 19349663) ^ Math.imul(z, 83492791); h = Math.imul(h ^ (h >>> 15), 0x2c1b3c6d); h = (h ^ (h >>> 13)) & mask; for (;;) { const v = table[h]; if (v < 0 || grid[3 * v] === x && grid[3 * v + 1] === y && grid[3 * v + 2] === z) return h; h = (h + 1) & mask; } };
    for (let i = 0; i < n; i++) {
      const x = Math.round((pos[3 * i] - lo[0]) * q), y = Math.round((pos[3 * i + 1] - lo[1]) * q), z = Math.round((pos[3 * i + 2] - lo[2]) * q); let h = spot(x, y, z), v = table[h];
      if (v < 0) {
        if (3 * count + 3 > verts.length) { const a = new Float32Array(verts.length * 2), b = new Int32Array(a.length); a.set(verts); b.set(grid); verts = a; grid = b; }
        if (count > 0.7 * mask) { mask = mask * 2 + 1; table = new Int32Array(mask + 1).fill(-1); for (let k = 0; k < count; k++) table[spot(grid[3 * k], grid[3 * k + 1], grid[3 * k + 2])] = k; h = spot(x, y, z); }
        v = table[h] = count++; for (let k = 0; k < 3; k++) verts[3 * v + k] = pos[3 * i + k]; grid[3 * v] = x; grid[3 * v + 1] = y; grid[3 * v + 2] = z;
      }
      idx[i] = v;
    }
    let t = 0; for (let i = 0; i < n; i += 3) if (idx[i] !== idx[i + 1] && idx[i + 1] !== idx[i + 2] && idx[i] !== idx[i + 2]) { idx[t++] = idx[i]; idx[t++] = idx[i + 1]; idx[t++] = idx[i + 2]; }
    return { verts: verts.slice(0, 3 * count), tris: idx.slice(0, t), lo, hi };
  }

  /** Quick first thinning for sculpts with millions of triangles. A point is folded into a neighbour only if that neighbour lies within `tol` of every
      face around the point, counting what earlier folds already moved, and only where the surface keeps its shape and stays closed. */
  function decimate(P, F, goal, tol, say) {
    const nv = P.length / 3, start = new Uint32Array(nv + 1), err = new Float32Array(nv), busyV = new Uint8Array(nv), mark = new Int32Array(nv).fill(-1); let nt = F.length / 3, stamp = 0; F = F.slice();
    const ring = new Uint32Array(64), N = new Float64Array(192);
    for (let pass = 0; pass < 60 && nt > goal; pass++) {
      const cap = tol * Math.min(1, 0.25 + pass * 0.08); if (pass % 4 === 0) say?.(`Thinning a very detailed mesh, ${(nt / 1e6).toFixed(1)} million triangles`);
      start.fill(0); for (let i = 0; i < 3 * nt; i++) start[F[i] + 1]++; for (let i = 0; i < nv; i++) start[i + 1] += start[i];
      const at = start.slice(0, nv), adj = new Uint32Array(3 * nt); for (let i = 0; i < 3 * nt; i++) adj[at[F[i]]++] = i / 3 | 0;
      busyV.fill(0); let gone = 0;
      for (let v0 = 0; v0 < nv && nt - gone > goal; v0++) {
        const v = pass & 1 ? nv - 1 - v0 : v0, a = start[v], b = start[v + 1], deg = b - a; if (busyV[v] || deg < 3 || deg > 20) continue;
        // neighbours of v, and the planes of its faces
        stamp++; let nr = 0, ok = true;
        for (let i = a; i < b && ok; i++) { const t = 3 * adj[i], A = 3 * F[t], B = 3 * F[t + 1], C = 3 * F[t + 2], ux = P[B] - P[A], uy = P[B + 1] - P[A + 1], uz = P[B + 2] - P[A + 2], wx = P[C] - P[A], wy = P[C + 1] - P[A + 1], wz = P[C + 2] - P[A + 2]; let x = uy * wz - uz * wy, y = uz * wx - ux * wz, z = ux * wy - uy * wx; const l = Math.sqrt(x * x + y * y + z * z) || 1e-30, k = 3 * (i - a); N[k] = x / l; N[k + 1] = y / l; N[k + 2] = z / l;
          for (let j = 0; j < 3; j++) { const q = F[t + j]; if (q === v) continue; if (busyV[q]) { ok = false; break; } if (mark[q] !== stamp) { mark[q] = stamp; ring[nr++] = q; } } }
        if (!ok || nr !== deg) continue; // busy, or an open or pinched edge
        const vx = P[3 * v], vy = P[3 * v + 1], vz = P[3 * v + 2]; let best = -1, least = cap - err[v];
        for (let j = 0; j < nr; j++) { const u = ring[j], x = P[3 * u] - vx, y = P[3 * u + 1] - vy, z = P[3 * u + 2] - vz; let far = 0; for (let i = 0; i < deg && far < least; i++) far = Math.max(far, Math.abs(N[3 * i] * x + N[3 * i + 1] * y + N[3 * i + 2] * z)); if (far >= least) continue;
          // no face may flip or become a sliver
          let good = true; for (let i = a; i < b && good; i++) { const t = 3 * adj[i], f0 = F[t], f1 = F[t + 1], f2 = F[t + 2]; if (f0 === u || f1 === u || f2 === u) continue; const A = 3 * (f0 === v ? u : f0), B = 3 * (f1 === v ? u : f1), C = 3 * (f2 === v ? u : f2), ux = P[B] - P[A], uy = P[B + 1] - P[A + 1], uz = P[B + 2] - P[A + 2], wx = P[C] - P[A], wy = P[C + 1] - P[A + 1], wz = P[C + 2] - P[A + 2], X = uy * wz - uz * wy, Y = uz * wx - ux * wz, Z = ux * wy - uy * wx, l = Math.sqrt(X * X + Y * Y + Z * Z), k = 3 * (i - a); const side = Math.max(ux * ux + uy * uy + uz * uz, wx * wx + wy * wy + wz * wz); if (l < 0.04 * side || X * N[k] + Y * N[k + 1] + Z * N[k + 2] < 0.7 * l) good = false; }
          if (!good) continue;
          // the two ends may share only the two corners beside their edge, or the skin would pinch
          let shared = 0; const seen = ++stamp; for (let i = start[u]; i < start[u + 1]; i++) { const t = 3 * adj[i]; for (let q = 0; q < 3; q++) { const o = F[t + q]; if (o !== u && o !== v && mark[o] !== seen) { mark[o] = seen; for (let c = 0; c < nr; c++) if (ring[c] === o) { shared++; break; } } } }
          if (shared === 2) { best = u; least = far; } }
        if (best < 0) continue;
        for (let i = a; i < b; i++) { const t = 3 * adj[i]; for (let q = 0; q < 3; q++) if (F[t + q] === v) F[t + q] = best; if (F[t] === F[t + 1] || F[t + 1] === F[t + 2] || F[t] === F[t + 2]) gone++; }
        err[best] = Math.max(err[best], err[v] + least); busyV[v] = 1; for (let j = 0; j < nr; j++) busyV[ring[j]] = 1;
      }
      if (gone < nt * 0.004 && pass > 10) break;
      let w = 0; for (let i = 0; i < 3 * nt; i += 3) if (F[i] !== F[i + 1] && F[i + 1] !== F[i + 2] && F[i] !== F[i + 2]) { F[w] = F[i]; F[w + 1] = F[i + 1]; F[w + 2] = F[i + 2]; w += 3; } nt = w / 3;
    }
    const map = new Int32Array(nv).fill(-1), out = new Uint32Array(3 * nt), q = []; let n = 0; for (let i = 0; i < 3 * nt; i++) { const v = F[i]; if (map[v] < 0) map[v] = n++; out[i] = map[v]; }
    const verts = new Float32Array(3 * n); for (let v = 0; v < nv; v++) if (map[v] >= 0) for (let k = 0; k < 3; k++) verts[3 * map[v] + k] = P[3 * v + k];
    return { verts, tris: out };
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
  // Cutting joints needs many copies of the sculpt, so more triangles than this can use up the engine's memory. A 0.02 mm change is finer than a resin printer's pixels.
  const MOST = 260000;
  const tellThin = (m, notes, from, used) => notes.push(`This sculpt has ${from.toLocaleString('en')} triangles, more than a printer can show. It was thinned to ${m.numTri().toLocaleString('en')}, which moves the surface by about ${used} mm or less almost everywhere.`);
  function thin(m, notes, from = m.numTri()) {
    let used = 0;
    for (const e of [0.004, 0.008, 0.014, 0.022, 0.035, 0.05]) { if (m.numTri() <= MOST) break; const t = m.simplify(e); m.delete(); m = t; used = e; }
    if (m.numTri() < 0.95 * from) tellThin(m, notes, from, Math.round(1000 * (used + (from > 600000 ? 0.02 : 0))) / 1000);
    return m;
  }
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
    const given = w.tris.length / 3; let m = null, rebuilt = false, quick = false;
    if (!opt.rebuild && given > 600000) { const d = decimate(vs, w.tris, 330000, 0.02, say); m = tryManifold(d.verts, d.tris); quick = !!m; }
    if (!opt.rebuild && !m) m = tryManifold(vs, w.tris);
    if (m && m.volume() < 0) { m.delete(); m = null; notes.push('The surface was inside out, so it was rebuilt.'); }
    if (m && m.numTri() > MOST) { say?.('Thinning a very detailed mesh'); m = thin(m, notes, given); } else if (quick) tellThin(m, notes, given, 0.02);
    if (m) {
      const shells = m.decompose();
      if (shells.length > 1) {
        const solid = shells.filter(x => x.volume() > 0.5), hollow = shells.some(x => x.volume() < -5);
        if (hollow) notes.push('This sculpt is hollow. The hollow was filled, because joints need solid material.');
        if (solid.length > 60) m = null;
        else if (solid.length === 1) m = solid[0]; // the rest were specks
        else { say?.('Joining overlapping pieces'); m = Manifold.union(solid); notes.push(`${solid.length} overlapping pieces were joined into one solid.`); }
      }
    }
    if (!m) {
      m = voxelRepair(vs, w.tris, Math.max(opt.voxel || 0.35, 0.2), say); rebuilt = true;
      const c = m.decompose().filter(x => x.volume() > 1);
      if (c.length) m = c.length > 1 ? Manifold.union(c) : c[0];
      notes.push('The mesh had holes or bad edges, so a clean skin was rebuilt from it. Detail finer than about 0.4 mm is softened.');
    }
    if (m.numTri() > MOST) m = thin(m, notes);
    const loose = m.decompose();
    if (loose.length > 1) notes.push(`${loose.length} separate pieces don't touch each other. Joints are cut in the piece they sit in.`);
    return { solid: m, notes, rebuilt, up, place: { up, c, s } };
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
  /** Animals are often longer than they are tall, so the longest side is the wrong height. Look for the way up that puts four feet on the ground. Turns to face front too. */
  function settle(m, height, kind) {
    let d = detect(m, kind); const put = by => { const t = m.rotate(by), b = t.boundingBox(), k = height / (b.max[2] - b.min[2]), o = t.translate([-(b.min[0] + b.max[0]) / 2, -(b.min[1] + b.max[1]) / 2, -b.min[2]]).scale(k); t.delete(); return o; };
    if (kind !== 'person' && d.kind === 'person' && !d.legs) { // standing properly, an animal has only its legs in the bottom quarter
      let best = null; for (const by of [[90, 0, 0], [-90, 0, 0], [0, 90, 0], [0, -90, 0]]) { const t = put(by), f = detectFour(t, kind); let low = 0; if (f) for (let i = 1; i <= 6; i++) low += slices(t, 0.04 * i * height).reduce((a, c) => a + c.a, 0) / t.volume(); if (f && (!best || low < best.low)) { best?.t.delete(); best = { t, f, low }; } else t.delete(); }
      if (best) { m.delete(); m = best.t; d = best.f; } }
    for (let i = 0; i < 2 && d.turn; i++) { const t = put([0, 0, d.turn]); m.delete(); m = t; d = detect(m, kind); }
    if (d.kind !== 'person' && !d.points.neck) d = detectPerson(m);
    return { solid: m, found: d };
  }

  /** Is there a collar? Looking outward from inside a neck, there is skin, then a sliver of air, then collar. Gives the middle of the bare neck. */
  function findCollar(m, mx, H, z0) {
    const N = 36, D = Array.from({ length: N }, (_, i) => [Math.sin(2 * Math.PI * i / N), -Math.cos(2 * Math.PI * i / N), 0]), look = (o, d) => { const h = hits(m, o, d, 0.4 * H), i = h.findIndex(q => q.c < 0); return i < 0 ? null : { a: h[i].t, gap: (h.slice(i + 1).find(q => q.c > 0)?.t ?? 1e3) - h[i].t }; };
    const zs = []; for (let z = z0 ? z0 - 0.08 * H : 0.74 * H; z < (z0 ? z0 + 0.08 * H : 0.9 * H); z += 0.006 * H) zs.push(z);
    const c = zs.map(z => slices(m, z).filter(c => c.x0 < mx && c.x1 > mx).sort((a, b) => b.a - a.a)[0]).filter(Boolean).sort((a, b) => a.a - b.a)[0]; if (!c) return null;
    // in every direction, the nearest skin with air behind it is the neck; its middle is halfway between opposite sides
    let x = mx, y = c.y, wall = null, seen = null; const air = v => v && v.a > 0.012 * H && v.a < 0.062 * H && v.gap > 0.04;
    for (let k = 0; k < 7; k++) {
      wall = Array(N).fill(null); seen = new Set();
      for (const z of zs) { if (!inside(m, [x, y, z])) continue; D.forEach((d, i) => { const v = look([x, y, z], d); if (!air(v)) return; if (!wall[i] || v.a < wall[i]) wall[i] = v.a; if (v.gap < 0.045 * H) seen.add(i); }); }
      const mid = (a, b) => { const p = [-1, 0, 1].map(o => [wall[(a + o + N) % N], wall[(b + o + N) % N]]).filter(q => q[0] && q[1]); return p.length ? p.reduce((t, q) => t + (q[0] - q[1]) / 2, 0) / p.length : 0; };
      const dx = mid(9, 27), dy = mid(18, 0); x += 0.8 * dx; y += 0.8 * dy; if (Math.hypot(dx, dy) < 0.05) break;
    }
    const left = [...seen].filter(i => i > 0 && i < 18).length, right = [...seen].filter(i => i > 18).length; if (left < 6 || right < 6) return null;
    // the slimmest height, judged from the front, where no collar hides the neck
    let best = null; for (const z of zs) { if (!inside(m, [x, y, z])) continue; let t = 0, k = 0; for (let i = -5; i <= 5; i++) { const v = look([x, y, z], D[(i + N) % N]); if (air(v)) { t += v.a; k++; } } if (k >= 7 && (!best || t / k < best.t)) best = { t: t / k, z }; }
    return best ? { x, y, z: best.z, around: seen.size / N } : null;
  }

  /** Follows the gap between neck and collar all the way round, and on under the hair and jaw. Returns a floor height for every direction and distance: above it is head, below it is torso. */
  function collarPath(m, C, H) {
    const turns = 144, far = 0.32 * H, rs = [], th = [], up = [0, 0, 1], dirs = Array.from({ length: turns }, (_, i) => { const a = 2 * Math.PI * i / turns; return [Math.sin(a), -Math.cos(a), 0]; });
    const out = (d, z) => { const h = hits(m, [C.x, C.y, z], d, far * 2); let i = h.findIndex(q => q.c < 0); return i < 0 ? null : { a: h[i].t, b: h.slice(i + 1).find(q => q.c > 0)?.t ?? far * 2 }; };
    const step = 0.0025 * H, cap = 0.08 * H;
    for (const d of dirs) { const rows = []; for (let z = C.z - 0.12 * H; z < C.z + 0.07 * H; z += step) { const q = out(d, z), ok = q && q.a < cap && q.b - q.a > 0.05, last = rows.at(-1)?.at(-1); if (!ok) { rows.push([]); continue; } if (!last || Math.abs(q.a - last.a) > 0.0042 * H) rows.push([]); rows.at(-1).push({ ...q, z }); }
      // the stretch of bare neck: the one at the middle of the neck, or the first one above it, up to where the jaw starts to jut out
      const least = l => Math.min(...l.map(q => q.a)), run = rows.filter(l => l.length > 1 && l[0].z < C.z + 0.05 * H && l.at(-1).z > C.z - 0.03 * H && least(l) < 0.055 * H).sort((a, b) => least(a) - least(b))[0]; if (!run) { th.push(null); continue; }
      const thin = run.reduce((k, q, i) => q.a < run[k].a ? i : k, 0); let top = thin; while (top + 1 < run.length && run[top + 1].a < run[thin].a + 0.006 * H) top++; const seen = run.slice(0, top + 1), wide = Math.max(...seen.map(q => q.a)), tight = Math.min(...seen.map(q => q.b));
      th.push({ z: seen[0].z, r: wide + clamp((tight - wide) / 2, 0.03, 0.12), s: run[thin].a, m: run[thin].z }); }
    // a stray direction that slipped past the collar stands out from its neighbours
    { const was = th.slice(); was.forEach((q, i) => { if (!q) return; const l = []; for (let j = -10; j <= 10; j++) { const k = was[(i + j + turns) % turns]; if (k) l.push(k.r); } l.sort((a, b) => a - b); if (q.r > l[l.length >> 1] + 0.012 * H) th[i] = null; }); }
    const found = th.filter(Boolean).length; if (found < 0.6 * turns) return null;
    // where hair or a fold closes the gap, carry the line across from either side
    for (let i = 0; i < turns; i++) if (!th[i]) { let a = 1, b = 1; while (!th[(i - a + turns) % turns] || th[(i - a + turns) % turns].made) a++; while (!th[(i + b) % turns]) b++; const p = th[(i - a + turns) % turns], q = th[(i + b) % turns], t = a / (a + b); th[i] = { z: p.z + (q.z - p.z) * t, r: p.r + (q.r - p.r) * t, s: p.s + (q.s - p.s) * t, m: p.m + (q.m - p.m) * t, made: true }; }
    const near = k => i => { const l = [-2, -1, 0, 1, 2].map(j => th[(i + j + turns) % turns][k]).sort((a, b) => a - b); return l[2]; }, z = th.map((_, i) => near('z')(i)), r = th.map((q, i) => clamp(q.r, near('r')(i) - 0.2, near('r')(i) + 0.6));
    for (let k = 0; k <= 34; k++) rs.push(k / 34); // distance beyond the neck wall, as a share of the way out
    const split = dirs.map((d, i) => { const row = []; let h = 0;
      const column = q => { const o = [C.x + d[0] * q, C.y + d[1] * q, -0.5 * H], gaps = []; let from = -0.5 * H, w = 0; for (const x of hits(m, o, up, 2.5 * H)) { if (w === 0 && x.c > 0) gaps.push([from, x.t - 0.5 * H]); w += x.c; if (w === 0) from = x.t - 0.5 * H; } gaps.push([from, 2 * H]); return gaps; };
      // start beside the slimmest part of the neck, just under the jaw or hair, then work outwards through the open air
      h = th[i].m; for (let q = th[i].s + 0.1; q < r[i] + 0.3; q += 0.25) { const g0 = column(q).find(g => g[0] < h + 0.05 && g[1] > h - 0.05); if (!g0) break; h = clamp(Math.max(h, g0[1] - Math.min(0.35, (g0[1] - g0[0]) / 2)), 0, C.z + 0.08 * H); }
      for (const f of rs) { const gaps = column(r[i] + 0.04 + f * f * (far - r[i]));
        const g = gaps.filter(g => g[1] - g[0] > 0.02 && g[1] > C.z - 0.2 * H).sort((a, b) => Math.max(a[0] - h, h - a[1], 0) - Math.max(b[0] - h, h - b[1], 0))[0], off = g ? Math.max(g[0] - h, h - g[1], 0) : 99;
        if (off < 0.05 * H) { const pad = Math.min(0.15, (g[1] - g[0]) / 2); h = clamp(h, g[0] + pad, g[1] - pad); } row.push(h); }
      return row; });
    return { C, dirs, z, r, rs, far, split, slim: th.map(q => q.m), gap: found / turns };
  }

  /** Which kind of body is this, and where are its joints? kind can be set by hand: 'person', 'ape' or 'four'. */
  function detect(m, kind, fixed) {
    if (kind !== 'person') { const f = detectFour(m, kind, fixed); if (f) return f; if (kind) { const d = detectPerson(m, kind); if (kind === 'four' || !d.legs) d.notes.push('Four separate legs could not be found, so the joints were placed as if it were a person. Drag them into place, or turn the sculpt so it stands on its feet.'); return d; } }
    const p = detectPerson(m, kind); if (kind === 'person') p.kind = 'person'; return p;
  }

  /** Sections of m square to dir, from p0 to p1 along it. */
  function sections(m, dir, p0, p1, count) {
    const n = V.norm(dir), up = V.norm(V.cross([1, 0, 0], n)), t = m.transform([1, up[0], n[0], 0, 0, up[1], n[1], 0, 0, up[2], n[2], 0, 0, 0, 0, 1]), out = [];
    for (let i = 0; i <= count; i++) { const h = p0 + (p1 - p0) * i / count; for (const c of slices(t, h)) out.push({ h, a: c.a, c, p: V.add(V.add([c.x, 0, 0], V.mul(up, c.y)), V.mul(n, h)), n, i }); }
    t.delete(); return out;
  }
  /** A neck that leans forward: the smallest cut that takes off a head's worth of sculpt. F is the middle of the shoulders. */
  function angledNeck(m, mx, F, H, floor) {
    const bb = m.boundingBox(), vol = m.volume(), cuts = [], rough = m.simplify(0.4); let neck = null;
    for (const a of [15, 30, 45, 60, 75]) { const n = [0, -Math.cos(a * RAD), Math.sin(a * RAD)], tip = Math.max(V.dot(n, [0, bb.min[1], 0.8 * H]), V.dot(n, [0, F[1] - 0.2 * H, 0.97 * H])), from = V.dot(n, F); cuts.push(...sections(m, n, from + 0.06 * H, tip, 34).filter(q => q.c.x0 < mx && q.c.x1 > mx && q.p[2] > floor * H && q.p[1] < F[1] + 0.12 * H)); }
    for (const q of cuts.sort((a, b) => a.a - b.a).slice(0, 90)) { const side = rough.trimByPlane(q.n, q.h), cs = side.decompose(), hit = cs.find(x => inside(x, V.add(q.p, V.mul(q.n, 0.6)))), v = hit ? hit.volume() / vol : 0, z0 = hit ? hit.boundingBox().min[2] : 0; cs.forEach(x => x.delete()); side.delete(); if (v > 0.03 && v < 0.2 && z0 > 0.35 * H) { neck = q; break; } }
    rough.delete(); return neck;
  }

  /** Animals on four limbs: finds the two pairs of legs and follows each one up into the body. */
  function detectFour(m, want, fixed) {
    const bb = m.boundingBox(), H = bb.max[2] - bb.min[2], step = H / 110, rows = [];
    for (let z = step / 2; z < 0.75 * H; z += step) rows.push({ z, c: slices(m, z) });
    // four outlines near the ground, in two pairs a good way apart
    let found = null;
    for (const r of rows) { if (r.z < 0.03 * H || r.z > 0.36 * H) continue;
      const c = r.c.filter(c => c.a > 2e-4 * H * H); if (c.length < 4) continue;
      for (const u of ['y', 'x']) { const v = u === 'y' ? 'x' : 'y', q = [...c].sort((a, b) => a[u] - b[u]); let gap = 0, cut = 0; for (let i = 1; i < q.length; i++) if (q[i][u] - q[i - 1][u] > gap) { gap = q[i][u] - q[i - 1][u]; cut = i; }
        const pair = l => { if (l.length < 2) return null; const s = [...l].sort((a, b) => b.a - a.a).slice(0, 2).sort((a, b) => a[v] - b[v]); return s[1][v] - s[0][v] > 0.05 * H ? s : null; }, A = pair(q.slice(0, cut)), B = pair(q.slice(cut)); if (!A || !B) continue;
        const ma = (A[0][v] + A[1][v]) / 2, mb = (B[0][v] + B[1][v]) / 2, apart = (B[0][u] + B[1][u] - A[0][u] - A[1][u]) / 2;
        if (gap > 0.16 * H && apart > 0.25 * H && Math.min(A[1][v] - A[0][v], B[1][v] - B[0][v]) > 0.17 * apart && Math.abs(ma - mb) < 0.35 * apart && (!found || apart > found.apart * 1.02)) found = { u, A, B, z: r.z, apart, mid: (A[0][u] + A[1][u] + B[0][u] + B[1][u]) / 4 }; } }
    if (!found) return null;
    // the head end is the high end; -Y has to be the front
    let hi = 0, w = 0; for (const f of [0.8, 0.86, 0.92]) for (const c of slices(m, f * H)) { hi += c[found.u] * c.a; w += c.a; } const ahead = w ? Math.sign(hi / w - found.mid) || -1 : -1;
    const turn = found.u === 'x' ? (ahead > 0 ? -90 : 90) : ahead > 0 ? 180 : 0;
    if (turn && !(fixed && found.u === 'y')) return { turn, points: {}, notes: [], legs: true, arms: {}, kind: 'four', height: H };
    const notes = [], L = {}, mids = [...found.A, ...found.B].map(c => c.x).sort((a, b) => a - b), mx = (mids[0] + mids[1] + mids[2] + mids[3]) / 4;
    const topAt = (x, y) => (m.rayCast([x, y, H + 5], [x, y, 0])[0]?.position[2]) ?? 0.8 * H;
    const trace = c0 => { const i0 = rows.findIndex(r => r.z === found.z), path = [c0]; let big = Math.max(c0.a, 1e-4 * H * H);
      for (const dir of [-1, 1]) { let c = c0; for (let i = i0 + dir; i >= 0 && i < rows.length; i += dir) { const n = rows[i].c.map(q => ({ q, d: Math.hypot(q.x - c.x, q.y - c.y) })).sort((a, b) => a.d - b.d)[0]; if (!n || n.d > 0.075 * H) break; const q = n.q;
          if (dir > 0 && (q.x0 < mx - 0.01 * H && q.x1 > mx + 0.01 * H || q.a > 2.4 * big && q.a > 0.004 * H * H)) break; if (dir > 0) big = Math.max(big, q.a); c = q; dir > 0 ? path.push(q) : path.unshift(q); } }
      return path; };
    const legs = {}; for (const [n, P] of [['F', found.A], ['H', found.B]]) { legs[n + 'R'] = trace(P[0]); legs[n + 'L'] = trace(P[1]); }
    if (Object.values(legs).some(p => p.length < 10)) return null;
    const on = (path, z) => { let i = 1; while (i < path.length - 1 && path[i].z < z) i++; const a = path[i - 1], b = path[i], t = clamp((z - a.z) / (b.z - a.z || 1), 0, 1); return [a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, z]; };
    const root = {}; for (const k in legs) { const p = legs[k], t = p.at(-1), top = topAt((t.x + mx) / 2, t.y); root[k] = { t, zb: t.z, top }; }
    const mean = (a, b, q) => (root[a][q] + root[b][q]) / 2, backF = mean('FL', 'FR', 'top'), backH = mean('HL', 'HR', 'top'), kind = want || (backH < 0.9 * backF && root.FL.zb + root.FR.zb > 1.3 * (root.HL.zb + root.HR.zb) ? 'ape' : 'four'), ape = kind === 'ape';
    for (const [n, J] of [['F', ['shoulder', 'elbow', 'wrist']], ['H', ['hip', 'knee', 'ankle']]]) for (const [k, s] of [['L', 1], ['R', -1]]) {
      const path = legs[n + k], { t, zb, top } = root[n + k], low = path[0].z, q = path[Math.max(0, path.length - 8)], d = V.norm([t.x - q.x, t.y - q.y, Math.max(t.z - q.z, step)]);
      const zo = ape && n === 'F' ? Math.min(zb + 0.3 * (top - zb), top - 0.1 * H) : zb + (n === 'F' ? 0.42 : 0.5) * (top - zb), lift = Math.min((zo - zb) / Math.max(d[2], 0.5), 0.3 * H);
      const o = [t.x, t.y + clamp(d[1] * lift, -0.09 * H, 0.09 * H), zo]; L[J[0] + k] = o;
      const len = o[2] - low, deep = t.y1 - t.y0, under = zb - Math.max(0.03 * H, Math.min(0.3 * deep, 0.06 * H)), band = (f0, f1, best) => { let b = null; for (const c of path) { const f = c.z / zb; if (f < f0 || f > f1) continue; const v = best(c); if (!b || v < b.v) b = { v, c }; } return b?.c; };
      const at = z => on(path, z); let E, W;
      if (n === 'F') { E = ape ? at(Math.min(low + 0.52 * len, under)) : at(under); const c = band(ape ? 0.1 : 0.3, ape ? 0.36 : 0.56, c => c.a * (1 + (ape ? 1 : 5) * Math.abs(c.z / zb - (ape ? 0.22 : 0.44)))); W = c ? [c.x, c.y, c.z] : at(0.3 * zb); }
      else { // the knee points forward and the hock points back
        const c = band(0.45, 0.94, c => c.y), hk = ape ? band(0.1, 0.36, c => c.a) : band(0.3, 0.72, c => { const f = path[0], e = path.at(-1), u = (c.z - f.z) / (e.z - f.z || 1); return -(c.y - (f.y + (e.y - f.y) * u)); }); E = ape && c ? at(Math.min(c.z, under)) : at(under);
        if (ape) E = at(clamp(E[2], low + 0.4 * len * 0.8, under)); W = hk ? [hk.x, hk.y, hk.z] : at(0.4 * zb); if (E[2] - W[2] < 0.1 * H) W = at(Math.max(0.2 * zb, E[2] - 0.12 * H)); }
      L[J[1] + k] = E; L[J[2] + k] = W;
    }
    // even out small differences between left and right
    for (const j of ['hip', 'knee', 'ankle', 'shoulder', 'elbow', 'wrist']) { const a = L[j + 'L'], b = L[j + 'R'], q = [2 * mx - b[0], b[1], b[2]]; if (V.len(V.sub(a, q)) < 0.035 * H) { const c = V.lerp(a, q, 0.5); L[j + 'L'] = c; L[j + 'R'] = [2 * mx - c[0], c[1], c[2]]; } }
    const F = V.lerp(L.shoulderL, L.shoulderR, 0.5), B = V.lerp(L.hipL, L.hipR, 0.5);
    const across = (dir, p0, p1, count) => sections(m, dir, p0, p1, count);
    const neck = angledNeck(m, mx, F, H, 0.42);
    if (!neck) notes.push('No clear neck was found. Check the neck dot before building.');
    L.neck = neck ? neck.p : V.add(F, [0, -0.2 * H, 0.12 * H]); const neckDir = neck ? neck.n : V.norm([0, -1, 1]);
    // middle of the body, just ahead of the hind legs
    const spine = V.norm(V.sub(B, F)), s0 = V.dot(spine, F), s1 = V.dot(spine, B); let mid = null; for (const q of across(spine, s0 + 0.42 * (s1 - s0), s0 + 0.68 * (s1 - s0), 12)) if (q.c.x0 < mx && q.c.x1 > mx && q.p[2] > 0.3 * H && (!mid || q.a < mid.a)) mid = q;
    L.waist = mid ? mid.p : V.lerp(F, B, 0.55);
    // tail: a thin run of outlines at the back end that opens out into the rump
    const back = across([0, -1, 0], -bb.max[1] + 0.012 * H, -B[1], 60), body = mid ? mid.a : Infinity, run = []; let last = null;
    for (let i = 0; i <= 60; i++) { const c = back.filter(q => q.i === i && q.p[2] > 0.12 * H).sort((a, b) => last ? V.len(V.sub(a.p, last.p)) - V.len(V.sub(b.p, last.p)) : b.a - a.a)[0]; if (!c) { if (run.length) break; continue; } if (last && V.len(V.sub(c.p, last.p)) > 0.16 * H) break; run.push(last = c); if (c.a > 0.6 * body) break; }
    let base = 0, jump = 1.7; for (let i = Math.max(6, Math.floor(run.length * 0.3)); i < run.length - 3; i++) { const q = run[Math.min(i + 4, run.length - 1)].a / run[i].a; if (q > jump && run[i].a < 0.3 * body) { jump = q; base = i; } }
    if (base && V.len(V.sub(run[base].p, run[0].p)) > 0.12 * H) { const b = run[base], f = run[Math.max(0, base - 6)]; L.tail = b.p; L.tailTip = V.lerp(run[0].p, run[1].p, 0.5); L.tailDir = V.norm(V.sub(f.p, b.p)); }
    const dirs = { neck: neckDir, waist: spine, tail: L.tailDir }, tip = L.tailTip; delete L.tailDir; delete L.tailTip;
    notes.push(ape ? 'This looks like a gorilla or another ape walking on its knuckles, so its arms and legs have their own joints.' : 'This looks like an animal on four legs, so it has front legs, back legs with hocks, and a tail if one was found.');
    return { points: L, notes, legs: true, arms: { armL: 'free', armR: 'free' }, kind, dirs, tailTip: tip, height: H };
  }

  function detectPerson(m, kind) {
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
    // the neck is a waisted place with a head's worth of sculpt above it, wherever that falls
    const heads = rows.map((r, i) => ({ i, c: core(r) })).filter(x => x.c), above = i => heads.filter(h => h.i >= i).reduce((t, h) => t + h.c.a * step, 0), all = above(0);
    let nk = null; heads.forEach((h, j) => { const z = h.c.z, up = heads.slice(j + 1, j + 9), dn = heads.slice(Math.max(0, j - 8), j); if (z < 0.66 * H || z > 0.92 * H || !up.length || !dn.length) return;
      const dip = Math.min(Math.max(...up.map(u => u.c.a)), Math.max(...dn.map(u => u.c.a))) / h.c.a, share = above(h.i) / all; if (dip > 1.04 && share > 0.025 && (!nk || h.c.a < nk.a)) nk = h.c; });
    nk = nk || narrow(0.78, 0.9); const neck = nk ? [nk.x, nk.y, nk.z] : [mx, 0, 0.86 * H];
    // the waist is measured between the hips and the neck, not from the floor, so hats, hair, boots and odd proportions do not move it.
    // On a person it is 27% of the way up from the hips. A coat hem hides where the legs start, so on ordinary proportions 70% of the neck's height is the floor for it.
    // The narrowest place close to that wins, but never so low that the hip joints have no room.
    const rise = neck[2] - hipZ, like = clamp((hipZ / neck[2] - 0.42) / 0.08, 0, 1), target = Math.max(hipZ + 0.27 * rise, like * 0.705 * neck[2]), lowest = hipZ + 0.075 * H; let wa = null;
    for (const r of rows) { if (Math.abs(r.z - target) > 0.075 * rise || r.z < lowest) continue; const c = core(r); if (!c) continue; const v = (c.x1 - c.x0) * (1 + 4 * Math.abs(r.z - target) / rise); if (!wa || v < wa.v) wa = { v, c }; }
    const wz = Math.max(wa ? wa.c.z : target, lowest), wc = wa?.c || core(at(wz / H)); L.neck = neck; L.waist = [mx, wc ? wc.y : 0, wz];
    const collar = findCollar(m, mx, H); if (collar) { neck[0] = collar.x; neck[1] = collar.y; neck[2] = collar.z; notes.push('Found a collar round the neck, so the neck gets a clean cut inside it. Only the head and neck turn: the collar, shirt and chest stay on the body. To change this, pick another neck joint.'); }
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
        if (r.z < 0.12 * H || r.z > 0.86 * H) continue;
        const c = r.c.filter(c => (c.x - mx) * s > 0 && !(c.x0 < mx && c.x1 > mx)).sort((a, b) => Math.abs(b.x - mx) - Math.abs(a.x - mx))[0];
        const lg = legAt(r.z, s);
        if (!c || (r.z < crotch && lg && c.x === lg.x)) continue;
        if (path.length && Math.hypot(c.x - path.at(-1).x, c.y - path.at(-1).y) > 0.07 * H) continue;
        path.push(c);
      }
      let S, E, W, how = 'free';
      const horizontal = width > 0.55 * H;
      if (path.length * step > (horizontal ? 0.3 : 0.17) * H) {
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
    // arms longer than the legs, hanging free: an ape standing up
    const tall = ['L', 'R'].every(k => sure['arm' + k] === 'free' && V.len(V.sub(L['shoulder' + k], L['wrist' + k])) > 0.95 * hipZ && L['wrist' + k][2] < hipZ);
    let lean = null; if (tall && legs) { lean = angledNeck(m, mx, V.lerp(L.shoulderL, L.shoulderR, 0.5), H, 0.6); if (lean) L.neck = lean.p; } if (tall && legs) notes.push('The arms are longer than the legs, so this was treated as a gorilla or another ape standing up.');
    // which way do the toes point?
    const low = at(0.02).c, shin = at(0.1).c, my = l => l.reduce((s, c) => s + c.y * c.a, 0) / (l.reduce((s, c) => s + c.a, 0) || 1);
    const backwards = legs && my(low) - my(shin) > 0.008 * H;
    return { points: L, notes, legs, arms: sure, backwards, turn: backwards ? 180 : 0, collar: !!collar, kind: legs && (tall || kind === 'ape') ? 'ape' : 'person', dirs: lean ? { neck: lean.n, waist: [0, 0, -1] } : undefined, height: H };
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
  /** A tail lies close to the body, so its box overlaps bigger pieces: take the small piece at the seed. */
  function smallest(list, seed, whole) {
    const near = list.filter(x => { const q = x.boundingBox(); return x.volume() > 5 && x.volume() < 0.12 * whole.volume() && [0, 1, 2].every(k => seed[k] > q.min[k] - 2 && seed[k] < q.max[k] + 2); }).sort((a, b) => b.volume() - a.volume());
    const hit = near.find(x => inside(x, seed)) || near[0]; if (!hit) throw new Error('the tail could not be separated from the body here'); return hit;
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

  /** Snap swivel: a peg with a slotted, springy head, like the ball ends on the user's own hand-made figures. The head squeezes through a tighter hole and opens again behind it.
      back and backRoom are the depth and thickness free behind the peg, where the slots can run on so the fingers bend gently. hug pulls the two parts together, for halves that must not turn. */
  function snapSize(room, cfg, { back = 1.5, backRoom = 9, hug } = {}) {
    let M = SNAPS[cfg.material] || SNAPS.resin; const g = cfg.gap, acc = cfg.accuracy ?? (MATERIALS[cfg.material] || MATERIALS.resin).accuracy, z0 = hug ? 0 : 0.15, lc = M.lip, least = Math.min(M.hold, Math.max(0.2, 2 * acc + 0.1)); let best = null;
    const make = (n, i) => {
      const rb = n + g + i, tip = n - 0.12, rise = (hug ? 1 : 0.35) * (i + g), zl = z0 + lc + (hug ? 0.01 - g : g), top = zl + rise + 0.35 + 1.1 * (rb - tip), h = n - 0.707 * M.slot, reach = zl + rise + 0.15, L = Math.sqrt(1.35 * i * h / M.bend), into = Math.max(0, L - reach), moat = n + 0.3 + 0.35 * i;
      return { snap: true, neck: n, flange: rb, bore: rb + g, lc, lf: top - zl, z0, zl: zl - z0, rise, tip, top: top - z0, depth: top + g + 0.05, into, moat, slot: M.slot, hold: i, bend: 1.35 * i * h / Math.max(L, reach) ** 2, limit: M.bend, wall: room - rb - g, ok: room - rb - g >= M.wall - 1e-6 && into <= Math.max(0, back) + 1e-6 && (into < 0.01 || backRoom >= moat + 0.6) };
    };
    const thick = cfg.neck || Math.min(M.neck[1], room - M.wall - 2 * g - least);
    for (let n = thick; n >= M.neck[0] - 1e-6; n -= 0.05) for (let i = M.hold; i >= least - 1e-6; i -= 0.02) { const t = make(n, i); if (!t.ok) continue; const score = 1.6 * i / M.hold + n / M.neck[1]; if (!best || score > best.score) best = { ...t, score }; }
    // thin limbs, such as wrists: a slimmer peg with finer slots
    if (!best && cfg.material !== 'filament' && !hug) { M = { ...M, slot: 0.45, wall: 0.55 }; for (let n = Math.min(1.15, room - M.wall - 2 * g - least); n >= 0.9 - 1e-6; n -= 0.05) for (let i = M.hold; i >= least - 1e-6; i -= 0.02) { const t = make(n, i); if (t.ok && !best) best = t; } }
    return best || { ...make(M.neck[0], least), ok: false };
  }
  /** Twist lock: a solid peg with two lugs. It goes in with the outer part facing backwards, then turns to the front, where the lugs sit behind a lip. Nothing has to bend, so it suits hands and feet. The lugs are not opposite each other, so there is only one angle at which it comes out. */
  const LUGS = [[0, 70], [145, 50]];
  function twistSize(room, cfg) {
    const g = cfg.gap, fil = cfg.material === 'filament', z0 = 0.15, lc = fil ? 1.4 : 1.2, lf = fil ? 1.4 : 1.2, core0 = fil ? 1.4 : 1.05;
    const make = (wall, thin) => { const out = Math.min(room - wall - g, fil ? 3.4 : 2.8), lug = thin ? g + 0.3 : clamp(0.3 * out, fil ? 0.75 : 0.5, 0.8), core = out - lug; return { twist: true, neck: core, flange: out, bore: out + g, lc, lf, z0, depth: z0 + lc + g + lf + g, wall: room - out - g, ok: core >= core0 && room - out - g >= wall - 1e-6, grip: lug - g }; };
    const full = make(fil ? 1.0 : 0.7); return full.ok || fil ? full : make(0.55, true);
  }
  const fanCut = (r, mid, wide, n = 14) => poly([[0, 0], ...Array.from({ length: n + 1 }, (_, i) => { const a = (mid - wide / 2 + wide * i / n) * RAD; return [r * Math.cos(a), r * Math.sin(a)]; })]);
  function twistTools(s, g, d, o, root) {
    const up = s.z0 + s.lc + g, pad = r => 2 * Math.asin(Math.min(1, 1.3 * g / r)) / RAD, disc = (cs, a, b) => T(T(Manifold.extrude(cs, b - a)).translate([0, 0, a])), core = T(CrossSection.circle(s.neck, 72)), out = T(CrossSection.circle(s.flange, 96)), wide = T(CrossSection.circle(s.bore, 96));
    const lugs = T(CrossSection.union(LUGS.map(([m, w]) => T(out.intersect(fanCut(2 * s.flange, m, w)))))), ways = T(CrossSection.union(LUGS.map(([m, w]) => T(wide.intersect(fanCut(2 * s.bore, m + 180, w + pad(s.neck)))))));
    const tip = T(T(Manifold.cylinder(0.3, s.neck, s.neck - 0.25, 72)).translate([0, 0, up + s.lf - 0.3]));
    const peg = along(U(disc(core, -root, up + s.lf - 0.3), tip, disc(T(core.add(lugs)), up, up + s.lf - 0.3)), d, o);
    const socket = along(U(disc(T(CrossSection.circle(s.neck + g, 72)), -1, up), disc(ways, -1, up), disc(wide, s.z0 + s.lc, s.depth)), d, o);
    return { peg, socket, halves: [], clam: socket, on: m => U(m, peg) };
  }
  /** Ball plug, copied from the hand-made Jamie parts: a thick round block that carries the load, then a short stem and a ball that pops through a tighter throat. The ball is cut away to a cross and a ring, so it can squeeze. dome makes the block a half ball, for the waist. */
  function plugSize(room1, room2, deep, cfg, { dome, block = 3.6, most = 2.4 } = {}) {
    const g = cfg.gap, M = SNAPS[cfg.material] || SNAPS.resin, fil = cfg.material === 'filament', wall = fil ? 1.1 : 0.75, R = Math.min(room1 - wall - g, dome ? 6.5 : most), fins = !fil, lip = fil ? 1 : 0.8;
    const least = fil ? 1.5 : 1.15; let best = null;
    if (R >= least) for (let L = dome ? R : Math.min(block, 2.2 * R); L >= (dome ? R : Math.min(1, block)) - 1e-6; L -= 0.2) {
      const top = dome ? 3 : Math.min(0.85 * R, room2 - wall - g, 2.4); if (top < least) break;
      for (let rb = top; rb >= least - 1e-6; rb -= 0.1) { const n = Math.max(0.64 * rb, fil ? 1.1 : 0.75), hold = fins ? clamp(0.94 * M.bend * rb, 0.04, 0.2) : clamp(M.hold * 0.6, 2 * cfg.accuracy + 0.06, rb - n - g - 0.05), rt = rb - hold, zl = Math.sqrt((rb + g) ** 2 - rt * rt), base = L + g, zb = base + lip + zl, h = n - 0.5 * M.slot, reach = zb - L - 0.1, bend = fins ? hold / rb : 1.35 * hold * Math.max(h, 0.4) / reach ** 2, depth = zb + rb + g;
        if (rt - n < g || depth + 0.9 > deep || bend > M.bend * 1.02) continue; best = { plug: true, neck: R, dome: !!dome, L, n, rb, rt, hold, lip, base, zb, bend, limit: M.bend, fins, slot: M.slot, depth, lc: L, lf: depth - L, z0: 0, bore: R + g, wall: room1 - R - g, ok: true }; break; }
      if (best) break;
    }
    return best || { plug: true, neck: least, bore: least + g, depth: 9, wall: 0, ok: false };
  }
  function plugTools(s, g, d, o, root) {
    const sph = (r, z) => along(T(T(Manifold.sphere(r, 72)).translate([0, 0, z])), d, o), c = Math.min(0.3, s.neck / 6);
    const block = s.dome ? U(and(sph(s.neck, 0), rod(d, 20, 0, 20, o)), rod(d, s.neck * 0.9, -root, 0.05, o)) : lathe([[0, -root], [s.neck, -root], [s.neck, s.L - c], [s.neck - c, s.L], [0, s.L]], d, o), stem = rod(d, s.n, s.L - 0.3, s.zb, o);
    let ball = sph(s.rb, s.zb);
    if (s.fins) { const w = 0.5 * s.rb, b = 2.2 * s.rb, keep = U(...[[w, b, b], [b, w, b], [b, b, 0.42 * s.rb]].map(q => along(T(T(Manifold.cube(q, true)).translate([0, 0, s.zb])), d, o))); ball = and(ball, keep); }
    let peg = U(block, stem, ball); if (!s.fins) peg = minus(peg, crossCut(s.slot, s.L + 0.15 + s.slot / 2, s.zb + s.rb + 1, s.rb + 0.3, d, o));
    const open = s.dome ? and(sph(s.neck + g, 0), rod(d, 30, -1, 30, o)) : lathe([[0, -1], [s.neck + g + 0.25, -1], [s.neck + g + 0.25, 0], [s.neck + g, 0.25], [s.neck + g, s.base], [0, s.base]], d, o);
    const lead = 0.25, throat = lathe([[0, s.base - (s.dome ? 1 : 0.1)], [s.rt + lead, s.base - (s.dome ? 1 : 0.1)], [s.rt + lead, s.base], [s.rt, s.base + lead], [s.rt, s.zb], [0, s.zb]], d, o), socket = U(open, throat, sph(s.rb + g, s.zb));
    return { peg, socket, halves: [], clam: socket, on: m => U(m, peg) };
  }
  /** Ridge peg, as on the hand-made hips and thighs: a thick solid peg with a low ring near its root that clicks into a groove just inside the hole. */
  function ridgeSize(room, deep, cfg, most = 3.8) {
    const g = cfg.gap, M = SNAPS[cfg.material] || SNAPS.resin, fil = cfg.material === 'filament', wall = fil ? 1.3 : 1, R = Math.min(room - wall - g, most), L = Math.min(6.7, deep - 1), hold = clamp(0.8 * M.bend * (R + g), 0.07, 0.2);
    return { ridge: true, neck: R, L, hold, bend: hold / (R + g), limit: M.bend, z: 1.3, depth: L + 0.3, lc: L / 2, lf: L / 2, z0: 0, bore: R + g, wall: room - R - g, ok: R >= (fil ? 1.8 : 1.5) && L >= 2.8 };
  }
  function ridgeTools(s, g, d, o, root) {
    const r = s.neck, h = g + s.hold, z = s.z;
    const peg = lathe([[0, -root], [r, -root], [r, z - 0.25 - h], [r + h, z - 0.25], [r + h, z + 0.25], [r, z + 0.25 + 1.4 * h], [r, s.L - 0.5], [r - 0.4, s.L], [0, s.L]], d, o);
    const q = r + g, k = s.hold + Math.min(0.1, g * 0.8), socket = lathe([[0, -1], [q + 0.35, -1], [q + 0.35, 0], [q, 0.35], [q, z - 0.3 - k], [q + k, z - 0.3], [q + k, z + 0.3], [q, z + 0.3 + 1.4 * k], [q, s.L + 0.3], [0, s.L + 0.3]], d, o);
    return { peg, socket, halves: [], clam: socket, on: m => U(m, peg) };
  }
  /** A cross-shaped cut with round ends, from z a to z b along d. */
  function crossCut(slot, a, b, wide, d, o) {
    const bar = U(T(T(Manifold.cube([slot, 2 * wide, b - a], true)).translate([0, 0, (a + b) / 2])), T(T(T(Manifold.cylinder(2 * wide, slot / 2, slot / 2, 20, true)).rotate([90, 0, 0])).translate([0, 0, a])));
    return along(U(bar, T(bar.rotate([0, 0, 90]))), d, o);
  }
  const lathe = (pts, d, o, n = 72) => along(T(Manifold.revolve(poly(pts), n)), d, o);
  function snapTools(s, g, d, o, root) {
    const zl = s.z0 + s.zl, top = s.z0 + s.top, down = Math.max(root, s.into > 0 ? s.into + 0.8 : 0), lip = s.z0 + s.lc, r = s.neck;
    const peg = lathe([[0, -down], [r, -down], [r, zl], [s.flange, zl + s.rise], [s.flange, zl + s.rise + 0.35], [s.tip, top], [0, top]], d, o);
    const slots = U(crossCut(s.slot, 0.01, top + 1, s.flange + 0.3, d, o), ...(s.into > 0.01 ? [crossCut(s.slot, -s.into, 0.1, s.moat - 0.02, d, o)] : []));
    const socket = lathe([[0, -1], [r + g + 0.3, -1], [r + g + 0.3, s.z0], [r + g, s.z0 + 0.3], [r + g, lip], [s.bore, lip + s.rise], [s.bore, s.depth], [0, s.depth]], d, o);
    const room = s.into > 0.01 ? lathe([[0, -s.into], [s.moat, -s.into], [s.moat, 0.5], [0, 0.5]], d, o) : null;
    return { peg, socket, halves: [], clam: socket, slots, room, on: (m, free) => minus(U(room && !free ? minus(m, room) : m, peg), slots) };
  }

  /** Captive swivel: a flanged peg held by a split collar that is glued into the socket. */
  function swivelSize(room, cfg, o = {}) {
    if (cfg.fix === 'snap' && !o.trap) return snapSize(room, cfg, o);
    const g = cfg.gap, w = cfg.wall, ring = cfg.material === 'filament' ? 1.2 : 0.9;
    const neck = cfg.neck || clamp(0.36 * room, 1.25, 2.3), bore = neck + ring + g, lc = 2, lf = 1.2, z0 = 0.15;
    return { neck, flange: neck + ring, bore, lc, lf, z0, depth: z0 + lc + g + lf + g, ok: room - bore >= w, wall: room - bore };
  }
  function swivelTools(s, g, d, o, root) {
    if (s.snap) return snapTools(s, g, d, o, root); if (s.twist) return twistTools(s, g, d, o, root); if (s.plug) return plugTools(s, g, d, o, root); if (s.ridge) return ridgeTools(s, g, d, o, root);
    const peg = along(U(T(T(Manifold.cylinder(root + s.z0 + s.lc + g + 0.1, s.neck, s.neck, 64)).translate([0, 0, -root])),
      T(T(Manifold.cylinder(s.lf, s.flange, s.flange, 64)).translate([0, 0, s.z0 + s.lc + g]))), d, o);
    const socket = along(T(T(Manifold.cylinder(s.depth + 1, s.bore, s.bore, 72)).translate([0, 0, -1])), d, o);
    const ring = minus(T(Manifold.cylinder(s.lc, s.bore - 0.06, s.bore - 0.06, 72)), T(T(Manifold.cylinder(s.lc + 2, s.neck + g, s.neck + g, 64)).translate([0, 0, -1])));
    // when the part is made in two halves they close round the peg themselves, so the socket is cut to its shape and needs no collar
    const clam = along(U(T(T(Manifold.cylinder(s.z0 + s.lc + 1.1, s.neck + g, s.neck + g, 72)).translate([0, 0, -1])),
      T(T(Manifold.cylinder(s.depth - s.z0 - s.lc, s.flange + g, s.flange + g, 72)).translate([0, 0, s.z0 + s.lc]))), d, o);
    const at = T(ring.translate([0, 0, s.z0]));
    const halves = [1, -1].map(k => along(T(at.trimByPlane([k, 0, 0], 0.04)), d, o));
    return { peg, socket, halves, clam, on: m => U(m, peg) };
  }

  // ------------------------------------------------------------------ build
  function build(solid, points, cfgIn, say) {
    setBody(cfgIn.kind); setFix(cfgIn.fix ?? DEFAULTS.fix); const beast = cfgIn.kind === 'ape' || cfgIn.kind === 'four', four = cfgIn.kind === 'four';
    const mat = MATERIALS[cfgIn.material] || MATERIALS.resin;
    const cfg = { ...DEFAULTS, ...cfgIn, wall: mat.wall, on: { ...DEFAULTS.on, ...(cfgIn.on || {}) } }, G = { ...points }; let g = cfg.gap;
    const parts = {}, nodes = [], hardware = [], rods = [], joints = [], warn = [];
    const rep0 = { warn };
    // rod holes: measured from printed kits when a library is given (never tighter than this material needs)
    const lib = cfg.fits || {}, acc = cfg.accuracy ?? mat.accuracy, ringMin = 1;
    const snug = cfg.rod / 2 + Math.max(mat.rodSnug / 2, acc * 0.7, lib.snug || 0), free = cfg.bore ? cfg.bore / 2 : cfg.rod / 2 + Math.max(mat.rodFree / 2, acc + 0.03, lib.free || 0);
    const snaps = cfg.fix === 'snap', SN = SNAPS[cfg.material] || SNAPS.resin, fil = cfg.material === 'filament';
    /** The pin for a hinge: a metal rod, or a printed pin sized to the limb. */
    const pinFor = wide => { if (!snaps) return { r: cfg.rod / 2, snug, free, metal: true }; const r = fil ? (wide > 9 ? 1.4 : 1.15) : wide > 9.5 ? 1.15 : wide > 6.5 ? 0.95 : 0.8; return { r, snug: r + Math.max(0.05, acc), free: r + Math.max(0.1, acc + 0.05) }; };
    /** Holes and pin through a fork. It goes in from `end`; `start` is the blind end and `near` the face of the far cheek. A printed pin has a split end that opens in a wider pocket there, so it locks. */
    function axle({ pn, dir, o, start, near, end, label, node, head }) {
      const top = head && !pn.metal && { peg: and(head.skin, rod(dir, head.r - 0.08, head.at + 0.08, end + 3, o)), hole: rod(dir, head.r, head.at, end + 3, o) }, capped = m => top ? U(m, top.peg) : m, holed = m => top ? U(m, top.hole) : m;
      if (pn.metal) { const mm = r1(end - start - 0.5); rods.push({ joint: label, mm, glue: 'with one drop at the open end only' }); hardware.push({ name: `${label} rod`, m: rod(dir, pn.r, start + 0.05, start + mm, o), node, metal: true }); return { hole: rod(dir, pn.snug, start, end + 3, o), fits: [fitOf('Rod, turning side', pn.free - pn.r), fitOf('Rod, gripped side', pn.snug - pn.r, true)] }; }
      const i = SN.pin, slit = fil ? 0.75 : 0.5, rb = pn.snug + i, z0 = start + 0.08, taper = 0.55, z1 = z0 + taper + 0.3, z2 = z1 + 0.3 * (rb - pn.r), room = z2 + 0.08 - start, stop = end - 0.25, h = pn.r - slit / 2, L = Math.sqrt(1.7 * i * h / SN.bend), split = z1 + L, locks = near - start >= room + 0.4 && split < stop - 1.2;
      const fits = [fitOf('Pin, turning side', pn.free - pn.r), fitOf('Pin, in the fork', pn.snug - pn.r, true)], name = `${label} pin`;
      if (!locks) { hardware.push({ name, m: capped(rod(dir, pn.r, z0, stop, o)), node, pin: true, way: dir, glue: 'one drop at the open end of the hole only' }); return { hole: holed(rod(dir, pn.snug, start, end + 3, o)), fits, glued: true }; }
      const body = lathe([[0, z0], [pn.r - 0.15, z0], [rb, z0 + taper], [rb, z1], [pn.r, z2], [pn.r, stop], [0, stop]], dir, o, 48), cut = along(U(T(T(Manifold.cube([slit, 6, split - z0 + 1], true)).translate([0, 0, (split + z0 - 1) / 2])), T(T(T(Manifold.cylinder(6, slit / 2, slit / 2, 20, true)).rotate([90, 0, 0])).translate([0, 0, split]))), dir, o);
      hardware.push({ name, m: capped(minus(body, cut)), node, pin: true, way: dir, snap: true });
      return { hole: holed(U(rod(dir, pn.snug, start + 0.2, end + 3, o), rod(dir, rb + 0.08, start, start + room, o))), fits, snap: { hold: i, bend: r3(1.7 * i * h / L ** 2), limit: SN.bend } };
    }
    const snapOf = z => z.snap || z.plug || z.ridge ? { hold: r2(z.hold), bend: r3(z.bend), limit: z.limit } : undefined;
    // which joint goes where; a joint can be switched off with 'none'
    const typeOf = id => { const k = kindOf(id); if (cfg.on[k === 'ankle' ? 'boot' : k] === false) return 'none'; const t = cfg.types?.[id]; return KINDS[k].types.includes(t) ? t : k === 'shoulder' && cfg.shoulder === 'simple' ? 'collar' : KINDS[k].types[0]; };
    const uses = id => (id !== 'tail' || !!G.tail) && typeOf(id) !== 'none';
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
    const attempt = (label, fn, id) => { say?.(label); const mark = { h: hardware.length, r: rods.length, n: nodes.length, w: warn.length }; const keep = { ...parts }; try { fn(); if (pool.length > 25) flush([solid, ...Object.values(parts), ...hardware.map(h => h.m)]); return true; } catch (e) { hardware.length = mark.h; rods.length = mark.r; nodes.length = mark.n; for (const k in parts) delete parts[k]; Object.assign(parts, keep); for (const i of [].concat(id || [])) joints.push({ id: i, key: typeOf(i), label: jointLabel(i), type: 'skipped', ok: false, note: String(e.message || e) }); if (!id) joints.push({ label, type: 'skipped', ok: false, note: String(e.message || e) }); return false; } };
    const side = k => k === 'L' ? 1 : -1, word = k => k === 'L' ? 'left' : 'right';
    const FRONT = [0, -1, 0], UP = [0, 0, 1];
    const root = cfg.limb ? 'Upper arm left' : 'Torso'; parts[root] = solid; node(root, null, []);
    // two-part torso: the seam runs through the shoulder axes, and the neck and waist pegs are moved onto it
    const shell = !beast && (cfg.torso === 'halves' || cfg.torso === 'hollow'), one = cfg.sides?.length === 1;
    const seam = shell ? (uses('shoulderL') ? (one ? G['shoulder' + cfg.sides[0]][1] : (G.shoulderL[1] + G.shoulderR[1]) / 2) : G.waist[1]) : 0;
    const onSeam = y => shell && Math.abs(y - seam) <= 0.3;
    if (shell) for (const k of ['neck', 'waist']) { const q = [G[k][0], seam, G[k][2]]; if (inside(solid, q)) G[k] = q; }
    const tip = (a, b, n) => V.add(b, V.mul(V.norm(V.sub(b, a)), n));

    /** Plane cut and swivel between two parts. n points to the child. host keeps the socket. */
    function swivel({ id, parent, child, p, n, host, label, range, seed, axisName, clear = 99, small, noRod }) {
      const want = typeOf(id); if (want === 'ball') return ballCut({ id, parent, child, p, n, label, seed });
      setGap(id, 'collar');
      n = V.norm(n);
      const P = parts[parent], off = V.dot(n, p);
      if (!inside(P, p)) throw new Error('the dot is outside the sculpt');
      let kid = T(P.trimByPlane(n, off)), dad;
      if (seed) {
        const all = kid.decompose().map(T), pick = small ? smallest(all, seed, P) : nearest(kid, seed), box = m => JSON.stringify(m.boundingBox()), rest = all.filter(m => m.volume() > 0.5 && box(m) !== box(pick));
        kid = pick; dad = T(P.trimByPlane(V.mul(n, -1), -off)); if (rest.length) dad = U(dad, ...rest); dad = largest(dad, rep0, label);
      }
      else { kid = largest(kid, rep0, label); dad = largest(T(P.trimByPlane(V.mul(n, -1), -off)), rep0, label); }
      kid = T(kid.trimByPlane(n, off + Math.max(0.1, g * 0.7))); // running gap at the seam
      const hostM = host === 'child' ? kid : dad, dir = host === 'child' ? n : V.mul(n, -1);
      let clam = host === 'parent' && parent === 'Torso' && onSeam(p[1]); const other = host === 'child' ? dad : kid, IN = V.mul(dir, -1), s1 = V.add(p, V.mul(IN, 0.15));
      const s0 = V.add(p, V.mul(dir, 0.15)), room0 = roomAround(hostM, s0, dir, 3.8), far = { back: Math.min(3.5, clear - 0.5, (exit(other, s1, IN, 60) ?? 0) - 1.2), backRoom: roomAround(other, s1, IN, 3) };
      const reach0 = Math.min((exit(hostM, s0, dir, 60) ?? 0) - 0.3, clear), c2 = { ...cfg, gap: g, accuracy: acc };
      let s = want === 'twist' ? twistSize(room0, { ...cfg, gap: g }) : want === 'plug' && snaps ? plugSize(id === 'waist' ? Math.min(room0, 7.3) : room0, room0, reach0, c2, id === 'waist' ? { dome: true } : { block: 2.4, most: 2.8 }) : want === 'ridge' && snaps ? ridgeSize(room0, reach0, c2) : swivelSize(room0, { ...cfg, gap: g }, { trap: clam, ...far });
      if ((s.plug || s.ridge) && !s.ok) s = swivelSize(room0, { ...cfg, gap: g }, { trap: clam, ...far }); // no room for the sturdy peg, so the slimmer snap is used
      if (s.plug || s.ridge) clam = false;
      if (snaps && clam && !s.ok) { const z = snapSize(room0, { ...cfg, gap: g }, far); if (z.ok) { s = z; clam = false; } } // a slim neck or waist has no room for a trapped peg, but a snap fits
      const deep = exit(hostM, s0, dir, 60) ?? 0;
      const fits = s.ok && (s.plug || s.ridge || deep > s.depth + 1 && clear > s.depth + 0.8);
      if (clear < 2) throw new Error('there is not enough limb between the two joints beside it');
      if (want !== 'rodpin' && fits) {
        const t = swivelTools(s, g, dir, p, 1.8);
        if (host === 'child') { kid = minus(kid, t.socket); dad = t.on(dad); } else { dad = minus(dad, clam ? t.clam : t.socket); kid = t.on(kid); }
        if (!clam) t.halves.forEach((h, i) => hardware.push({ name: `${label} ring ${i + 1}`, m: h, node: host === 'child' ? child : parent, glue: `the socket in the ${host === 'child' ? child : parent}` }));
        addJoint(id, s.twist ? 'twist' : s.plug ? 'plug' : s.ridge ? 'ridge' : 'collar', { twist: s.twist ? r2(s.grip) : undefined, wall: r1(s.wall), size: `peg ${r1(2 * s.neck)} mm`, reach: s.lc + s.lf, snap: snapOf(s), fits: [fitOf(s.snap || s.twist || s.plug || s.ridge ? 'Peg in its socket' : clam ? 'Peg in the torso' : 'Peg in its ring', g)] });
      } else {
        if (noRod && want !== 'rodpin') throw new Error('too thin for a snap swivel');
        const room = Math.min(roomAround(kid, V.add(p, V.mul(n, 0.2)), n, 3), roomAround(dad, V.sub(p, V.mul(n, 0.2)), V.mul(n, -1), 3));
        if (room < snug + 0.7) throw new Error(`the limb is only ${r1(2 * room)} mm thick here, too thin for a ${cfg.rod} mm rod`);
        const L = Math.min(4, clear - 0.5, (exit(kid, V.add(p, V.mul(n, 0.2)), n, 20) ?? 0) - 0.8, (exit(dad, V.sub(p, V.mul(n, 0.2)), V.mul(n, -1), 20) ?? 0) - 0.8);
        if (L < 1.5) throw new Error('no depth for a rod here');
        kid = minus(kid, rod(n, snug, -1, L, p)); dad = minus(dad, rod(n, free, -L, 1, p));
        rods.push({ joint: label, mm: r1(2 * L - 0.4), glue: `into the ${child} only` });
        hardware.push({ name: `${label} rod`, m: rod(n, cfg.rod / 2, -L + 0.2, L - 0.2, p), node: child, metal: true });
        addJoint(id, 'rodpin', { wall: r1(room - free), size: `rod ${cfg.rod} mm`, reach: L, fits: [fitOf('Rod, turning side', free - cfg.rod / 2), fitOf('Rod, glued side', snug - cfg.rod / 2, true)], swapped: want !== 'rodpin' ? s.snap || s.twist ? `This limb is only ${r1(2 * room)} mm thick, too little for a locking peg in this material, so a metal rod was used.` : s.ok ? 'There is not enough length here for a captive swivel, so a rod swivel was used.' : `A captive swivel needs ${(Math.ceil(20 * (s.bore + cfg.wall)) / 10 + 0.1).toFixed(1)} mm of thickness and there is ${(Math.floor(20 * room0) / 10).toFixed(1)} mm, so a rod swivel was used.` : undefined });
      }
      parts[parent] = dad; parts[child] = kid;
      node(child, parent, [{ id: child + '.turn', name: axisName || 'Turn', p, axis: n, min: range[0], max: range[1] }], label);
    }

    /** Knuckle hinge on a metal rod. F is the way the lower part folds. */
    /** Parts a foot from its leg with the joint down inside the shoe. The sock or ankle carries on into the shoe as one smooth rounded end, with the ball under it. */
    function shoeCut({ id, parent, child, edge, label, range, tilt }) {
      const want = typeOf(id); setGap(id, 'collar'); const P = parts[parent], { n, p, hem } = edge, IN = V.mul(n, -1), [x, y] = hem.axes, c2 = { ...cfg, gap: g, accuracy: acc }, skin = fil ? 0.8 : 0.5, M = 180, dA = 0.2; let lift = 0;
      const flat = T(P.transform(hem.back)), cut = a => T(T(flat.slice(hem.low + lift - a)).translate(hem.off)), radii = a => { const r = new Float64Array(M).fill(99); for (const q of cut(a).toPolygons()) for (let i = 0; i < q.length; i++) { const [x0, y0] = q[i], b = q[(i + 1) % q.length], dx = b[0] - x0, dy = b[1] - y0, t0 = Math.atan2(y0, x0) / (2 * Math.PI) * M, dt = Math.atan2(x0 * b[1] - y0 * b[0], x0 * b[0] + y0 * b[1]) / (2 * Math.PI) * M; for (let k = Math.ceil(Math.min(t0, t0 + dt)); k <= Math.floor(Math.max(t0, t0 + dt)); k++) { const u = k / M * 2 * Math.PI, c = Math.cos(u), d = Math.sin(u), e = dx * d - dy * c; if (Math.abs(e) < 1e-9) continue; const t = (y0 * dx - x0 * dy) / e, j = ((k % M) + M) % M; if (t > 0) r[j] = Math.min(r[j], t); } } return r; };
      const roll = (r, w, f) => Float64Array.from(r, (_, i) => f(Array.from({ length: 2 * w + 1 }, (_, k) => r[(i + k - w + M) % M]))), top = l => Math.max(...l), mean = l => l.reduce((a, b) => a + b) / l.length;
      // start above the laces and the tongue, where there is nothing but sock all the way round
      if (!hem.bare) { const clear = () => { const c = cut(-0.1).decompose().map(T).filter(q => q.area() > 0.04); if (c.length !== 1) return false; const a = roll(radii(-0.1), 2, top), b = roll(radii(-1.6), 2, top); return a.every((v, j) => v < b[j] + 0.5); }; while (lift < 5 && !clear()) lift += 0.2; if (lift >= 5) throw new Error('the ankle is not clear of the shoe'); }
      const low = V.add(p, V.mul(n, hem.low + lift - hem.at)), far = 8 + lift, rows = []; for (let a = 0; a <= far; a += dA) rows.push(radii(a + 0.01)); const start = roll(radii(-0.1), 3, top); if (top([...start]) > 12) throw new Error('the ankle is not clear of the shoe');
      // follow the skin down on every side until the shoe covers it: there the surface jumps outwards
      const sock = [start], open = [new Uint8Array(M).fill(1)]; for (let i = 1; i < rows.length; i++) { const now = roll(rows[i], 3, top), was = sock[i - 1], o = new Uint8Array(M), r = new Float64Array(M); for (let j = 0; j < M; j++) { o[j] = open[i - 1][j] && now[j] < was[j] + 0.16 && now[j] < start[j] + 1.1 ? 1 : 0; r[j] = o[j] ? now[j] : was[j]; } sock.push(r); open.push(o); }
      const between = (L, a) => { const u = clamp(a / dA, 0, L.length - 1.001), i = Math.floor(u), f = u - i; return L[i].map((v, j) => v * (1 - f) + L[i + 1][j] * f); }, mild = rows.map(r => roll(r, 2, l => Math.min(...l)).map(v => Math.min(v, 40) - skin)), row = a => clamp(Math.round(a / dA), 0, rows.length - 1), share = a => mean([...open[row(a)]]); let lip = 0; if (!hem.bare) { while (lip < 6.5 + lift && share(lip) > 0.35) lip += dA; }
      if (!hem.bare && share(lip) > 0.42) throw new Error('no shoe opening was found here');
      let s, rec, base; fit: for (; lip >= 0; lip -= 0.3) { for (const t of [1.8, 1.3, 0.9, 0.5]) {
        rec = lip + t; base = V.add(low, V.mul(IN, rec)); const s0 = V.add(base, V.mul(IN, 0.1)), room1 = roomAround(P, s0, IN, 1.5), room2 = roomAround(P, s0, IN, 5), deep = (exit(P, s0, IN, 60) ?? 0) - 0.3;
        s = plugSize(room1, room2, deep, c2, { block: Math.min(0.6, t), most: 2.6 }); if (s.ok && deep >= s.depth + 0.5) break fit; s = null; } if (hem.bare) break; }
      if (!s) throw new Error('there is not enough shoe for a joint inside it'); lip = Math.max(0, lip);
      const wall = row(lip), rim = roll(sock[wall], 4, mean), list = []; for (let a = -0.16; a < rec; a += 0.1) list.push(a); list.push(rec);
      // under the rim the sock gets slimmer, so that it can turn and tip in there
      const hid = Float64Array.from(start, (_, j) => { let i = 0; while (i < open.length && open[i][j]) i++; return i * dA; }), slim = (a, j) => 0.34 + 0.34 * Math.max(0, a - hid[j]), easy = roll(hid, 7, mean);
      /** The radius of the rounded end at a depth, and the most the shoe can be hollowed there. */
      const keep = a => between(mild, a), shape = a => { if (a <= lip && !hem.bare) { const q = roll(roll(between(sock, a), 3, top), 2, mean), o = open[row(Math.max(0, a))], k = keep(a); return roll(q.map((v, j) => o[j] ? v + 0.05 : Math.max(s.neck, Math.min(v - slim(a, j), k[j] - g))), 1, mean); } const u = clamp((a - lip) / (rec - lip), 0, 1), f = Math.sqrt(Math.max(0, 1 - u * u)), k = keep(a); return rim.map((v, j) => s.neck + Math.max(0, Math.min(v - (open[wall][j] ? 0 : slim(a, j)), k[j] - g) - s.neck) * f); };
      const body = (list, rad) => { const v = [], t = [], L = list.length, at = (a, r, u) => v.push(...V.add(V.add(low, V.mul(IN, a)), V.add(V.mul(x, r * Math.cos(u)), V.mul(y, r * Math.sin(u))))); list.forEach(a => { const r = rad(a); for (let j = 0; j < M; j++) at(a, Math.max(0.3, r[j]), j / M * 2 * Math.PI); }); at(list[0], 0, 0); at(list[L - 1], 0, 0); for (let i = 0; i + 1 < L; i++) for (let j = 0; j < M; j++) { const a = i * M + j, b = i * M + (j + 1) % M, c = a + M, d = b + M; t.push(a, c, b, b, c, d); } for (let j = 0; j < M; j++) { const k = (j + 1) % M; t.push(L * M, j, k, L * M + 1, (L - 1) * M + k, (L - 1) * M + j); } let m = T(new Manifold(new Mesh({ numProp: 3, vertProperties: new Float32Array(v), triVerts: new Uint32Array(t) }))); if (m.volume() < 0) { for (let i = 0; i < t.length; i += 3) [t[i + 1], t[i + 2]] = [t[i + 2], t[i + 1]]; m = T(new Manifold(new Mesh({ numProp: 3, vertProperties: new Float32Array(v), triVerts: new Uint32Array(t) }))); } return m; };
      const even = (f, w) => a => roll(f(a), w, mean), end = body(list, shape), room = body([...list, rec + g], a => { const r = [a - 1.2 * g, a - 0.5 * g, a, a + g].map(q => shape(clamp(q, list[0], rec - 1e-3))); return roll(r[0].map((_, j) => Math.max(...r.map(q => q[j])) + g), 2, top); });
      let inner = largest(T(P.trimByPlane(n, V.dot(n, low) + 0.1)), rep0, label), shoe = largest(T(P.trimByPlane(IN, -V.dot(n, low))), rep0, label);
      const t = swivelTools(s, g, IN, base, 0.4), skinOnly = hem.bare ? end : and(P, end); inner = largest(t.on(U(inner, skinOnly)), rep0, label);
      const c = V.add(base, V.mul(IN, s.zb)), may = body([-1, ...list, rec + 0.6, rec + 1.2].filter((a, i, l) => !i || a - l[i - 1] > 0.05), even(a => { const k = keep(a); return k.map((v, j) => { const over = easy[j] >= lip - 0.1 ? 0.3 : 0.12; return v + (skin - 0.32) * clamp(1 - (a - easy[j] - 0.5), 0, 1) + 1.5 * clamp((easy[j] + over - a) / 0.25, 0, 1); }); }, 2)), moves = [], near = T(and(U(inner, room), T(T(Manifold.sphere(s.zb + rec + 1.2, 48)).translate(c))).simplify(0.02));
      for (let a = range[0]; a < range[1] + 1; a += 10) if (Math.abs(a) > 1) moves.push(T(room.transform(rotAbout(c, n, a))));
      for (const [ax, a] of [[[1, 0, 0], tilt], [[1, 0, 0], tilt / 2], [[0, 1, 0], tilt / 2], [[0, 1, 0], tilt / 4]]) for (const q of [1, -1]) moves.push(T(near.transform(rotAbout(c, ax, q * a))));
      if (cfg.peek) console.log(label, { lip, rec, share: share(lip), neck: s.neck, rb: s.rb, low: low[2] });
      shoe = largest(minus(shoe, room, t.socket, and(U(...moves), may)), rep0, label);
      parts[parent] = inner; parts[child] = shoe;
      node(child, parent, [{ id: child + '.turn', name: 'Turn', p: c, axis: IN, min: range[0], max: range[1] }, { id: child + '.nod', name: 'Tilt forward and back', p: c, axis: [-1, 0, 0], min: -tilt, max: tilt }, { id: child + '.lean', name: 'Tilt sideways', p: c, axis: [0, 1, 0], min: -tilt / 2, max: tilt / 2 }], label);
      addJoint(id, 'plug', { hem: true, wall: r1(s.wall), size: `in the shoe, ball ${r1(2 * s.rb)} mm`, reach: s.lc + s.lf, snap: snapOf(s), fits: [fitOf('Ball in the shoe', g)] });
    }
    /** Parts a hand from its sleeve, or a sock from its shoe. The sleeve stays whole to its hem and is opened up a little inside. The hand gets a solid round block that goes up into it. */
    function hemCut({ id, parent, child, edge, host, label, range, tilt = 0 }) {
      const want = typeOf(id); setGap(id, 'collar'); const P = parts[parent], { n, p, hem } = edge, IN = V.mul(n, -1), [x, y] = hem.axes, low = V.add(p, V.mul(n, hem.low - hem.at)), c2 = { ...cfg, gap: g, accuracy: acc }, skin = fil ? 0.8 : 0.5;
      const col = (cs, a, h) => T(T(Manifold.extrude(cs, h)).transform(frame(x, y, n, V.add(low, V.mul(n, a))))), flat = T(P.transform(hem.back)), sec = a => T(T(flat.slice(hem.low - a)).translate(hem.off));
      const main = cs => { const l = cs.decompose().map(T).sort((a, b) => b.area() - a.area()); return l[0]; };
      const C = T(main(hem.sock || hem.under).simplify(0.02)), full = range[1] - range[0] > 299, reach2 = (cs, pick) => pick(...cs.toPolygons().flat().map(v => Math.hypot(...v))), gapTo = cs => { let d = 99; for (const q of cs.toPolygons()) q.forEach((a, i) => { const b = q[(i + 1) % q.length], ux = b[0] - a[0], uy = b[1] - a[1], t = clamp(-(a[0] * ux + a[1] * uy) / (ux * ux + uy * uy || 1), 0, 1); d = Math.min(d, Math.hypot(a[0] + t * ux, a[1] + t * uy)); }); return d; };
      let round = T(CrossSection.hull([C])); if (full) { const r = Math.min(reach2(round, Math.max) - 0.15, ...[0.75, 1.5, 2.25].map(a => gapTo(sec(a)) - skin - g)); if (r < 1.1) throw new Error('the cuff is too thin for a wrist peg'); round = circle(r); } // a wrist that turns all the way round has to be round where it goes in

      // how far down the cuff or the rim of the shoe is still open on some side: there the skin of the wrist or sock must show
      // the sock is followed down as it widens, a little at a time, so that the shoe round it is not taken for sock
      let lip = 0; const trail = []; if (!hem.bare) { let now = full ? round : C; for (let a = 0; a <= 7; a += 0.2) { const here = sec(a + 0.1); if (!full) { const q = T(here.intersect(T(C.offset(Math.min(0.06 + 0.1 * a, 0.5), 'Round')))); if (!q.isEmpty()) now = T(main(q).simplify(0.025)); } trail.push([a, now]); lip = a; const ring = T(now.offset(0.3, 'Round')), band = ring.area() - now.area(); if (T(ring.subtract(here)).area() < (tilt ? 0.35 : 0.2) * band) break; } if (!full) round = T(CrossSection.hull([now])); }
      if (cfg.peek && globalThis.DUMPW) globalThis.DUMPW(label, [-3, -2.5, -2, -1.5, -1, -0.5, 0, 0.5, 1, 1.5, 2, 3].map(a => [a, sec(a).toPolygons()]), C.toPolygons(), round.toPolygons());
      // crumbs of sock too thin to print are not left standing on the shoe
      const crumbs = full ? [] : trail.map(([a, q]) => { const rest = T(sec(a + 0.1).subtract(T(q.offset(g + 0.02, 'Round')))), firm = T(T(rest.offset(-0.22, 'Round')).offset(0.3, 'Round')), thin = T(rest.subtract(firm)); return thin.isEmpty() ? null : col(thin, -a - 0.22, 0.24); }).filter(Boolean);
      const track = (grow, over) => U(...trail.map(([a, q]) => col(T(q.offset(grow, 'Round')), -a - 0.2 - over, 0.2 + 2 * over)));
      const far = reach2(round, Math.max);
      let s, rec, base; for (const t of tilt ? [1.8, 1.3, 0.9, 0.5, 0.3] : [1.5, 1.1, 0.8, 0.5]) {
        rec = lip + t; base = V.add(low, V.mul(IN, rec)); const s0 = V.add(base, V.mul(IN, 0.1)), room1 = roomAround(P, s0, IN, 2.4), room2 = roomAround(P, s0, IN, 6), deep = (exit(P, s0, IN, 60) ?? 0) - 0.3, block = tilt ? Math.min(0.6, t) : 2.6;
        s = want === 'twist' ? twistSize(room1, c2) : want === 'plug' ? plugSize(room1, room2, deep, c2, { block }) : snapSize(room1, c2, { back: 0 }); if (!s.ok && want === 'plug') s = twistSize(room1, c2); s.ok = s.ok && deep >= s.depth + 0.8; if (s.ok) break;
      }
      if (cfg.peek) console.log(label, { lip, far, ok: s.ok, low, step: hem.step });
      if (!s?.ok) throw new Error('there is not enough sleeve for a peg');
      let inner = largest(T(P.trimByPlane(n, V.dot(n, low) + (hem.bare ? 0.35 * g : 0.7 * g + 0.04))), rep0, label), sleeve = largest(T(P.trimByPlane(IN, -V.dot(n, low) + (hem.bare ? 0.35 * g : 0))), rep0, label);
      if (hem.sock) { const slab = T(T(inner.trimByPlane(IN, -V.dot(n, low) - 3.5))), stray = minus(slab, col(T(hem.sock.offset(0.3, 'Round')), -1, 6)); if (stray.volume() > 0.02) { inner = largest(minus(inner, stray), rep0, label); sleeve = U(sleeve, T(minus(stray, col(T(hem.sock.offset(0.3 + g, 'Round')), -1, 6)).translate(V.mul(IN, 0.12)))); } }
      if (full && !hem.bare) { const under = T(sec(-1.3).add(sec(-1.8))); if (!under.isEmpty()) { const slab = T(inner.trimByPlane(IN, -V.dot(n, low) - 1.1)), stray = minus(slab, col(T(under.offset(0.45, 'Round')), -0.5, 3)); if (stray.volume() > 0.01) { const fat = [0, 60, 120, 180, 240, 300].map(a => T(stray.translate(V.add(V.mul(x, g * Math.cos(a * RAD)), V.mul(y, g * Math.sin(a * RAD)))))); inner = largest(minus(inner, stray, ...fat, T(stray.translate(V.mul(n, g)))), rep0, label); sleeve = largest(U(sleeve, T(stray.translate(V.mul(IN, 0.12)))), rep0, label); } } }
      // the wrist or ankle carries on into the sleeve or shoe and rounds over smoothly into the peg
      const keep = []; for (let a = 0; a <= rec + 1.5; a += 0.25) keep.push([a, T(sec(a + 0.02).offset(-skin, 'Round'))]);
      const inside2 = a => keep[Math.min(keep.length - 1, Math.round(a / 0.25))][1], N = 9, lay = (grow, drop) => Array.from({ length: N + 1 }, (_, i) => { const w = i / N, a = lip + (rec - lip) * Math.sin(w * Math.PI / 2), d = (far - s.neck) * (1 - Math.cos(w * Math.PI / 2)); let q = T(round.offset(-d, 'Round')); if (a > lip + 0.01 || hem.bare) q = T(T(q.intersect(T(inside2(a).offset(-g, 'Round')))).add(circle(s.neck))); return [a + (i ? drop : 0), T(T(CrossSection.hull([q])).offset(grow, 'Round'))]; });
      const dome = (grow, drop) => { const l = lay(grow, drop); return U(...l.slice(1).map(([a, q], i) => T(Manifold.hull([col(l[i][1], -l[i][0] - 0.01, 0.01), col(q, -a - 0.01, 0.01)])))); };
      const plug = dome(0, 0), neck = lip > 0 ? full ? col(round, -lip - 0.1, lip + 0.4) : and(P, U(track(0.02, 0.01), col(T(C.offset(0.1, 'Round')), -0.15, 0.5))) : null, shoulder = full ? and(T(Manifold.hull([col(T(round.offset(0.3, 'Round')), 0.08 + (hem.bare ? 0.35 * g : 0), 0.1), col(round, -0.3, 0.1)])), col(T(C.intersect(T(keep[0][1].offset(-g - 0.05, 'Round')))), -0.5, 1)) : null, room = lip > 0 ? U(dome(g, g), full ? col(T(round.offset(g, 'Round')), -lip - 0.1, lip + 0.6) : U(track(g + 0.02, g), col(T(C.offset(g + 0.05, 'Round')), -0.2, 0.8))) : U(dome(g, g), col(T(round.offset(g, 'Round')), -0.1, 0.6));
      const fans = [], t = swivelTools(s, g, IN, base, 0.4); inner = largest(t.on(U(inner, plug, full || !lip ? col(lay(0, 0)[0][1], -0.06 - lip, lip + 0.25 + g) : col(T(trail.at(-1)[1].offset(-0.3, 'Round')), -0.06 - lip, 0.3), ...(shoulder ? [shoulder] : []), ...(neck ? [neck] : []))), rep0, label);
      if (shoulder) fans.push(T(Manifold.hull([col(T(round.offset(0.3 + g, 'Round')), 0.1, 0.1), col(T(round.offset(g, 'Round')), -0.3 - g, 0.1)])));
      const may = U(...keep.slice(0, -1).map(([a, q]) => col(q, -a - 0.26, 0.27)), col(keep[0][1], 0, 1)), c = s.plug ? V.add(base, V.mul(IN, s.zb)) : base, ways = [];
      if (!full) for (let a = range[0]; a < range[1] + 1; a += 15) if (Math.abs(a) > 1) ways.push(T(room.transform(rotAbout(c, n, a))));
      const dofs = [{ id: child + '.turn', name: 'Turn', p: c, axis: host === 'parent' ? n : IN, min: range[0], max: range[1] }];
      if (tilt && s.plug) { // the sock can rock inside the shoe, round the middle of the ball
        const end = T(and(U(inner, room), T(T(Manifold.sphere(s.zb + rec + 1.6, 48)).translate(c))).simplify(0.03)); for (const [ax, a] of [[[1, 0, 0], tilt], [[1, 0, 0], tilt / 2], [[0, 1, 0], tilt / 2]]) for (const q of [1, -1]) ways.push(T(end.transform(rotAbout(c, ax, q * a))));
        dofs.push({ id: child + '.nod', name: 'Tilt forward and back', p: c, axis: [-1, 0, 0], min: -tilt, max: tilt }, { id: child + '.lean', name: 'Tilt sideways', p: c, axis: [0, 1, 0], min: -tilt / 2, max: tilt / 2 });
      }
      sleeve = largest(minus(sleeve, room, ...crumbs, ...fans, t.socket, ...(ways.length ? [and(U(...ways), may)] : [])), rep0, label);
      if (cfg.peek) console.log(label, { lip, rec, far, neck: s.neck, bare: !!hem.bare, rb: s.rb });
      if (host === 'parent') { parts[parent] = sleeve; parts[child] = inner; } else { parts[parent] = inner; parts[child] = sleeve; }
      node(child, parent, dofs, label); addJoint(id, s.twist ? 'twist' : s.plug ? 'plug' : 'collar', { hem: true, twist: s.twist ? r2(s.grip) : undefined, wall: r1(s.wall), size: s.plug ? `block ${r1(2 * s.neck)} mm, ball ${r1(2 * s.rb)} mm` : `peg ${r1(2 * s.neck)} mm`, reach: s.lc + s.lf, snap: snapOf(s), fits: [fitOf('Peg in its socket', g)] });
    }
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
      const wide = s0.b - s0.a, deep = s2.b - s2.a, pn = pinFor(Math.min(deep, 1.2 * wide)), { free } = pn;
      const thick = clamp(0.36 * wide, cfg.material === 'filament' ? 2.4 : 1.8, 5), cheek = (wide - thick - 2 * g) / 2;
      if (cheek < 0.9) throw new Error(`the limb is only ${r1(wide)} mm wide here, too thin for a hinge`);
      if (!rear) { // a full round knuckle, as on the Character Options figures: cheeks and tongue share one big curve that fills the limb, and each half is cupped to fit the other
        const thick = clamp(0.38 * wide, cfg.material === 'filament' ? 2.4 : 1.8, 6), cheek = (wide - thick - 2 * g) / 2, skin = fil ? 0.8 : 0.55, reach = (d, zs) => { const l = []; for (const q of [-0.5, 0, 0.5]) for (const z of zs) { const e = span(P, V.add(p, V.add(V.mul(A, q * thick), V.mul(Z, z * deep))), F, 40); if (e && e.off < 1.5) l.push(d > 0 ? e.b : -e.a); } return !l.length ? 99 : d > 0 ? l.reduce((a, b) => a + b) / l.length + 0.03 * deep : Math.min(...l); };
        const ef = reach(-1, [-0.06, 0, 0.06]), eb = reach(1, [-0.1, 0, 0.1]), R = (ef + eb - skin - g) / 2, O = V.add(p, V.mul(F, eb - R)), pn = pinFor(Math.min(1.1 * deep, 1.2 * wide));
        if (cheek >= 0.9 && ef < 90 && eb < 90 && R >= pn.free + 1.2) {
          const go = Math.max(10, bend - (already > 14 ? already : 0)), B = 400, X = (cs, w, off = 0) => { const m = ext2(cs, F, Z, O, w); return off ? T(m.translate(V.mul(A, off))) : m; };
          const low = T(below(go / 2, 0).translate([0, -g / 2])), high = T(T(CrossSection.square([2 * B, 2 * B], true)).subtract(T(below(go / 2, 0, true).translate([0, g / 2])))), d0 = circle(R), d1 = circle(R + g);
          const kidShape = U(X(T(low.subtract(d1)), B), X(T(low.add(d0)), thick)), dadShape = minus(X(T(high.add(d0)), B), X(T(CrossSection.square([2 * B, 2 * B], true)), thick + 2 * g)), dadMid = X(T(high.subtract(d1)), thick + 2 * g + 0.02);
          if (cfg.peek) console.log(label, { wide, deep, ef, eb, R, thick, cheek, go });
          let kid = and(P, kidShape), dad = and(P, U(dadShape, dadMid)); kid = largest(kid, rep0, label);
          // whatever else hung on the limb above the cut stays with the upper part
          dad = largest(dad, rep0, label);
          const sgn = inner, wi = span(P, O, A, 40), outE = sgn > 0 ? -wi.a : wi.b, inE = sgn > 0 ? wi.b : -wi.a, dir = V.mul(A, sgn), start = -(outE - Math.max(snaps ? 0.7 : 0.8, cheek * (snaps ? 0.25 : 0.35)));
          const hr = clamp(0.36 * R, pn.r + 0.45, 2.6); let low0 = inE; for (let a = 0; a < 360; a += 45) { const e = exit(P, V.add(O, V.add(V.mul(F, hr * Math.cos(a * RAD)), V.mul(Z, hr * Math.sin(a * RAD)))), dir, 40); if (e) low0 = Math.min(low0, e); }
          const at = Math.max(Math.min(low0 - 0.7, inE - 0.9), thick / 2 + g + 0.6), head = low0 - at > 0.4 && hr < R - 0.8 ? { r: hr, at, skin: P } : null;
          const ax = axle({ pn, dir, o: O, start, near: -(thick / 2 + g), end: inE, label, node: parent, head }); dad = largest(minus(dad, ax.hole), rep0, label); kid = minus(kid, rod(dir, pn.free, -wide, wide, O));
          parts[parent] = dad; parts[child] = kid;
          node(child, parent, [{ id: child + '.bend', name: 'Bend', p: O, axis: V.cross(V.mul(Z, -1), F), min: 0, max: go }], label);
          return addJoint(id, 'hinge', { wall: r1(cheek), size: `knuckle ${r1(2 * R)} mm, tongue ${r1(thick)} mm`, reach: thick, snap: ax.snap, fits: [fitOf('Each side of the tongue', g), ...ax.fits] });
        }
      }
      // sit the pivot a little towards the fold, so the notch there stays small
      const back = Math.max(deep * 0.4, free + ringMin), O = V.add(p, V.mul(F, s2.b - back));
      let R = 0; for (const q of [-0.35, 0, 0.35]) for (const z of [-0.12, 0, 0.12]) { const e = span(P, V.add(O, V.add(V.mul(A, q * wide), V.mul(Z, z * deep))), F, 40); if (e && e.off < 1) R = Math.max(R, -e.a); }
      R = Math.min(R + 0.05, deep * 0.72); if (R < free + ringMin) throw new Error('the limb is too thin for a rod');
      const go = Math.max(10, bend - (already > 14 ? already : 0)), B = 400;
      const lowGap = T(below(go / 2, rear / 2).translate([0, -g / 2])), high = T(below(go / 2, rear / 2, true).translate([0, g / 2])), disc = circle(R), discG = circle(R + g);
      const X = (cs, w) => ext2(cs, F, Z, O, w);
      // the tongue stops short of the skin, so from outside there is one curved seam and the elbow or kneecap stays whole; its slot opens only downwards and into the fold
      let near = R; for (const q of [-0.5, 0, 0.5]) for (let a = -50; a <= 74; a += 6) { const d = V.add(V.mul(F, -Math.cos(a * RAD)), V.mul(Z, -Math.sin(a * RAD))), e = exit(P, V.add(O, V.mul(A, q * (thick + 2 * g))), d, 40); if (e > 0.5 && (a <= 0 || e < R + 0.3)) near = Math.min(near, a > 0 ? e * Math.cos(a * RAD) + 0.25 : e); }
      const rt = Math.max(free + ringMin + 0.1, Math.min(R - 0.95 - g, near - 0.85 - g, 0.8 * R)), tab = z => T(circle(rt + z).add(T(poly([[-rt - z, 0], [rt + z, 0], [rt + z, -B], [-rt - z, -B]])))), fan = [];
      for (let a = -rear - 1; a < go + 1; a += 4) fan.push(T(tab(g).rotate(a))); fan.push(T(tab(g).rotate(go + 1)));
      const kidShape = U(X(T(lowGap.subtract(discG)), B), X(T(T(tab(0)).subtract(T(high.subtract(T(below(go / 2, rear / 2).add(discG)))))), thick));
      const dadCut = U(X(T(high.subtract(disc)), B), X(T(CrossSection.union(fan)), thick + 2 * g));
      let kid = largest(and(P, kidShape), rep0, label), dad = largest(minus(P, dadCut), rep0, label);
      // rod from the hidden side, stopping short of the outer skin
      const sgn = inner, wi = span(P, O, A, 40), outE = sgn > 0 ? -wi.a : wi.b, inE = sgn > 0 ? wi.b : -wi.a, dir = V.mul(A, sgn);
      const start = -(outE - Math.max(snaps ? 0.7 : 0.8, cheek * (snaps ? 0.25 : 0.35))), ax = axle({ pn, dir, o: O, start, near: -(thick / 2 + g), end: inE, label, node: parent });
      dad = minus(dad, ax.hole); kid = minus(kid, rod(dir, free, -wide, wide, O));
      rounds.push({ part: parent, O, axis: A, R, back: V.mul(F, -1), up: Z, wide: wide / 2 });
      parts[parent] = dad; parts[child] = kid;
      node(child, parent, [{ id: child + '.bend', name: rear ? 'Tip' : 'Bend', p: O, axis: V.cross(V.mul(Z, -1), F), min: -rear, max: go }], label);
      addJoint(id, rear ? 'rocker' : 'hinge', { wall: r1(cheek), size: `tongue ${r1(thick)} mm`, reach: thick, snap: ax.snap, fits: [fitOf('Each side of the tongue', g), ...ax.fits] });
    }

    /** A ball on a stem. o is the ball's centre in the host; d points from it to the part that carries the stem. */
    function ballTools(b, d, o, tilt, stemRoom = 2.5) {
      if (snaps) { // the ball itself is slotted, and the mouth of its seat is a little smaller than the ball
        const n = Math.max(fil ? 1.5 : 1.15, 0.46 * b), h = n - 0.707 * SN.slot, least = Math.min(SN.hold, Math.max(0.2, 2 * acc + 0.1)); let i = SN.hold; while (i > least && Math.sqrt(1.35 * i * h / SN.bend) > stemRoom) i -= 0.02;
        const run = Math.min(stemRoom, Math.max(0.6 * b, Math.sqrt(1.35 * i * h / SN.bend))), lip = b - i, zl = Math.sqrt((b + g) ** 2 - lip ** 2), slope = Math.min(Math.tan(tilt * RAD), (lip - n - g) / zl);
        const seat = along(U(T(Manifold.sphere(b + g, 80)), T(T(Manifold.cylinder(40, lip, lip + 40 * slope, 80)).translate([0, 0, zl]))), d, o), knob = T(T(Manifold.sphere(b, 80)).translate(o)), slots = crossCut(SN.slot, -run, b + 1, b + 0.5, V.mul(d, -1), o);
        return { seat, halves: [], ball: knob, stem: len => rod(d, n, 0, len, o), slots, n, b, OR: b + g, lc: zl + 0.6, tilt: Math.floor(Math.atan(slope) / RAD), snap: { hold: r2(i), bend: r3(1.35 * i * h / run ** 2), limit: SN.bend } };
      }
      const ring = cfg.material === 'filament' ? 1.2 : 0.9, n = Math.max(1.05, 0.46 * b), OR = b + g + ring, lc = 0.78 * b, slope = Math.min(Math.tan(tilt * RAD), (0.88 * b - g - n) / lc), far = 40;
      const ball = z => T(Manifold.sphere(b + z, 80)), cone = (r, len) => T(Manifold.cylinder(len, r, r + len * slope, 80));
      const seat = along(U(ball(g), T(Manifold.cylinder(far, OR + 0.06, OR + 0.06, 80)), cone(n + g, far)), d, o);
      const collar = minus(T(T(Manifold.cylinder(lc - 0.02, OR, OR, 80)).translate([0, 0, 0.02])), ball(g), cone(n + g, far));
      return { seat, halves: [1, -1].map(q => along(T(collar.trimByPlane([q, 0, 0], 0.04)), d, o)), ball: T(ball(0).translate(o)), stem: len => rod(d, n, 0, len, o), n, b, OR, lc, tilt: Math.floor(Math.atan(slope) / RAD) };
    }
    const ballSize = room => { const skin = cfg.wall - 0.3, extra = skin + (snaps ? 0 : fil ? 1.2 : 0.9) + g + 0.06, b = Math.min(snaps ? 3.5 : 3.2, room - extra); if (b < 1.9) throw new Error(`a ball needs ${(Math.ceil(20 * (1.9 + extra)) / 10).toFixed(1)} mm of thickness and there is ${(Math.floor(20 * room) / 10).toFixed(1)} mm. Try a swivel here`); return b; };
    const collars = (t, label, node, where) => t.halves.forEach((h, i) => hardware.push({ name: `${label} ring ${i + 1}`, m: h, node, glue: where }));

    /** Neck, waist, wrist and boot: the seam is part of a sphere round the ball, so the parts slide over each other as they tilt. */
    function ballCut({ id, parent, child, p, n, label, seed }) {
      n = V.norm(n); setGap(id, 'ball'); const P = parts[parent], off = V.dot(n, p); if (!inside(P, p)) throw new Error('the dot is outside the sculpt');
      const x = V.norm(V.cross(Math.abs(n[2]) < 0.9 ? [0, 0, 1] : [0, 1, 0], n)), y = V.cross(n, x); let far = 0, room = 99;
      for (let a = 0; a < 24; a++) { const q = V.add(V.mul(x, Math.cos(a * Math.PI / 12)), V.mul(y, Math.sin(a * Math.PI / 12))); const e = exit(P, p, q, 40); far = Math.max(far, e); room = Math.min(room, e); }
      const up = 0.8 * far, o = V.sub(p, V.mul(n, up)), rho = Math.hypot(up, far) + 0.1; if (!inside(P, o)) throw new Error('there is no solid material for the ball seat');
      room = Math.min(room, roomAround(P, o, n, up)); const b = ballSize(room), t = ballTools(b, n, o, far > 7 ? 14 : 22, Math.max(1.5, rho - 1));
      const cap = z => T(T(Manifold.sphere(rho + z, 128)).translate(o));
      let kid = T(P.trimByPlane(n, off)); kid = seed ? nearest(kid, seed) : largest(kid, rep0, label);
      let dad = largest(U(minus(P, kid), and(kid, cap(0))), rep0, label); kid = largest(minus(kid, cap(g)), rep0, label);
      dad = minus(dad, t.seat); kid = U(kid, t.ball, t.stem(rho + g + 2.2)); if (t.slots) kid = minus(kid, t.slots);
      parts[parent] = dad; parts[child] = kid; collars(t, label, parent, `the seat in the ${parent}`);
      node(child, parent, [{ id: child + '.turn', name: 'Turn', p: o, axis: n, min: id === 'neck' || id === 'waist' ? -80 : -180, max: id === 'neck' || id === 'waist' ? 80 : 180 },
        { id: child + '.nod', name: 'Tilt forward and back', p: o, axis: [-1, 0, 0], min: -t.tilt, max: t.tilt }, { id: child + '.lean', name: 'Tilt sideways', p: o, axis: [0, 1, 0], min: -t.tilt, max: t.tilt }], label);
      addJoint(id, 'ball', { wall: r1(room - t.OR), size: `ball ${r1(2 * b)} mm`, snap: t.snap, fits: [fitOf('Ball in its seat', g), fitOf('Between the two parts', g)] });
    }

    /** Shoulder ball: the seat is in the arm, on a stud glued into the chest. */
    function shoulderBall({ id, k, s, S, H, R, P, kid, cut, label }) {
      const b = ballSize(Math.min(R, 6)), t = ballTools(b, H, S, 26, R - 0.5), nm = 'Upper arm ' + word(k), into = 4.5;
      if ((exit(P, S, H, 90) ?? 0) < R + g + into + 1) throw new Error('not enough chest for the stud');
      const trap = snaps && onSeam(S[1]), sw = snaps && swivelSize(5, { ...cfg, gap: g }, { trap, back: 1 }), end = sw && swivelTools(sw, g, H, V.add(S, V.mul(H, R + g)), 0.6);
      let dad = largest(minus(P, ...cut), rep0, label); dad = minus(dad, end ? trap ? end.clam : end.socket : rod(H, t.n + 0.07, 0, R + g + into, S));
      kid = largest(minus(largest(kid, rep0, label), t.seat), rep0, label); if ((R + 0.1) < t.lc + 0.2) throw new Error('the shoulder is too small for a ball');
      parts.Torso = dad; parts[nm] = kid; collars(t, label, nm, `the seat in the ${nm}`);
      hardware.push({ name: `${label} stud`, m: end ? end.on(minus(U(t.ball, t.stem(R + g)), t.slots), true) : U(t.ball, t.stem(R + g + into - 0.2)), node: 'Torso', block: true, ...(end ? { snap: true } : { glue: 'the hole in the chest' }) });
      node(nm, 'Torso', [{ id: 'arm' + k + '.swing', name: 'Swing forward', p: S, axis: [-1, 0, 0], min: -50, max: 170 }, { id: 'arm' + k + '.raise', name: 'Lift sideways', p: S, axis: [0, -s, 0], min: 0, max: t.tilt }], label);
      addJoint(id, 'ball', { size: `ball ${r1(2 * b)} mm`, wall: r1(R - t.OR), snap: t.snap, fits: [fitOf('Ball in its seat', g)] });
    }

    /** The middle of the body that stays clear of both legs through every swing and spread, and while the legs are slid on from the sides. */
    function keepUnswept(P, body, legs, S, { half, R, C, tilt }) {
      const slack = 0.2, pad = g + slack, box = Manifold.cube([2 * (half + 6), 60, 2 * R + 4], true);
      // only what the cut threw away is tested, plus a thin overlap with the body so the two join cleanly
      const core = T(and(body, T(T(Manifold.cube([2 * (half + 10), 80, 2 * R + 12], true)).translate(V.add(C, [0, 0, 1])))).simplify(0.05)), inner = T(T(T(core.translate(V.mul(C, -1))).scale([0.985, 0.98, 0.985])).translate(C));
      let keep = minus(and(P, T(T(box).translate(V.add(C, [0, 0, 1])))), inner).simplify(0.02);
      legs.forEach((leg, i) => {
        const q = i ? -1 : 1, o = S[i], grow = 1 + pad / R, reach = T(T(Manifold.cube([2 * (half + 11), 2 * R + 8, 2 * R + 8], true)).translate(C));
        const raw = T(T(and(leg, reach).simplify(0.1)).translate(V.mul(o, -1))), l = T(U(raw, T(raw.scale(grow)), T(raw.scale(2 - grow))).simplify(0.05));
        const pose = (k, z, dx) => { const a = l.transform(matMul(rotAbout([0, 0, 0], [-1, 0, 0], k), rotAbout([0, 0, 0], [0, -q, 0], z))), b = a.translate([o[0] + dx, o[1], o[2]]); a.delete(); return b; };
        const cut = m => { if (!keep.isEmpty()) { const was = keep; keep = Manifold.difference([was, m]); keep.isEmpty(); was.delete(); } m.delete(); }; // each step is let go at once, or a big sculpt fills the memory
        cut(pose(0, 0, 0)); cut(pose(0, 0, q * pad));
        for (let x = 1; x <= 2 * half + 8; x += 1) cut(pose(0, 0, q * x));
        for (const k of [cfg.kick + 2, ...Array.from({ length: Math.floor((cfg.kick + 30) / 5) + 1 }, (_, i) => 5 * i - 30)]) for (const z of [0, tilt / 2, tilt]) cut(pose(k, z, -q * pad));
      });
      T(keep); return keep.isEmpty() ? [] : keep.decompose().map(T).filter(m => m.volume() > 2);
    }

    /** Head and neck in one piece, dropped into the collar. The seam runs down inside the collar and under the hair, so no line shows on the skin or the shirt. */
    function tuckedNeck() {
      setGap('neck', 'collar'); const P = parts.Torso, H = cfg.tall || solid.boundingBox().max[2], C0 = findCollar(solid, G.neck[0], H, G.neck[2]) || { x: G.neck[0], y: G.neck[1], z: G.neck[2] };
      say?.('Following the collar round the neck'); const path = collarPath(solid, C0, H); if (!path) throw new Error('no gap between a neck and a collar was found. Use a captive swivel, or drag the neck dot to the middle of the bare neck');
      const { C, dirs, z, r, rs, far, split } = path, trap = shell && Math.abs(C.y - seam) < 2.2, py = trap ? seam : C.y, bare = Math.max(...r.filter((q, i) => z[i] > C.z), 0), n = dirs.length, lowZ = [...z].sort((a, b) => a - b), core = Math.min(3.9, 0.86 * Math.min(...r)), flat = Math.min(lowZ[n >> 1], C.z - 0.018 * H);
      // the space above that line, as one closed shape
      const above = (() => { const v = [], t = [], put = (x, y, q) => { v.push(x, y, q); return v.length / 3 - 1; }, rows = [];
        const c0 = put(C.x, C.y, flat); rows.push(dirs.map(d => put(C.x + d[0] * core, C.y + d[1] * core, flat))); rows.push(dirs.map((d, i) => put(C.x + d[0] * r[i], C.y + d[1] * r[i], z[i])));
        rs.forEach((f, k) => rows.push(dirs.map((d, i) => { const q = r[i] + 0.04 + f * f * (far - r[i]); return put(C.x + d[0] * q, C.y + d[1] * q, Math.max(split[i][k], z[i] + 0.05)); })));
        rows.push(dirs.map(d => put(C.x + d[0] * (far + 1), C.y + d[1] * (far + 1), 2 * H))); const c1 = put(C.x, C.y, 2 * H);
        for (let i = 0; i < n; i++) { const j = (i + 1) % n; t.push(c0, rows[0][j], rows[0][i]); for (let k = 0; k + 1 < rows.length; k++) t.push(rows[k][i], rows[k][j], rows[k + 1][j], rows[k][i], rows[k + 1][j], rows[k + 1][i]); t.push(c1, rows.at(-1)[i], rows.at(-1)[j]); }
        let m = T(new Manifold(new Mesh({ numProp: 3, vertProperties: new Float32Array(v), triVerts: new Uint32Array(t) }))); if (m.volume() < 0) { for (let i = 0; i < t.length; i += 3) [t[i], t[i + 1]] = [t[i + 1], t[i]]; m = T(new Manifold(new Mesh({ numProp: 3, vertProperties: new Float32Array(v), triVerts: new Uint32Array(t) }))); } return m; })();
      const bits = and(P, above).decompose().map(T), top = nearest(and(P, above), [C.x, C.y, C.z + 0.08 * H]), box = m => JSON.stringify(m.boundingBox()), stray = bits.filter(m => m.volume() > 0.3 && box(m) !== box(top));
      let kid = top, dad = minus(P, above); if (stray.length) dad = U(dad, ...stray); dad = largest(dad, rep0, 'Neck');
      if (kid.volume() < 0.01 * P.volume()) throw new Error('the head could not be lifted out of the collar');
      // the neck is parted at its slimmest, and everything below that stays with the chest. A round column carries the neck on down, so nothing but the neck turns
      const mid = path.slim.slice().sort((a, b) => a - b)[n >> 1], zc = clamp(mid, C.z - 0.025 * H, C.z + 0.02 * H), pr = Math.min(0.94 * Math.min(...r), 4.8), zb = Math.min(flat, zc - 0.8), tube = (q, a, b) => T(T(Manifold.cylinder(b - a, q, q, 96)).translate([C.x, py, a])), own = T(kid.trimByPlane([0, 0, -1], -zc));
      dad = largest(minus(U(dad, own), tube(pr + g, zb - g, zc + 3)), rep0, 'Neck'); kid = largest(U(and(T(kid.trimByPlane([0, 0, 1], zc + 0.1)), T(T(Manifold.revolve(poly([[0, 0], [pr + 0.3, 0], [pr + 0.95, 0.8], [90, 0.85], [90, 2 * H], [0, 2 * H]]), 96)).translate([C.x, py, zc]))), tube(pr, zb, zc), tube(pr * 0.85, zb, zc + 0.6)), rep0, 'Neck');
      { const ring = minus(tube(pr + 9, zc, zc + 2.4), tube(pr + 0.95, zc - 1, zc + 3)); kid = largest(minus(kid, T(ring.trimByPlane([0, 1, 0], C.y - 1))), rep0, 'Neck'); } // thin slivers of collar edge beside the neck
      // give both room to turn: hair that rests on the collar is lifted clear of it, then the hidden part of the neck gets its space inside the shirt
      say?.('Making room for the neck to turn'); const range = 60, near = T(T(Manifold.cylinder(0.3 * H, far, far, 64)).translate([C.x, C.y, C.z - 0.15 * H])), about = a => rotAbout([C.x, py, 0], [0, 0, 1], a);
      const grown = (m, dz) => { const q = T(m.simplify(0.05)), s = 1 + (g + 0.04) / 5, w = T(T(T(q.translate([-C.x, -py, 0])).scale([s, s, 1])).translate([C.x, py, 0])); return U(q, w, T(q.translate([0, 0, dz])), T(w.translate([0, 0, dz]))); };
      const spin = m => { const l = [], by = m.numTri() > 60000 ? 5 : 2.5; for (let a = -range; a <= range + 0.01; a += by) l.push(m.transform(about(a))); const u = U(...l); l.forEach(x => x.delete()); return u; };
      const inner = Math.max(...r), throat = T(T(Manifold.cylinder(2 * H, inner + 0.3, inner + 0.3, 96)).translate([C.x, C.y, 0])); // the neck itself and the jaw are never trimmed
      const collarTop = T(T(and(dad, near).trimByPlane([0, 0, 1], Math.min(...split.flat()) - 1.5)).simplify(0.03)); kid = largest(minus(kid, T(minus(spin(grown(collarTop, g)), T(throat.trimByPlane([0, 0, -1], -(C.z + 0.02 * H)))).trimByPlane([0, 1, 0], C.y - 1))), rep0, 'Neck'); kid = largest(minus(kid, grown(collarTop, g)), rep0, 'Neck');
      // higher up only the slim part of the neck counts, so the points of the collar are left as they are
      const slim = bare || Math.min(...r), stem = T(T(Manifold.cylinder(2 * H, slim + 0.1, slim + 0.1, 96)).translate([C.x, C.y, 0])), lower = U(T(and(kid, throat).trimByPlane([0, 0, -1], -(C.z + 0.02 * H))), T(and(kid, stem).trimByPlane([0, 0, -1], -(C.z + 0.05 * H))), T(and(kid, T(T(Manifold.cylinder(2 * H, inner + 2, inner + 2, 96)).translate([C.x, C.y, 0]))).trimByPlane([0, 0, -1], -(C.z + 0.04 * H)))); { const fat = grown(lower, -g), h = 0.7 * g, around = [[g, 0, 0], [-g, 0, 0], [0, g, 0], [0, -g, 0], [0, 0, -g], [h, h, 0], [-h, h, 0], [h, -h, 0], [-h, -h, 0], [h, 0, -h], [-h, 0, -h], [0, h, -h], [0, -h, -h]].map(v => T(lower.translate(v))); dad = largest(T(minus(dad, spin(fat), ...around).simplify(0.006)), rep0, 'Neck'); }
      // the peg comes down from the neck and is caught inside the torso
      const at = [C.x, py, zb], DOWN = [0, 0, -1], s0 = V.add(at, [0, 0, -g - 0.25]), deep = exit(dad, s0, DOWN, 60) ?? 0, held = roomAround(kid, V.add(at, [0, 0, 0.15]), UP, 2), room = inside(dad, s0) ? roomAround(dad, s0, DOWN, 3.8) : 0;
      // the shoulder sockets can sit close by, so the peg is made to fit between them
      // between two torso halves the neck ends in a stem and a ball that sit in a keyhole, as on the hand-made head
      if (trap && snaps) { const rb = Math.min(fil ? 2.1 : 1.8, room - g - 0.7), sn = 0.66 * rb, lip = 1.4, c = g + lip + Math.sqrt(Math.max((rb + g) ** 2 - (sn + g) ** 2, 0)); if (rb > 1.3 && deep > c + rb + 1) {
        const ball = q => T(T(Manifold.sphere(q, 64)).translate([C.x, py, zb - c])), key = U(ball(rb + g), rod(DOWN, sn + g, -0.5, c, at)), stem2 = U(ball(rb), rod(DOWN, sn, -1, c, at)), dad2 = minus(dad, key), kid2 = U(kid, stem2); let hit = 0;
        const fr = T(T(dad2.trimByPlane(FRONT, -seam)).simplify(0.03)), ba = T(T(dad2.trimByPlane([0, 1, 0], seam)).simplify(0.03)); for (let q = 0.5; q <= 12; q += 0.75) hit = Math.max(hit, and(T(fr.translate([0, -q, 0])), kid2).volume(), and(T(kid2.translate([0, -q, 0])), ba).volume());
        if (hit < 0.6) { parts.Torso = dad2; parts.Head = kid2; addJoint('neck', 'tucked', { caught: true, wall: r1(room - rb - g), size: `neck ${r1(2 * pr)} mm, ball ${r1(2 * rb)} mm`, reach: pr, fits: [fitOf('Ball in the torso', g), fitOf('Neck in the collar', g)] }); node('Head', 'Torso', [{ id: 'Head.turn', name: 'Turn', p: at, axis: UP, min: -range, max: range }], 'Neck'); return; } if (globalThis.DBG) console.log('neck hit', hit); } else if (globalThis.DBG) console.log('neck room', room, deep); }
      const grip = trap && !snaps; // a snap peg is pushed in from above, so the head can go on last and come off again
      const least = cfg.material === 'filament' ? 0.8 : 0.6, ring = cfg.material === 'filament' ? 1.2 : 0.9, z0 = swivelSize(Math.min(room, 7), { ...cfg, gap: g, neck: snaps ? undefined : clamp(room - ring - g - least - 0.02, 1.25, Math.min(2.3, held - 0.5)) }, { back: 2.5, backRoom: held }), s = { ...z0, ok: z0.snap ? z0.ok : room - z0.bore >= least, z0: z0.z0 + g, depth: z0.depth + g };
      if (s.ok && deep > s.depth + 1 && held > s.neck + 0.4) { const t = swivelTools(s, g, DOWN, at, 1.8); dad = minus(dad, grip ? t.clam : t.socket); kid = t.on(kid); if (!grip) t.halves.forEach((h, i) => hardware.push({ name: `Neck ring ${i + 1}`, m: h, node: 'Torso', glue: 'the socket in the Torso' })); addJoint('neck', 'tucked', { wall: r1(room - s.bore), size: `peg ${r1(2 * s.neck)} mm`, reach: s.lc + s.lf, snap: snapOf(s), fits: [fitOf('Peg in the torso', g), fitOf('Neck in the collar', g)] }); }
      else { const rise = exit(kid, V.add(at, [0, 0, 0.15]), UP, 60) ?? 0, L = Math.min(5, rise - 0.8, deep - 0.8), wall = Math.min(room, held); if (wall < snug + 0.7 || L < 1.5) throw new Error('the neck is too thin for a joint'); kid = minus(kid, rod(UP, snug, -1, L, at)); dad = minus(dad, rod(UP, free, -L - 1, 2, at)); rods.push({ joint: 'Neck', mm: r1(2 * L - 0.4), glue: 'into the Head only' }); hardware.push({ name: 'Neck rod', m: rod(UP, cfg.rod / 2, -L + 0.2, L - 0.2, at), node: 'Head', metal: true }); addJoint('neck', 'tucked', { wall: r1(wall - snug), size: `rod ${cfg.rod} mm`, reach: L, fits: [fitOf('Rod, turning side', free - cfg.rod / 2), fitOf('Rod, glued side', snug - cfg.rod / 2, true)], swapped: 'There is not enough room for a captive peg, so a metal rod was used.' }); }
      parts.Torso = dad; parts.Head = kid; node('Head', 'Torso', [{ id: 'Head.turn', name: 'Turn', p: at, axis: UP, min: -range, max: range }], 'Neck');
    }

    const axles = {}, rounds = []; // the round faces that show when a joint moves
    /** An animal's leg: a round disc at the top turns against the side of the body, on a peg that points at the midline. */
    function legSwing({ id, k, trunk, child, next, foot, label, dof, back, fwd }) {
      const s = side(k), P = parts[trunk], o = G[id], other = G[id.slice(0, -1) + (k === 'L' ? 'R' : 'L')], OUT = [s, 0, 0], IN = [-s, 0, 0], mid = other ? (o[0] + other[0]) / 2 : 0;
      if (!inside(P, o)) throw new Error('the dot is outside the sculpt');
      const near = V.add(next, [0.031, 0.043, 0.027]), wx = span(P, near, OUT), wy = span(P, near, FRONT); if (!wx || !wy || wx.off > 2) throw new Error('the dot below this one is outside the leg');
      const halfX = (wx.b - wx.a) / 2, halfY = (wy.b - wy.a) / 2, up = exit(P, o, UP, 60), drop = o[2] - next[2];
      let R = four ? Math.min(0.95 * drop + 0.35 * halfY, up - 0.8) : Math.max(up, exit(P, o, FRONT, 60), exit(P, o, [0, 1, 0], 60)) + 0.2; R = clamp(R, Math.max(1.1 * halfY, 3), Math.max(1.6 * halfY + 2, 1.05 * drop));
      const out = exit(P, o, OUT, 60), cx = Math.max(Math.abs(o[0] - mid) - 0.9 * halfX, 1.2), X0 = Math.min(cx, Math.abs(o[0] - mid) + out - 3), plane = [mid + s * X0, o[1], o[2]]; if (out + Math.abs(o[0] - mid) - X0 < 2.6) throw new Error('the leg is too thin here for a peg');
      const side3 = cs => ext2(cs, FRONT, UP, [plane[0] + s * 100, o[1], o[2]], 200), dy = -(next[1] - o[1]), dz = next[2] - o[2];
      const limb = z => { const a = [], b = 1.3 * halfY + z; for (let i = 0; i < 40; i++) { const t = i * Math.PI / 20; a.push([dy + b * Math.cos(t), dz + b * Math.sin(t)], [0.9 * (R + z) * Math.cos(t), 0.9 * (R + z) * Math.sin(t)]); } return T(CrossSection.hull(a)); };
      const lower = nearest(T(P.trimByPlane([0, 0, -1], -next[2])), V.lerp(next, foot, 0.5));
      let kid = largest(U(and(P, side3(T(CrossSection.union([circle(R), limb(0)])))), lower), rep0, label);
      // anything the leg's cut leaves hanging loose belongs to the leg
      { const bits = minus(P, kid).decompose().map(T).filter(m => m.volume() > 0.5).sort((a, b) => b.volume() - a.volume()).slice(1); if (bits.length) kid = largest(U(kid, ...bits), rep0, label); }
      // the body gives way to the disc, and to the rest of the leg through its whole swing
      const e = 1 + (g + 0.12) / Math.max(R, 6), raw = T(T(minus(and(kid, T(T(Manifold.cube([400, 400, 400], true)).translate([o[0], o[1], foot[2] + 200]))), side3(circle(Math.max(R - 0.6, 1)))).simplify(0.12)).translate(V.mul(o, -1)));
      const fat = T(T(U(raw, T(raw.scale([1, e, e])), T(raw.scale([1, 2 - e, 2 - e])))).translate(o)); const away = [T(side3(circle(R + g)).translate(V.mul(IN, g))), T(fat.translate(V.mul(IN, g))), T(fat.translate(V.mul(OUT, g)))];
      const arc = (back + fwd + 2) / Math.ceil((back + fwd + 2) / 4); for (let a = -back - 1; a <= fwd + 1.01; a += arc) { const w = fat.transform(rotAbout(o, [-1, 0, 0], a)); away.push(w.translate(V.mul(IN, g))); w.delete(); }
      // one at a time, letting each step go: joining all these near-copies first can use up the memory
      let left = Manifold.difference([P, kid]); for (const m of away) { const was = left; left = Manifold.difference([was, m]); left.numTri(); was.delete(); }
      let dad = largest(T(left), rep0, label);
      const seat = V.add(plane, V.mul(IN, g + 0.05)), deep = Math.min(exit(dad, seat, IN, 60), X0 - (other ? 0.5 : 0)), skin = exit(kid, V.add(plane, V.mul(OUT, 0.1)), OUT, 60);
      const room = roomAround(dad, seat, IN, Math.min(deep, 4)), z0 = swivelSize(Math.min(5, room, 0.8 * R), { ...cfg, gap: g }, { back: skin - 1.2, backRoom: 0.8 * R }), z = { ...z0, z0: z0.z0 + g, depth: z0.depth + g };
      if (z.ok && deep > z.depth + 0.5) {
        const t = swivelTools(z, g, IN, plane, Math.min(1.8, skin - 1)); dad = minus(dad, t.socket); kid = t.on(kid);
        t.halves.forEach((h, i) => hardware.push({ name: `${label} ring ${i + 1}`, m: h, node: trunk, glue: `the socket in the ${trunk}` }));
        addJoint(id, 'swing', { wall: r1(room - z.bore), size: `disc ${r1(2 * R)} mm, peg ${r1(2 * z.neck)} mm`, reach: z.lc + z.lf, snap: snapOf(z), fits: [fitOf('Peg in the body', g)] });
      } else {
        const a = Math.min(4.5, deep - 0.6), b = Math.min(4.5, skin - 0.9); if (b < 1.2) throw new Error('the leg is too thin here for a peg or a rod');
        if (a < 2.5) { // too narrow for a rod each side: one rod goes right through and carries both legs
          const key = id.slice(0, -1), mate = axles[key]; if (!other || Math.hypot(o[1] - other[1], o[2] - other[2]) > 0.4) throw new Error('the body is too narrow here, and the two legs are not level enough to share one rod');
          if (roomAround(dad, seat, IN, Math.max(deep, 0.6)) < free + 0.7) throw new Error('the body is too small here for a rod');
          dad = minus(dad, rod(IN, free, -1, 2 * X0 + 1, plane)); kid = minus(kid, rod(IN, snug, -b, 1, plane)); axles[key] = { b, X0 };
          if (mate) { const end = X0 + mate.X0 + mate.b - 0.2, mm = r1(end + b - 0.2); rods.push({ joint: `${KINDS[key].name}s`, mm, glue: 'into one leg only, and push the other leg on tight' }); hardware.push({ name: `${KINDS[key].name} axle rod`, m: rod(IN, cfg.rod / 2, -b + 0.2, end, plane), node: trunk, metal: true }); }
          addJoint(id, 'swing', { wall: r1(room - free), size: `disc ${r1(2 * R)} mm, rod ${cfg.rod} mm`, reach: 2 * X0, fits: [fitOf('Rod, in the body', free - cfg.rod / 2), fitOf('Rod, in the leg', snug - cfg.rod / 2, true)], swapped: 'The body is too narrow here for a peg each side, so one metal rod goes right through and carries both legs.' });
        } else {
        if (a < 1.5) throw new Error('the body is too narrow here for a peg or a rod');
        dad = minus(dad, rod(IN, free, -1, a, plane)); kid = minus(kid, rod(IN, snug, -b, 1, plane)); rods.push({ joint: label, mm: r1(a + b - 0.4), glue: 'into the leg only' });
        hardware.push({ name: `${label} rod`, m: rod(IN, cfg.rod / 2, -b + 0.2, a - 0.2, plane), node: child, metal: true });
        addJoint(id, 'swing', { wall: r1(room - free), size: `disc ${r1(2 * R)} mm, rod ${cfg.rod} mm`, reach: a, fits: [fitOf('Rod, turning side', free - cfg.rod / 2), fitOf('Rod, glued side', snug - cfg.rod / 2, true)], swapped: 'The body is too narrow here for a captive peg, so a metal rod was used.' });
      } }
      parts[trunk] = dad; parts[child] = kid; node(child, trunk, [{ id: dof, name: 'Swing forward', p: o, axis: [-1, 0, 0], min: -back, max: fwd }], label);
    }

    /** T-joint: a flat link hinges on a rod inside the thigh, and its peg swivels in the crotch, held by a split collar. */
    function pinnedHip({ k, q, nm, label, leg, o, L, half, sw, eye, spread, pockets, C, pn }) {
      const IN = [-q, 0, 0], thick = cfg.material === 'filament' ? 2.8 : 2.4, hw = sw.neck, seat = V.add(C, [q * half, 0, 0]), t = swivelTools(sw, g, IN, seat, snaps ? L - 0.3 : -g), X = (cs, w) => ext2(cs, IN, UP, o, w), nl = `Hip link ${word(k)}`;
      let link = snaps ? t.on(X(circle(eye), thick), true) : U(X(circle(eye), thick), X(poly([[0, -hw], [L + g + 0.08, -hw], [L + g + 0.08, hw], [0, hw]]), thick), t.peg);
      const fan = [circle(eye + g)], bar = [[0, -hw - g], [L + 6, -hw - g], [L + 6, hw + g], [0, hw + g]]; for (let a = -3; a <= spread + 3; a += 3) fan.push(T(poly(bar).rotate(a)));
      fan.push(poly([[0, -eye - g], [L + 6, -eye - g], [L + 6, eye + g], [0, eye + g]])); // the way in for the flat end of the link
      let kid = largest(minus(leg, X(T(CrossSection.union(fan)), thick + 2 * g), ...(snaps ? [0, spread / 2, spread].map(a => T(rod(IN, hw + g + 0.05, 0, L + 6, o).transform(rotAbout(o, [0, -q, 0], -a)))) : [])), rep0, label);
      const fr = exit(leg, o, FRONT, 40), bk = exit(leg, o, [0, 1, 0], 40), st = -(fr - 1.1), ax = axle({ pn, dir: [0, 1, 0], o, start: st, near: -(thick / 2 + g), end: bk, label, node: nm }); kid = minus(kid, ax.hole); link = minus(link, rod([0, 1, 0], pn.free, -12, 12, o));
      parts[nl] = link; parts[nm] = kid; pockets.push(t.socket);
      node(nl, trunk, [{ id: nm + '.kick', name: 'Swing forward', p: o, axis: [-1, 0, 0], min: -28, max: cfg.kick }], label);
      node(nm, nl, [{ id: nm + '.spread', name: 'Spread sideways', p: o, axis: [0, -q, 0], min: 0, max: spread }], label);
      t.halves.forEach((h, i) => hardware.push({ name: `${label} ring ${i + 1}`, m: h, node: trunk, glue: `the hole through the crotch, on the ${word(k)}` }));
      addJoint('hip' + k, 'tdisc', { size: `disc ${r1(2 * eye)} mm, peg ${r1(2 * sw.neck)} mm`, wall: r1(Math.min(fr, bk) - eye - g), reach: sw.lc + sw.lf, snap: snapOf(sw), fits: [fitOf('Peg in the body', g), fitOf('Each side of the disc', g), ...ax.fits] });
    }

    /** Ball hips, with a ball at the centre of each thigh top: on one bar through the crotch, or on a separate stud for each leg. */
    function barbellHips() {
      const kindH = typeOf('hipL'), studs = kindH === 'ball', pinned = kindH === 'tdisc'; setGap('hipL', kindH); let half = 2.2; const P = parts[trunk], a = G.hipL, b0 = G.hipR, C = V.lerp(a, b0, 0.5), sx = Math.abs(a[0] - b0[0]) / 2, spread = cfg.spread;
      if (!inside(P, C)) throw new Error('the hip dots are outside the body');
      let front = 0; for (const x of [a[0], b0[0], C[0]]) for (const d of [FRONT, [0, 1, 0]]) front = Math.max(front, exit(P, [x, C[1], C[2]], d, 40));
      const top = trunk === 'Pelvis' ? parts[trunk].boundingBox().max[2] - C[2] - 1.6 : 99, R = Math.min(front / Math.cos(cfg.kick / 2 * RAD) + 0.1, 14, top);
      const S = [1, -1].map(q => [C[0] + q * sx, C[1], C[2]]), room = Math.min(...S.flatMap(o => [FRONT, [0, 1, 0]].map(d => exit(P, o, d, 40)))), b = pinned ? 3 : ballSize(Math.min(room, R));
      const T0 = S.map((o, i) => ballTools(b, [i ? 1 : -1, 0, 0], o, spread, 2.4)), pn = pinFor(2 * room);
      // separate studs get a wider crotch, so each one has a deep pocket to be glued into
      if (studs && !snaps) half = Math.min(3.6, sx - T0[0].lc - 0.4);
      const eye = Math.min(pn.free + (snaps ? 1.6 : 1.5), 3), sw0 = swivelSize(5, { ...cfg, gap: g }, { back: clamp(sx - 4.4 - (pinned ? eye - 0.5 : 2), 0.6, 3) }), sw = { ...sw0, z0: sw0.z0 + g, depth: sw0.depth + g }; if (pinned || studs && snaps) half = sw.z0 + sw.lc + g + sw.lf + 0.12;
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
        if (!inside(leg, S[i])) throw new Error('the leg is too thin at the hip'); rounds.push({ part: nm, O: S[i], R }, { part: trunk, O: S[i], R: R + g, hollow: true });
        if (pinned) { pinnedHip({ k, q, nm, label, leg, o: S[i], L, half, sw, eye, spread, pockets, C, pn }); return; }
        parts[nm] = largest(minus(leg, t.seat), rep0, label); if (studs) {
          const mouth = V.add(C, [q * half, 0, 0]), end = snaps && swivelTools(sw, g, [-q, 0, 0], mouth, 0.6);
          hardware.push({ name: `${label} stud`, m: end ? end.on(minus(U(t.ball, t.stem(sx - half)), t.slots), true) : U(t.ball, t.stem(sx - half + 0.5), rod([-q, 0, 0], b, 0.15, deep - 0.05, mouth)), node: trunk, block: true, ...(end ? { snap: true } : { glue: `the pocket on the ${word(k)} of the crotch` }) });
          pockets.push(end ? end.socket : rod([-q, 0, 0], b + 0.08, -1, deep, mouth));
        } else bar.push(t.ball, t.stem(sx - half + 0.5));
        collars(t, label, nm, `the seat in the ${nm}`);
        node(nm, trunk, [{ id: nm + '.kick', name: 'Swing forward', p: S[i], axis: [-1, 0, 0], min: -28, max: cfg.kick }, { id: nm + '.spread', name: 'Spread sideways', p: S[i], axis: [0, -q, 0], min: 0, max: t.tilt }], label);
        addJoint('hip' + k, studs ? 'ball' : 'barbell', { size: `ball ${r1(2 * b)} mm`, wall: r1(room - t.OR), snap: t.snap, fits: [fitOf('Ball in its seat', g), fitOf('Between leg and body', g)] });
      });
      parts[trunk] = minus(body, ...(studs || pinned ? pockets : [rod([1, 0, 0], b + 0.08, -half - 1, half + 1, C)]));
      if (!studs && !pinned) hardware.push({ name: 'Hip barbell', m: snaps ? minus(U(...bar), ...T0.map(t => t.slots)) : U(...bar), node: trunk, block: true, ...(snaps ? { snap: true } : { glue: 'the hole through the crotch' }) });
    }

    // ---- shoulders
    for (const k of cfg.sides || ['L', 'R']) if (uses('shoulder' + k)) attempt(`Shoulder ${word(k)}`, () => {
      const id = 'shoulder' + k, want = typeOf(id); setGap(id, want); if (want === 'swing') return legSwing({ id, k, trunk: 'Torso', child: 'Upper arm ' + word(k), next: G['elbow' + k], foot: G['wrist' + k], label: `Shoulder ${word(k)}`, dof: 'arm' + k + '.swing', back: four ? 35 : 30, fwd: four ? 45 : 70 });
      const s = side(k), S = G['shoulder' + k], E = G['elbow' + k], W = G['wrist' + k], label = `Shoulder ${word(k)}`, P = parts.Torso, H = [-s, 0, 0];
      if (!inside(P, S)) throw new Error('the dot is outside the sculpt');
      const arm = V.norm(V.sub(E, S)), flat = Math.abs(arm[0]) > 0.75;
      // radius of the shoulder ball: enough to cover the skin above, in front and behind
      const reach = [exit(P, S, UP, 30), exit(P, S, FRONT, 30), exit(P, S, [0, 1, 0], 30)].map(x => x ?? 5);
      const need = Math.max(...reach.slice(1), Math.min(reach[0], 1.4 * Math.max(reach[1], reach[2])));
      const inward = exit(P, S, H, 90) ?? 0, trap = onSeam(S[1]), sw = swivelSize(5, { ...cfg, gap: g }, { trap, back: 1.8 });
      const universal = want !== 'collar';
      let R = clamp(need + 0.2, 3.6, 9);
      const roomIn = Math.min(inward, Math.abs(S[0] - G.neck[0]) - 0.3);
      if (universal) R = Math.min(R, roomIn - sw.depth - 0.2);
      // a head that drops into a collar has its peg between the two shoulder sockets, so leave it a little more room
      if (universal && typeOf('neck') === 'tucked') R = Math.max(R - 0.6, Math.min(R, Math.abs(S[0] - G.neck[0]) - g - sw.depth - 3.4));
      if (universal && R < 3.6) throw new Error('not enough chest beside this shoulder for a two-way joint. Try the simple swivel');
      const plane = universal ? S : V.add(S, V.mul(H, Math.min(0.35 * R, 2)));
      // the arm's own space: outside the shoulder, and below it out to the arm's inner side, so no sliver of arm stays on the body
      const hang = Math.abs(arm[0]) < 0.7 && arm[2] < 0, tilt = hang ? Math.max(0, s * arm[0]) / -arm[2] : 0;
      const half = universal && hang ? Math.min(clamp(exit(P, V.lerp(S, E, 0.6), H, 30), 2.5, exit(P, V.lerp(S, E, 0.6), [s, 0, 0], 30) * 1.25) + 0.15, R * 0.98) : 0, big = 300;
      // how far the arm reaches in past the shoulder centre at a given drop: nothing beside the ball, all of it below the armpit
      // the arm's own line: along the upper arm, then along the forearm, which often bends back towards the leg; a hand is wider than the arm
      const dE = S[2] - E[2], dW = S[2] - W[2], bent = hang && dE > 1.6 * R && dW > dE + 1, along2 = bent ? Math.min((s * (W[0] - S[0]) - tilt * dE) / (dW - dE), tilt) : tilt;
      const axis = z => z <= dE || !bent ? tilt * z : tilt * dE + along2 * (z - dE), spare = z => bent ? 1.8 * clamp((z - dE) / (dW - dE), 0, 1) : 0;
      const inset = z => half * clamp((z / R - 0.6) / 0.9, 0, 1) + spare(z) - axis(z), drops = [0, 0.6, 0.8, 1, 1.25, 1.5].map(q => q * R).concat(bent ? [dE, dW] : []).sort((a, b) => a - b);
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
        if (half) try { // under the arm, whatever was part of the shirt is taken off in one smooth taper, from the round shoulder down to where the sleeve is free
          const ax = V.norm(V.sub(E, S)), L = V.len(V.sub(E, S)), sx = [s, 0, 0], u = V.norm(V.sub(sx, V.mul(ax, V.dot(sx, ax)))), v = V.cross(ax, u), at = V.add(S, V.mul(ax, 0.8 * L)), A = [[...u, -V.dot(u, at)], [...v, -V.dot(v, at)], [...ax, -V.dot(ax, at)]], back = [0, 1, 2, 3].flatMap(c => [A[0][c], A[1][c], A[2][c], c === 3 ? 1 : 0]);
          const q = T(T(kid.transform(back)).slice(0)).decompose().map(T).sort((a, b) => b.area() - a.area())[0], Q = T(CrossSection.hull([T(q.offset(0.12, 'Round'))])), b = Q.bounds(), put = (cs, z, h) => T(T(Manifold.extrude(cs, h)).transform(frame(u, v, ax, V.add(at, V.mul(ax, z))))), wide = Math.max(R, b.max[1], -b.min[1]) + 4;
          if (-b.min[0] < 1.3 * R && b.max[0] - b.min[0] < 3 * R) {
            const wall = put(T(CrossSection.square([30, 2 * wide]).translate([0.35 * R, -wide])), -0.8 * L - 2 * R, 0.8 * L + 2 * R), smooth = T(Manifold.hull([put(T(Q.translate([0.2 * R, 0])), -0.8 * L, 0.1), put(Q, -0.05, 0.1), wall])), lower = put(T(CrossSection.square([120, 120], true)), 0, 200), was = kid.volume();
            kid = nearest(and(kid, U(smooth, lower)), V.lerp(S, E, 0.6)); if (cfg.peek) console.log(label, 'taper took', r1(was - kid.volume()), b);
          }
        } catch (e) { if (cfg.peek) console.log('no taper', e.message); }
        const fade = (p, r) => clamp((V.len(V.sub(p, S)) - r) / 0.8, 0, 1), down = p => S[2] - p[2], along3 = p => V.dot(V.sub(p, S), V.norm(V.sub(E, S))) / V.len(V.sub(E, S)), side2 = p => s * (p[0] - S[0]) - axis(down(p));
        if (half) kid = melt(kid, p => down(p) < 0.3 * R || along3(p) > 0.95 ? 0 : clamp((1.2 - side2(p)) / 1.5, 0, 1) * clamp((0.95 - along3(p)) / 0.1, 0, 1), 2.2);
        kid = U(kid, lump); rounds.push({ part: 'Upper arm ' + word(k), O: S, R }, { part: 'Torso', O: S, R: R + g, hollow: true }); cut.push(ball(g)); if (half && !slit) cut.push(nearest(claim(P, g), V.lerp(S, E, 0.6)));
        if (half) cut.push(turned(g, 0.85 * V.len(V.sub(E, S))));
        if (want === 'ball') { shoulderBall({ id, k, s, S, H, R, P, kid, cut, label }); return; }
        // the arm's round top is slotted, and a thick disc fills the slot: big flat faces hold a pose, and the gap never shows
        const fr = exit(P, S, FRONT, 30) ?? R, bk = exit(P, S, [0, 1, 0], 30) ?? R, pn = pinFor(2 * R), thick = clamp(0.3 * 2 * R, fil ? 2.8 : 2.4, 3.2), V2 = UP;
        const lean = Math.acos(clamp(-arm[2], -1, 1)) / RAD, drop = lean > 12 ? Math.round(Math.min(lean, 85)) : 0, lift = Math.round(Math.max(cfg.raise - (lean > 45 ? lean : 0), 15));
        const seat = V.add(S, V.mul(H, R + g)), X = (cs, w) => ext2(cs, H, V2, S, w), t = swivelTools(sw, g, H, seat, g + 0.4), dir = q => V.add(V.mul(H, Math.cos(q * RAD)), V.mul(UP, Math.sin(q * RAD)));
        // the disc is a slice of the shoulder itself, so at rest its edge carries the sculpt's own surface and only two fine lines show
        const slice = largest(and(and(kid, ball(-0.03)), X(circle(R + 1), thick)), rep0, label); let link = t.on(slice, true);
        // the slot: right through the round top, and closed lower down where the sleeve is thicker than the disc
        const away = 45, slot = [circle(R + g), T(poly([[0, -R - g], [3 * R, -R - g], [3 * R, R + g], [0, R + g]]).rotate(away))];
        for (let q = 0; q < 360; q += 5) { let skin = 99; for (const y of [-0.5, 0, 0.5]) skin = Math.min(skin, exit(kid, V.add(S, [0, y * thick, 0]), dir(q), 30) ?? 99); if (skin < R + g + 0.3) slot.push(poly([[0, 0], ...[-2.6, 2.6].map(e => [(R + g + 0.35) * Math.cos((q + e) * RAD), (R + g + 0.35) * Math.sin((q + e) * RAD)])])); }
        kid = minus(kid, X(T(CrossSection.union(slot)), thick + 2 * g));
        if (sw.neck > thick / 2 + g) kid = minus(kid, ...Array.from({ length: 19 }, (_, i) => i / 18).map(f => T(rod(H, sw.neck + g, R + g - Math.max(g + 0.4, sw.into > 0 ? sw.into + 0.8 : 0) - 0.05 - g, 2 * R, S).transform(rotAbout(S, [0, -s, 0], -(f * (lift + drop) - drop))))));
        let dad = largest(minus(P, ...cut), rep0, label); if (half) dad = melt(dad, p => down(p) < 0.5 * R || down(p) > 1.05 * dW || Math.abs(p[0]) < 0.4 * Math.abs(S[0]) || s * p[0] < 0 ? 0 : fade(p, R + g + 0.25)); dad = minus(dad, trap ? t.clam : t.socket); kid = largest(kid, rep0, label);
        const st = -(fr - (snaps ? 0.9 : 1.1)), nm = `Shoulder link ${word(k)}`, ax = axle({ pn, dir: [0, 1, 0], o: S, start: st, near: -(thick / 2 + g), end: bk, label, node: 'Upper arm ' + word(k) });
        kid = minus(kid, ax.hole); link = minus(link, rod([0, 1, 0], pn.free, -9, 9, S));
        parts.Torso = dad; parts['Upper arm ' + word(k)] = kid; parts[nm] = link;
        node(nm, 'Torso', [{ id: nm + '.swing', name: 'Swing forward', p: S, axis: [-1, 0, 0], min: -50, max: 170 }], label);
        node('Upper arm ' + word(k), nm, [{ id: 'arm' + k + '.raise', name: 'Lift sideways', p: S, axis: [0, -s, 0], min: -drop, max: lift }], label);
        if (!trap) t.halves.forEach((h, i) => hardware.push({ name: `${label} ring ${i + 1}`, m: h, node: 'Torso', glue: 'the shoulder socket in the Torso' }));
        addJoint(id, 'disc', { size: `disc ${r1(2 * R)} mm, peg ${r1(2 * sw.neck)} mm`, reach: sw.lc + sw.lf, snap: snapOf(sw) || ax.snap, wayIn: dir(away), fits: [fitOf('Peg in the body', g), fitOf('Each side of the disc', g), ...ax.fits] });
      } else {
        let dad = largest(minus(P, ...cut), rep0, label); kid = largest(T(kid.trimByPlane([s, 0, 0], s * plane[0] + 0.1)), rep0, label);
        const z = swivelSize(Math.min(6, need), { ...cfg, gap: g }, { trap, back: 2.5, backRoom: need }), t = swivelTools(z, g, H, plane, 1.8);
        if ((exit(dad, V.add(plane, V.mul(H, 0.2)), H, 60) ?? 0) < z.depth + 1) throw new Error('not enough chest for the socket');
        parts.Torso = minus(dad, onSeam(plane[1]) ? t.clam : t.socket); parts['Upper arm ' + word(k)] = t.on(kid);
        node('Upper arm ' + word(k), 'Torso', [{ id: 'arm' + k + '.swing', name: 'Swing forward', p: plane, axis: [-1, 0, 0], min: -180, max: 180 }], label);
        if (!onSeam(S[1])) t.halves.forEach((h, i) => hardware.push({ name: `${label} ring ${i + 1}`, m: h, node: 'Torso', glue: 'the shoulder socket in the Torso' }));
        addJoint(id, 'collar', { size: `peg ${r1(2 * z.neck)} mm`, reach: z.lc + z.lf, snap: snapOf(z), fits: [fitOf('Peg in the body', g)] });
      }
    }, 'shoulder' + k);

    // ---- neck and waist
    const headway = cfg.dirs?.neck && beast ? cfg.dirs.neck : UP, rear = cfg.dirs?.waist && beast ? cfg.dirs.waist : [0, 0, -1];
    if (uses('neck') && typeOf('neck') !== 'tucked') attempt('Neck', () => swivel({ id: 'neck', parent: 'Torso', child: 'Head', p: G.neck, n: headway, host: shell ? 'parent' : 'child', label: 'Neck', range: [-90, 90], seed: V.add(G.neck, V.mul(headway, 9)) }), 'neck');
    let trunk = 'Torso', hips = false;
    if (beast) for (const k of ['L', 'R']) if (uses('hip' + k)) hips = attempt(`Hip ${word(k)}`, () => { setGap('hip' + k, 'swing'); legSwing({ id: 'hip' + k, k, trunk, child: 'Thigh ' + word(k), next: G['knee' + k], foot: G['ankle' + k], label: `Hip ${word(k)}`, dof: 'Thigh ' + word(k) + '.kick', back: 35, fwd: four ? 45 : 35 }); }, 'hip' + k) || hips;
    if (uses('waist')) if (attempt(jointLabel('waist'), () => swivel({ id: 'waist', parent: 'Torso', child: 'Pelvis', p: G.waist, n: rear, host: 'parent', label: jointLabel('waist'), range: beast ? [-40, 40] : [-90, 90], seed: V.add(G.waist, V.mul(rear, 9)) }), 'waist')) trunk = 'Pelvis';

    if (beast && trunk === 'Pelvis') { // the back legs were cut first, so the middle cut could not clip them; now they belong to the rear half
      for (const n of nodes) if (/^Thigh /.test(n.id)) n.parent = 'Pelvis'; for (const h of hardware) if (/^Hip /.test(h.name) && h.node === 'Torso') { h.node = 'Pelvis'; if (h.glue) h.glue = h.glue.replace('Torso', 'Pelvis'); }
    }
    // ---- hips: both legs on one hidden axle through a crotch piece
    const hipType = typeOf('hipL');
    if (uses('tail')) attempt('Tail', () => { const n = cfg.dirs?.tail || [0, 1, 0], cut = p => swivel({ id: 'tail', parent: trunk, child: 'Tail', p, n, host: 'parent', small: true, label: 'Tail', range: [-180, 180], seed: cfg.tailTip || V.add(G.tail, V.mul(n, 9)) }); try { cut(G.tail); } catch { cut(centreIn(parts[trunk], G.tail, n)); } }, 'tail');
    if (!beast && hipType !== 'tbar' && hipType !== 'axle' && hipType !== 'none') hips = attempt('Hips', barbellHips, ['hipL', 'hipR']);
    if (!beast && (hipType === 'tbar' || hipType === 'axle')) hips = attempt('Hips', () => {
      setGap('hipL', 'collar');
      const B0 = 200, s0room = 2.6, P = parts[trunk], a = G.hipL, b = G.hipR, C = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2], half = 2.5;
      if (!inside(P, C)) throw new Error('the hip dots are outside the body');
      let R = 0; for (const x of [a[0], b[0], C[0]]) for (const d of [FRONT, [0, 1, 0]]) R = Math.max(R, exit(P, [x, C[1], C[2]], d, 40) ?? 0);
      const top = V.sub(trunk === 'Pelvis' ? G.waist : V.add(C, [0, 0, 60]), C)[2];
      const over = Math.max(g, cfg.hipTop > 0 ? clamp(cfg.hipTop, 0.1, 2) : cfg.material === 'filament' ? 0.5 : 0.35); // room between the top of each thigh and the pelvis
      R = Math.min(R / Math.cos(cfg.kick / 2 * RAD) + 0.1, 14, top - (trunk === 'Pelvis' ? 1.4 + over : 0));
      const s = swivelSize(5, { ...cfg, gap: g }, { back: 1.6, backRoom: 3 }); if (R < s.bore + cfg.wall) throw new Error('not enough height between the waist and hips. Raise the waist or lower the hips');
      const X = (cs, w, x) => ext2(cs, FRONT, UP, [x, C[1], C[2]], w), B = 200;
      const low = below(cfg.kick / 2, 14), high = T(below(cfg.kick / 2, 14, true).translate([0, over / 2])), disc = circle(R), discG = circle(R + over), legShape = T(low.add(disc));
      // the crotch is only what lies on the middle line of the sculpt, so no slice of inner thigh is left hanging from it
      const line = x => T(T(P.transform([0, 0, 1, 0, -1, 0, 0, 0, 0, 1, 0, 0, C[1], -C[2], -x, 1])).slice(0)), all2 = T(CrossSection.square([2 * B0, 2 * B0], true)), held = T(all2.subtract(T(high.subtract(disc)))), mids = [-0.8, 0, 0.8].map(d => line(C[0] + d));
      const core2 = T(T(mids[0].intersect(mids[1])).intersect(mids[2])).decompose().map(T).sort((a, b) => b.area() - a.area())[0]; if (!core2) throw new Error('the hip dots are outside the body');
      const crotch = T(T(T(core2.intersect(held)).offset(-0.5, 'Round')).offset(0.5, 'Round')), lowest = crotch.bounds().min[1]; if (lowest > -s0room) throw new Error('the crotch is too high for the hip pegs. Raise the hip dots a little');
      // what the thighs keep between the legs has to pass the crotch all the way through the swing
      let sweep = crotch; for (let a = -28; a <= cfg.kick; a += 4) sweep = T(sweep.add(T(crotch.rotate(-a)))); const outer = T(T(low.subtract(discG)).add(T(T(low.intersect(discG)).subtract(T(sweep.offset(Math.max(0.3, g), 'Round')))))); const firm = T(T(outer.offset(-0.4, 'Round')).offset(0.4, 'Round'));
      const legs = [1, -1].map(q => {
        const shape = U(X(legShape, B, C[0] + q * (half + B / 2)), X(firm, B, C[0] + q * (0.2 + B / 2)));
        return nearest(and(P, shape), G['knee' + (q > 0 ? 'L' : 'R')]);
      });
      const wide = T(high.add(discG)), cutL = [1, -1].map(q => X(wide, B, C[0] + q * (half - 0.15 + B / 2)));
      let body = largest(minus(P, ...cutL, X(T(high.subtract(disc)), B, C[0]), (() => { // clear everything beside the crotch piece, and roll its lower edges over
        const under = T(CrossSection.square([2 * B0, B0], true).translate([0, -B0 / 2 + -s0room + 1.2])), rim = half + 0.2; return U(X(T(under.subtract(crotch)), 2 * rim, C[0]), ...[0, 0.12, 0.27, 0.45, 0.66].map((out, i) => { const inn = 0.7 - Math.sqrt(0.49 - (0.7 - out) ** 2), x = half - 0.15 - out; return [1, -1].map(q => X(T(T(under.translate([0, -0.6])).subtract(T(crotch.offset(-inn - 0.01, 'Round')))), 1, C[0] + q * (x + 0.5))); }).flat()); })()), rep0, 'Hips');
      // the bottom of the crotch and the inner thighs are blended smooth
      body = melt(body, p => clamp((C[2] - 0.4 - p[2]) / 1.2, 0, 1) * clamp((half + 1 - Math.abs(p[0] - C[0])) / 0.5, 0, 1), 1.7);
      legs.forEach((leg, i) => { legs[i] = melt(leg, p => clamp((half + 1.6 - Math.abs(p[0] - C[0])) / 1.2, 0, 1) * clamp((C[2] - 4 - p[2]) / 1.5, 0, 1), 2.4); });
      if (hipType === 'axle' && snaps) { const pegs = [], face = half - 0.1;
        for (const [i, leg] of legs.entries()) { const q = i ? -1 : 1, k = i ? 'R' : 'L', OUT = [q, 0, 0], o = [C[0] + q * half, C[1], C[2]], nm = 'Thigh ' + word(k), label = `Hip ${word(k)}`, in0 = V.add(o, [q * 0.3, 0, 0]); if (!inside(leg, in0)) throw new Error('the leg is too thin at the hip');
          const z = ridgeSize(roomAround(leg, in0, OUT, 4.5), (exit(leg, in0, OUT, 40) ?? 0) - 0.2, { ...cfg, gap: g, accuracy: acc }, 2.6); if (!z.ok) throw new Error('the thigh is too thin for a solid hip peg. Use the T-joint'); const t = ridgeTools(z, g, OUT, o, half - 0.01);
          parts[nm] = largest(minus(leg, t.socket), rep0, label); pegs.push(t.peg); node(nm, trunk, [{ id: nm + '.kick', name: 'Swing forward', p: C, axis: [-1, 0, 0], min: -28, max: cfg.kick }], label);
          addJoint('hip' + k, 'axle', { size: `peg ${r1(2 * z.neck)} mm, ${r1(z.L)} mm long`, wall: r1(z.wall), reach: z.L, snap: snapOf(z), fits: [fitOf('Peg in the thigh', g)] }); }
        parts[trunk] = largest(U(body, ...pegs), rep0, 'Hips'); return; }
      const axles2 = [], names = [];
      legs.forEach((leg, i) => {
        const q = i ? -1 : 1, k = i ? 'R' : 'L', o = [C[0] + q * half, C[1], C[2]], t = swivelTools(s, g, [q, 0, 0], o, half), nm = 'Thigh ' + word(k);
        if (!inside(leg, V.add(o, [q * (s.depth / 2), 0, 0]))) throw new Error('the leg is too thin at the hip');
        parts[nm] = largest(minus(leg, t.socket), rep0, `Hip ${word(k)}`); axles2.push(t); names.push(nm);
        t.halves.forEach((h, j) => hardware.push({ name: `Hip ${word(k)} ring ${j + 1}`, m: h, node: nm, glue: `the socket in the ${nm}` }));
        node(nm, trunk, [{ id: nm + '.kick', name: 'Swing forward', p: C, axis: [-1, 0, 0], min: -28, max: cfg.kick }], `Hip ${word(k)}`);
        addJoint('hip' + k, 'tbar', { size: `axle ${r1(2 * s.neck)} mm`, reach: s.lc + s.lf, snap: snapOf(s), fits: [fitOf('Axle in its ring', g)] });
      });
      const core = rod([1, 0, 0], s.flange, -half + 0.2, half - 0.2, C);
      parts[trunk] = minus(body, rod([1, 0, 0], s.flange + 0.08, -half - 2, half + 2, C));
      hardware.push({ name: 'Hip axle', m: snaps ? minus(U(minus(core, ...axles2.map(t => t.room).filter(Boolean)), ...axles2.map(t => t.peg)), ...axles2.map(t => t.slots)) : U(core, ...axles2.map(t => t.peg)), node: trunk, ...(snaps ? { snap: true } : { glue: 'the hole through the crotch' }) });
    }, ['hipL', 'hipR']);

    // where a limb is too thin at the dot, a little further up it often is not
    const slide = (list, cut) => { let first; for (const q of list) try { return cut(q); } catch (e) { if (cfg.peek) console.log('tried', e.message, q?.hem ? 'hem' : q); first ??= e; } throw first; };

    // a head that drops into a collar is cut last, so the hips and waist are cut from the sculpt's own surface
    if (uses('neck') && typeOf('neck') === 'tucked') attempt('Neck', tuckedNeck, 'neck');

    // ---- limbs
    for (const k of ['L', 'R']) {
      const w = word(k), s = side(k);
      if (nodes.some(n => n.id === 'Upper arm ' + w)) {
        let at = 'Upper arm ' + w; const S = G['shoulder' + k], E = G['elbow' + k], W = G['wrist' + k];
        if (uses('bicep' + k) && attempt(`Bicep ${w}`, () => { const plug = typeOf('bicep' + k) === 'plug' && snaps, f = G['bicep' + k] ? null : plug ? 0.44 : 0.56, c = G['bicep' + k] || V.lerp(S, E, f), run = V.norm(V.sub(E, S));
          // the ball plug hangs from the shoulder piece, with its socket in the lower half, as on the hand-made arm
          swivel({ id: 'bicep' + k, parent: at, child: 'Lower bicep ' + w, p: centreIn(parts[at], c, V.sub(E, S)), n: V.sub(E, S), host: plug ? 'child' : 'parent', label: jointLabel('bicep' + k), clear: plug ? Math.min(V.dot(V.sub(E, c), run) - 5.4, 99) : between(S, E, G['bicep' + k], 0.56, 5.5, 5.6), range: [-90, 90] }); }, 'bicep' + k)) at = 'Lower bicep ' + w;
        if (uses('elbow' + k) && attempt(`Elbow ${w}`, () => hinge({ id: 'elbow' + k, parent: at, child: 'Forearm ' + w, p: E, up: V.sub(S, E), down: V.sub(W, E), F: FRONT, label: `Elbow ${w}`, bend: cfg.elbowBend, inner: innerSign(V.sub(S, E), V.sub(W, E), FRONT, [-s, 0, -0.2]) }), 'elbow' + k)) at = 'Forearm ' + w;
        if (uses('wrist' + k)) attempt(`Wrist ${w}`, () => typeOf('wrist' + k) === 'rocker'
          ? hinge({ id: 'wrist' + k, parent: at, child: 'Hand ' + w, p: W, up: V.sub(E, W), down: V.sub(W, E), F: four ? [0, 1, 0] : FRONT, label: jointLabel('wrist' + k), bend: four ? 60 : 40, rear: four ? 25 : 40, inner: innerSign(V.sub(E, W), V.sub(W, E), FRONT, [-s, 0, -0.2]) })
          : slide([...(want => want === 'collar' || want === 'twist' || want === 'plug' ? [cuffEdge(parts[at], E, W), ...(snaps ? [{ bareAt: 0 }, { bareAt: 1.5 }, { bareAt: 3 }] : [])].filter(Boolean) : [])(typeOf('wrist' + k)), ...(snaps ? [0, 1, 2, 3, 4, 5].map(q => q + 0.001) : []), 0, 1.5, 3, 4.5, 6, 7.5].filter(q => q.hem || q.bareAt !== undefined || q < 0.45 * V.len(V.sub(W, E))), q => { if (q.bareAt !== undefined) { const at0 = V.add(W, V.mul(V.norm(V.sub(E, W)), q.bareAt)), e = bareEdge(parts[at], E, at0); if (!e) throw new Error('no wrist here'); q = e; } if (q.hem) return hemCut({ id: 'wrist' + k, parent: at, child: 'Hand ' + w, edge: q, host: 'parent', label: jointLabel('wrist' + k), range: typeOf('wrist' + k) === 'twist' ? [-150, 150] : [-180, 180] }); const at0 = V.add(W, V.mul(V.norm(V.sub(E, W)), q)); swivel({ id: 'wrist' + k, parent: at, child: 'Hand ' + w, p: centreIn(parts[at], at0, V.sub(W, E)), n: V.sub(W, E), host: 'parent', label: jointLabel('wrist' + k), range: typeOf('wrist' + k) === 'twist' ? [-150, 150] : [-180, 180], noRod: q % 0.5 !== 0 }); }), 'wrist' + k);
      }
      if (hips && nodes.some(n => n.id === 'Thigh ' + w)) {
        let at = 'Thigh ' + w; const H = G['hip' + k], K = G['knee' + k], A = G['ankle' + k];
        if (uses('thigh' + k) && attempt(`Thigh ${w}`, () => swivel({ id: 'thigh' + k, parent: at, child: 'Lower thigh ' + w, p: centreIn(parts[at], G['thigh' + k] || V.lerp(H, K, 0.45), V.sub(K, H)), n: V.sub(K, H), host: 'child', label: jointLabel('thigh' + k), clear: between(H, K, G['thigh' + k], 0.45, 6, 6), range: [-60, 60] }), 'thigh' + k)) at = 'Lower thigh ' + w;
        if (uses('knee' + k) && attempt(`Knee ${w}`, () => hinge({ id: 'knee' + k, parent: at, child: 'Shin ' + w, p: K, up: V.sub(H, K), down: V.sub(A, K), F: [0, 1, 0], label: `Knee ${w}`, bend: cfg.kneeBend, inner: innerSign(V.sub(H, K), V.sub(A, K), [0, 1, 0], [-s, 0, 0]) }), 'knee' + k)) at = 'Shin ' + w;
        if (uses('ankle' + k)) attempt(`Boot top ${w}`, () => typeOf('ankle' + k) === 'rocker'
          ? hinge({ id: 'ankle' + k, parent: at, child: 'Foot ' + w, p: A, up: V.sub(K, A), down: V.sub(A, K), F: FRONT, label: jointLabel('ankle' + k), bend: four ? 45 : 25, rear: four ? 30 : 25, inner: innerSign(V.sub(K, A), V.sub(A, K), FRONT, [-s, 0, 0]) })
          : slide([...(['plug', 'twist', 'collar'].includes(typeOf('ankle' + k)) && !beast ? [shoeEdge(parts[at], A)].filter(Boolean) : []), null], q => q ? typeOf('ankle' + k) === 'plug' && snaps && !fil ? shoeCut({ id: 'ankle' + k, parent: at, child: 'Foot ' + w, edge: q, label: jointLabel('ankle' + k), range: [-45, 45], tilt: 10 }) : hemCut({ id: 'ankle' + k, parent: at, child: 'Foot ' + w, edge: q, host: 'child', label: jointLabel('ankle' + k), range: [-60, 60], tilt: 12 }) : swivel({ id: 'ankle' + k, parent: at, child: 'Foot ' + w, p: centreIn(parts[at], A, V.sub(A, K)), n: V.sub(A, K), host: 'parent', label: jointLabel('ankle' + k), range: [-60, 60] })), 'ankle' + k);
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
    if (cfg.soft !== 0) { say?.('Carrying the texture into the joints'); for (const f of cfg.plain ? [] : rounds) if (parts[f.part]) parts[f.part] = carry(parts[f.part], f); say?.('Softening the seams'); for (const n in parts) parts[n] = soften(parts[n], cfg.soft ?? 0.16); }
    const nodeOf = {}; let hollow = null, studs = 0;
    if (shell) { say?.('Splitting the torso'); splitTorso(); }
    say?.('Checking every part is sealed');
    const flat = { 'Torso front': m => T(m.trimByPlane(FRONT, -seam)) };
    for (const n in parts) { parts[n] = tidy(parts[n], flat[n]); if (parts[n].decompose().map(T).length > 1) parts[n] = largest(parts[n], { warn: [] }, n); }
    for (const h of hardware) h.m = tidy(h.m);
    for (const n in parts) if (pinches(parts[n]).length) warn.push(`${n}: two surfaces touch along an edge. Let your slicer repair it if it asks.`);
    if (four) { // name the pieces after an animal's own parts
      const alias = n => { for (const [a, b] of [['Upper arm', 'Front leg top'], ['Lower bicep', 'Front leg middle'], ['Forearm', 'Front leg'], ['Hand', 'Front paw'], ['Thigh', 'Back leg top'], ['Lower thigh', 'Back leg upper'], ['Shin', 'Back leg'], ['Foot', 'Back paw']]) if (n === a + ' left' || n === a + ' right') return b + n.slice(a.length); return { Torso: 'Body', Pelvis: 'Hindquarters' }[n] || n; }, say = t => t.replace(/(Upper arm|Lower bicep|Forearm|Hand|Lower thigh|Thigh|Shin|Foot) (left|right)|Torso|Pelvis/g, alias);
      for (const n of Object.keys(parts)) { const m = parts[n]; delete parts[n]; parts[alias(n)] = m; }
      for (const n of nodes) { n.id = alias(n.id); n.parent = n.parent && alias(n.parent); } for (const h of hardware) { h.node = alias(h.node); if (h.glue) h.glue = say(h.glue); } for (const q of rods) q.glue = say(q.glue); warn.forEach((t, i) => { warn[i] = say(t); });
    }
    const out = { parts: { ...parts }, nodeOf, hollow, fix: cfg.fix, studs, hardware, nodes, rods, joints, warn, points: G };
    flush([solid, ...Object.values(parts), ...hardware.map(h => h.m)]);
    return out;

    /** Splits the edges that `long` picks, always for both faces of an edge, so the surface stays closed. X points, F corners, O a tag for each face. */
    function splitEdges(X, F, O, long, passes) {
      const gap2 = (a, b) => (X[3 * a] - X[3 * b]) ** 2 + (X[3 * a + 1] - X[3 * b + 1]) ** 2 + (X[3 * a + 2] - X[3 * b + 2]) ** 2, key = (a, b) => a < b ? a * 4194304 + b : b * 4194304 + a;
      for (let pass = 0; pass < passes; pass++) {
        const pick = long(X, F, O), cut = new Map(); for (let i = 0; i < F.length; i += 3) for (let k = 0; k < 3; k++) { const a = F[i + k], b = F[i + (k + 1) % 3]; if (cut.has(key(a, b)) || !pick(a, b, i / 3, gap2(a, b))) continue; cut.set(key(a, b), X.length / 3); X.push((X[3 * a] + X[3 * b]) / 2, (X[3 * a + 1] + X[3 * b + 1]) / 2, (X[3 * a + 2] + X[3 * b + 2]) / 2); }
        if (!cut.size || X.length / 3 > 3e6) break; const F2 = [], O2 = [];
        for (let i = 0; i < F.length; i += 3) { const v = [F[i], F[i + 1], F[i + 2]], e = [0, 1, 2].map(k => cut.get(key(v[k], v[(k + 1) % 3]))), c = e.filter(x => x !== undefined).length, put = (...t) => { F2.push(...t); for (let k = 0; k < t.length / 3; k++) O2.push(O[i / 3]); };
          if (!c) put(...v); else if (c === 3) put(v[0], e[0], e[2], e[0], v[1], e[1], e[2], e[1], v[2], e[0], e[1], e[2]);
          else if (c === 1) { const k = e.findIndex(x => x !== undefined); put(v[k], e[k], v[(k + 2) % 3], e[k], v[(k + 1) % 3], v[(k + 2) % 3]); }
          else { const k = e.findIndex(x => x === undefined), a = v[k], b = v[(k + 1) % 3], t = v[(k + 2) % 3], p1 = e[(k + 1) % 3], p2 = e[(k + 2) % 3]; put(p1, t, p2); gap2(a, p1) < gap2(b, p2) ? put(a, b, p1, a, p1, p2) : put(a, b, p2, b, p1, p2); } }
        F = F2; O = O2;
      }
      return [F, O];
    }
    /** Points and faces of a part, with doubled points joined. */
    function openMesh(m) { const q = m.getMesh(), np = q.numProp, src = q.vertProperties, n0 = src.length / np, to = Uint32Array.from({ length: n0 }, (_, i) => i); if (q.mergeFromVert) for (let i = 0; i < q.mergeFromVert.length; i++) to[q.mergeFromVert[i]] = q.mergeToVert[i]; const X = []; for (let i = 0; i < n0; i++) X.push(src[np * i], src[np * i + 1], src[np * i + 2]); return { X, F: Array.from(q.triVerts, v => to[v]) }; }
    function closeMesh(P2, F, old) { const used = new Map(), vs = [], ts = new Uint32Array(F.length); F.forEach((v, i) => { let u = used.get(v); if (u === undefined) { u = vs.length / 3; used.set(v, u); vs.push(P2[3 * v], P2[3 * v + 1], P2[3 * v + 2]); } ts[i] = u; }); const out = tryManifold(new Float32Array(vs), ts); return out && Math.abs(out.volume() - old.volume()) < 0.04 * old.volume() + 3 ? T(out) : (out?.delete(), old); }

    /** Carries the sculpt's folds and texture onto the round faces a joint uncovers when it moves.
        On a ball or its socket, the skin that lay over each point is copied down onto it. On a knuckle, the cloth just above the seam is carried on round the curve like a reflection, so folds meet at the seam.
        Only the valleys are pressed in, on whichever side has material to spare, so the part still turns freely. */
    function carry(m, { O: c, axis, R, back, up, hollow, wide }) {
      let { X, F } = openMesh(m); const flatOut = p => { const d = V.sub(p, c); return axis ? V.sub(d, V.mul(axis, V.dot(d, axis))) : d; }, at = v => [X[3 * v], X[3 * v + 1], X[3 * v + 2]], face = new Array(F.length / 3).fill(0); let any = 0;
      for (let i = 0; i < F.length; i += 3) { const p = [at(F[i]), at(F[i + 1]), at(F[i + 2])]; if (p.some(q => Math.abs(V.len(flatOut(q)) - R) > 0.03)) continue; const n = V.norm(V.cross(V.sub(p[1], p[0]), V.sub(p[2], p[0]))), mid = V.norm(flatOut(V.mul(V.add(V.add(p[0], p[1]), p[2]), 1 / 3))); if (V.dot(n, mid) * (hollow ? -1 : 1) > 0.93) { face[i / 3] = 1; any++; } }
      if (!any) return m; let tag; [F, tag] = splitEdges(X, F, face, (X, F, O) => (a, b, t, g2) => O[t] === 1 && g2 > 0.11, 9);
      const nv = X.length / 3, mine = new Uint8Array(nv).fill(1), seen = new Uint8Array(nv); for (let i = 0; i < F.length; i++) { seen[F[i]] = 1; if (!tag[i / 3 | 0]) mine[F[i]] = 0; }
      let D = new Float32Array(nv); const list = []; for (let v = 0; v < nv; v++) if (seen[v] && mine[v]) list.push(v); if (!list.length || list.length > 80000) return m;
      // how far the skin stands above its surroundings
      const relief = (look, u, w) => { const e0 = look(u, w); if (e0 === null) return 0; let sum = 0, n = 0; for (const [far, k] of [[1.5, 7], [3, 11]]) for (let i = 0; i < k; i++) { const a = 2 * Math.PI * (i + 0.5) / k, e = look(u + far * Math.cos(a), w + far * Math.sin(a)); if (e !== null && Math.abs(e - e0) < 1.7) { sum += e; n++; } } return n > 10 ? e0 - sum / n : 0; };
      for (const v of list) { const p = at(v), d = V.norm(flatOut(p));
        if (axis) { const x = V.dot(V.sub(p, c), axis), turn = Math.atan2(-V.dot(d, up), V.dot(d, back)), arc = R * Math.max(0, turn), look = (a, b) => { const o = V.add(V.add(c, V.mul(axis, a)), V.mul(up, b)); if (!inside(solid, o)) return null; return exit(solid, o, back, 40); }; if (turn < -0.3 || turn > 2.2) continue; D[v] = relief(look, x, arc + 0.3) * clamp(2.6 * (0.82 - Math.abs(x) / wide), 0, 1); }
        else { let sum = 0, all = 0; for (const eye of [FRONT, [0, 1, 0], UP]) { const see = Math.max(0, V.dot(d, eye)) ** 3; if (see < 0.03) continue; const u = V.norm(V.cross([1, 0.01, 0.02], eye)), w = V.cross(eye, u), q = V.mul(V.add(p, V.mul(d, -0.3)), 1); if (exit(solid, q, eye, 16) >= 15) continue; sum += see * relief((a, b) => { const o = V.add(q, V.add(V.mul(u, a), V.mul(w, b))); if (!inside(solid, o)) return null; const e = exit(solid, o, eye, 16); return e < 15 ? e : null; }, 0, 0); all += see; } D[v] = all ? sum / all : 0; } } // as seen from in front, behind and above
      for (let pass = 0; pass < (axis ? 14 : 6); pass++) { const E = D.slice(), n = new Uint8Array(nv).fill(1); for (let i = 0; i < F.length; i += 3) if (tag[i / 3]) for (let k = 0; k < 3; k++) { const a = F[i + k], b = F[i + (k + 1) % 3]; if (n[a] < 250) { E[a] += D[b]; n[a]++; } } for (const v of list) D[v] = E[v] / n[v]; }
      // the texture grows in over the first millimetre or so from the seam, so the joint line itself stays clean
      const from = new Float32Array(nv).fill(9); for (let v = 0; v < nv; v++) if (!mine[v]) from[v] = 0; for (let k = 0; k < 9; k++) for (let i = 0; i < F.length; i += 3) if (tag[i / 3]) for (let q = 0; q < 3; q++) { const a = F[i + q], b = F[i + (q + 1) % 3], l = V.len(V.sub(at(a), at(b))); if (from[a] > from[b] + l) from[a] = from[b] + l; if (from[b] > from[a] + l) from[b] = from[a] + l; }
      const order = list.map(v => D[v]).sort((a, b) => a - b), top = clamp(1.4 * (order[Math.floor(order.length * 0.92)] || 0), 0, 0.3);
      for (const v of list) { const p = at(v), d = V.norm(flatOut(p)), t = clamp((from[v] - 0.25) / 1.6, 0, 1), sink = clamp(1.4 * D[v] - top, -0.65, 0) * t * t * (3 - 2 * t), l = R - V.len(flatOut(p)) + (hollow ? -sink : sink); for (let k = 0; k < 3; k++) X[3 * v + k] += d[k] * l; }
      return closeMesh(X, F, m);
    }

    /** Melts the ragged edges that a cut leaves across folds of cloth. keep(p) says how far this may go at a point, from 0 to 1. Points may sink freely but hardly rise, so nothing that has to clear it is touched. */
    function melt(m, keep, reach = 1.3) {
      let { X, F } = openMesh(m); const at = v => [X[3 * v], X[3 * v + 1], X[3 * v + 2]], nt = F.length / 3, N = [], edge = new Map(), seamPts = [], cell = Math.max(1.5, reach), grid = new Map(), id = p => p.map(x => Math.floor(x / cell)).join();
      for (let t = 0; t < nt; t++) { const [a, b, c] = [at(F[3 * t]), at(F[3 * t + 1]), at(F[3 * t + 2])]; N.push(V.norm(V.cross(V.sub(b, a), V.sub(c, a)))); }
      for (let t = 0; t < nt; t++) for (let k = 0; k < 3; k++) { const a = F[3 * t + k], b = F[3 * t + (k + 1) % 3], key = a < b ? a * 4194304 + b : b * 4194304 + a, o = edge.get(key); if (o === undefined) { edge.set(key, t); continue; } if (V.dot(N[t], N[o]) < 0.88) { const p = at(a), q = at(b), n = Math.ceil(V.len(V.sub(p, q)) / 0.3); for (let i = 0; i <= n; i++) { const z = V.lerp(p, q, i / n); if (keep(z) > 0) seamPts.push(z); } } }
      if (!seamPts.length) return m; for (const p of seamPts) { const k = id(p); (grid.get(k) ?? grid.set(k, []).get(k)).push(p); }
      const near = p => { let d = 99; const c = p.map(x => Math.floor(x / cell)); for (let i = -1; i <= 1; i++) for (let j = -1; j <= 1; j++) for (let k = -1; k <= 1; k++) for (const q of grid.get([c[0] + i, c[1] + j, c[2] + k].join()) || []) d = Math.min(d, V.len(V.sub(p, q))); return d; };
      const box = [0, 1, 2].map(k => [Math.min(...seamPts.slice(0, 50000).map(p => p[k])) - reach - 0.3, Math.max(...seamPts.slice(0, 50000).map(p => p[k])) + reach + 0.3]), face = new Array(nt).fill(0);
      for (let t = 0; t < nt; t++) { const q = [at(F[3 * t]), at(F[3 * t + 1]), at(F[3 * t + 2])]; if (box.every(([lo, hi], k) => Math.max(...q.map(p => p[k])) > lo && Math.min(...q.map(p => p[k])) < hi)) face[t] = 1; }
      let tag; [F, tag] = splitEdges(X, F, face, (X, F, O) => { const c = new Map(), d = v => c.get(v) ?? c.set(v, near(at(v))).get(v); return (a, b, t, g2) => O[t] === 1 && g2 > 0.12 && (d(a) < reach || d(b) < reach || (g2 > 2 && near(V.lerp(at(a), at(b), 0.5)) < reach + 0.5)); }, 9);
      const nv = X.length / 3, W = new Float32Array(nv), list = [], seen = new Uint8Array(nv); for (let i = 0; i < F.length; i++) if (tag[i / 3 | 0]) { const v = F[i]; if (seen[v]) continue; seen[v] = 1; const p = at(v), t = clamp(1 - near(p) / reach, 0, 1); W[v] = t * t * (3 - 2 * t) * keep(p); if (W[v] > 0.01) list.push(v); }
      if (!list.length || list.length > 150000) return m; const X0 = Float64Array.from(X), nrm = new Float64Array(3 * nv); for (let i = 0; i < F.length; i += 3) { const n = V.cross(V.sub(at(F[i + 1]), at(F[i])), V.sub(at(F[i + 2]), at(F[i]))); for (let k = 0; k < 3; k++) for (let j = 0; j < 3; j++) nrm[3 * F[i + k] + j] += n[j]; }
      for (let turn = 0; turn < (reach > 2 ? 60 : 24); turn++) { const A = new Float64Array(3 * nv), c = new Float64Array(nv); for (let i = 0; i < F.length; i += 3) for (let k = 0; k < 3; k++) { const a = F[i + k], b = F[i + (k + 1) % 3]; if (!W[a] && !W[b]) continue; c[a]++; for (let j = 0; j < 3; j++) A[3 * a + j] += X[3 * b + j]; } for (const v of list) if (c[v]) for (let j = 0; j < 3; j++) X[3 * v + j] += 0.6 * W[v] * (A[3 * v + j] / c[v] - X[3 * v + j]); }
      for (const v of list) { const n = V.norm([nrm[3 * v], nrm[3 * v + 1], nrm[3 * v + 2]]), up = V.dot([X[3 * v] - X0[3 * v], X[3 * v + 1] - X0[3 * v + 1], X[3 * v + 2] - X0[3 * v + 2]], n) - 0.05; if (up > 0) for (let j = 0; j < 3; j++) X[3 * v + j] -= up * n[j]; }
      return closeMesh(X, F, m);
    }

    /** Rolls the sharp edge where a cut meets the sculpt's own skin, so a seam reads as a moulded joint line. A face belongs to the skin if it lies on the sculpt as it was loaded. */
    function soften(m, by) {
      const q = m.getMesh(), np = q.numProp, src = q.vertProperties, n0 = src.length / np, to = Uint32Array.from({ length: n0 }, (_, i) => i); if (q.mergeFromVert) for (let i = 0; i < q.mergeFromVert.length; i++) to[q.mergeFromVert[i]] = q.mergeToVert[i];
      const X = []; for (let i = 0; i < n0; i++) X.push(src[np * i], src[np * i + 1], src[np * i + 2]); let F = Array.from(q.triVerts, v => to[v]), O = new Array(F.length / 3).fill(2); // 1 skin, 0 cut, 2 not near a sharp edge
      { const nt = F.length / 3, N = new Float32Array(3 * nt), edge = new Map(), sharp = new Uint8Array(nt); for (let t = 0; t < nt; t++) { const [a, b, c] = [3 * F[3 * t], 3 * F[3 * t + 1], 3 * F[3 * t + 2]]; N.set(V.norm(V.cross([X[b] - X[a], X[b + 1] - X[a + 1], X[b + 2] - X[a + 2]], [X[c] - X[a], X[c + 1] - X[a + 1], X[c + 2] - X[a + 2]])), 3 * t); }
        for (let t = 0; t < nt; t++) for (let k = 0; k < 3; k++) { const a = F[3 * t + k], b = F[3 * t + (k + 1) % 3], key = a < b ? a * 4194304 + b : b * 4194304 + a, o = edge.get(key); if (o === undefined) { edge.set(key, t); continue; } if (N[3 * t] * N[3 * o] + N[3 * t + 1] * N[3 * o + 1] + N[3 * t + 2] * N[3 * o + 2] < 0.87) sharp[t] = sharp[o] = 1; }
        for (let t = 0; t < nt; t++) if (sharp[t]) { const c = [0, 1, 2].map(j => (X[3 * F[3 * t] + j] + X[3 * F[3 * t + 1] + j] + X[3 * F[3 * t + 2] + j]) / 3), n = [N[3 * t], N[3 * t + 1], N[3 * t + 2]]; O[t] = hits(solid, V.add(c, V.mul(n, 0.03)), V.mul(n, -1), 0.06).length ? 1 : 0; } }
      const gap2 = (a, b) => (X[3 * a] - X[3 * b]) ** 2 + (X[3 * a + 1] - X[3 * b + 1]) ** 2 + (X[3 * a + 2] - X[3 * b + 2]) ** 2, onSeam2 = () => { const h = new Uint8Array(X.length / 3); for (let i = 0; i < F.length; i++) { const o = O[i / 3 | 0]; if (o < 2) h[F[i]] |= o ? 1 : 2; } return h; };
      // small triangles along the seam first, or the rolled edge comes out ragged; an edge is always split for both of its faces
      for (let pass = 0; pass < 9; pass++) {
        const h = onSeam2(), cut = new Map(), key = (a, b) => a < b ? a * 4194304 + b : b * 4194304 + a; for (let i = 0; i < F.length; i += 3) for (let k = 0; k < 3; k++) { const a = F[i + k], b = F[i + (k + 1) % 3]; if (a < b && (h[a] === 3 || h[b] === 3) && gap2(a, b) > 0.03) { cut.set(key(a, b), X.length / 3); X.push((X[3 * a] + X[3 * b]) / 2, (X[3 * a + 1] + X[3 * b + 1]) / 2, (X[3 * a + 2] + X[3 * b + 2]) / 2); } }
        if (!cut.size || X.length / 3 > 4e6) break; const F2 = [], O2 = [];
        for (let i = 0; i < F.length; i += 3) { const v = [F[i], F[i + 1], F[i + 2]], e = [0, 1, 2].map(k => cut.get(key(v[k], v[(k + 1) % 3]))), c = e.filter(x => x !== undefined).length, put = (...t) => { F2.push(...t); for (let k = 0; k < t.length / 3; k++) O2.push(O[i / 3]); };
          if (!c) put(...v); else if (c === 3) put(v[0], e[0], e[2], e[0], v[1], e[1], e[2], e[1], v[2], e[0], e[1], e[2]);
          else if (c === 1) { const k = e.findIndex(x => x !== undefined); put(v[k], e[k], v[(k + 2) % 3], e[k], v[(k + 1) % 3], v[(k + 2) % 3]); }
          else { const k = e.findIndex(x => x === undefined), a = v[k], b = v[(k + 1) % 3], t = v[(k + 2) % 3], p1 = e[(k + 1) % 3], p2 = e[(k + 2) % 3]; put(p1, t, p2); gap2(a, p1) < gap2(b, p2) ? put(a, b, p1, a, p1, p2) : put(a, b, p2, b, p1, p2); } }
        F = F2; O = O2;
      }
      const nv = X.length / 3, h = onSeam2(), S = [new Float64Array(3 * nv), new Float64Array(3 * nv)], lean = [new Float64Array(nv), new Float64Array(nv)], wt = new Float64Array(nv);
      for (let i = 0; i < F.length; i += 3) { const [a, b, c] = [3 * F[i], 3 * F[i + 1], 3 * F[i + 2]], u = [0, 1, 2].map(k => X[b + k] - X[a + k]), w = [0, 1, 2].map(k => X[c + k] - X[a + k]), n = V.norm(V.cross(u, w)); for (let k = 0; k < 3; k++) { const v = F[i + k]; if (h[v] !== 3 || O[i / 3] > 1) continue; const e1 = [0, 1, 2].map(j => X[3 * F[i + (k + 1) % 3] + j] - X[3 * v + j]), e2 = [0, 1, 2].map(j => X[3 * F[i + (k + 2) % 3] + j] - X[3 * v + j]), ang = Math.acos(clamp(V.dot(V.norm(e1), V.norm(e2)), -1, 1)); for (let j = 0; j < 3; j++) S[O[i / 3] ? 0 : 1][3 * v + j] += n[j] * ang; } }
      const unit = (k, v) => V.norm([S[k][3 * v], S[k][3 * v + 1], S[k][3 * v + 2]]);
      for (let i = 0; i < F.length; i += 3) for (let k = 0; k < 3; k++) { const v = F[i + k]; if (h[v] !== 3 || O[i / 3] > 1) continue; const o = O[i / 3] ? 1 : 0, n = unit(o, v), mid = [0, 1, 2].map(j => (X[3 * F[i + (k + 1) % 3] + j] + X[3 * F[i + (k + 2) % 3] + j]) / 2 - X[3 * v + j]), l = V.len(mid); if (l > 1e-5) { lean[o][v] += V.dot(mid, n) / l; wt[v]++; } }
      const P2 = new Float32Array(X); let D = new Float64Array(3 * nv); const on = new Uint8Array(nv); for (let v = 0; v < nv; v++) { if (h[v] !== 3) continue; const a = unit(0, v), c = unit(1, v), d = V.dot(a, c); if (d > 0.9 || d < -0.85 || (lean[0][v] + lean[1][v]) / wt[v] > 0.05) continue; const n = V.norm(V.add(a, c)), far = by / Math.max(0.6, Math.sqrt((1 + d) / 2)); on[v] = 1; for (let k = 0; k < 3; k++) D[3 * v + k] = -n[k] * far; }
      // even the roll out along the seam, so small facets do not make it bumpy
      for (let turn = 0; turn < 6; turn++) { const E = D.slice(), c = new Float64Array(nv).fill(1); for (let i = 0; i < F.length; i += 3) for (let k = 0; k < 3; k++) { const a = F[i + k], b = F[i + (k + 1) % 3]; if (h[a] === 3 && h[b] === 3 && on[b] && on[a]) { c[a]++; c[b]++; for (let j = 0; j < 3; j++) { E[3 * a + j] += D[3 * b + j]; E[3 * b + j] += D[3 * a + j]; } } } for (let v = 0; v < nv; v++) if (on[v]) for (let j = 0; j < 3; j++) E[3 * v + j] /= c[v]; D = E; }
      for (let i = 0; i < 3 * nv; i++) P2[i] += D[i];
      // the points beside the seam follow it part of the way, so the rolled edge fades out evenly instead of in little teeth
      { const E = new Float64Array(3 * nv), c = new Float64Array(nv), skinN = new Float64Array(3 * nv); for (let i = 0; i < F.length; i += 3) { const [a, b, d] = [3 * F[i], 3 * F[i + 1], 3 * F[i + 2]], n = V.cross([X[b] - X[a], X[b + 1] - X[a + 1], X[b + 2] - X[a + 2]], [X[d] - X[a], X[d + 1] - X[a + 1], X[d + 2] - X[a + 2]]); for (let k = 0; k < 3; k++) { const v = F[i + k], u = F[i + (k + 1) % 3]; for (let j = 0; j < 3; j++) skinN[3 * v + j] += n[j]; for (const [p, q] of [[v, u], [u, v]]) if (on[p] && h[q] !== 3 && gap2(p, q) < 0.09) { c[q]++; for (let j = 0; j < 3; j++) E[3 * q + j] += D[3 * p + j]; } } }
        for (let v = 0; v < nv; v++) if (c[v]) { const n = V.norm([skinN[3 * v], skinN[3 * v + 1], skinN[3 * v + 2]]), m = Math.min(0, V.dot([E[3 * v] / c[v], E[3 * v + 1] / c[v], E[3 * v + 2] / c[v]], n)) * 0.35; for (let j = 0; j < 3; j++) P2[3 * v + j] += n[j] * m; } }
      const used = new Int32Array(nv).fill(-1), vs = [], ts = new Uint32Array(F.length); F.forEach((v, i) => { if (used[v] < 0) { used[v] = vs.length / 3; vs.push(P2[3 * v], P2[3 * v + 1], P2[3 * v + 2]); } ts[i] = used[v]; });
      const out = tryManifold(new Float32Array(vs), ts); return out && Math.abs(out.volume() - m.volume()) < 0.03 * m.volume() + 2 ? T(out) : (out?.delete(), m);
    }

    /** Front and back halves, with pegs that line them up for gluing. */
    function splitTorso() {
      let P = parts.Torso; const whole = P, z = snaps && snapSize(9, { ...cfg, gap: Math.max(0.08, acc), neck: fil ? 1.7 : 1.3 }, { back: 2.6, hug: true }), r = z ? z.neck : 1, big = z ? z.bore - 0.1 : r, long = z ? z.depth : 2.4, foot = z ? Math.max(z.into, 0) + 0.4 : 0;
      let front = largest(T(P.trimByPlane(FRONT, -seam)), rep0, 'Torso front'), back = largest(T(P.trimByPlane([0, 1, 0], seam)), rep0, 'Torso back');
      // look for solid spots on the seam, clear of the skin and of every socket, and take the ones furthest apart
      const face = T(T(P.transform(frame([1, 0, 0], [0, 0, -1], [0, 1, 0], [0, 0, 0]))).slice(-seam)), safe = T(face.offset(-(big + (z ? 0.9 : 1.1)), 'Round')), spots = [];
      const all = safe.toPolygons().flat().map(([x, y]) => [x, seam, y]).filter(q => inside(front, V.add(q, [0, -0.1, 0])) && inside(back, V.add(q, [0, 0.1, 0])) && exit(front, V.add(q, [0, -0.1, 0]), FRONT, 40) > long + 1.2 && exit(back, V.add(q, [0, 0.1, 0]), [0, 1, 0], 40) > 1.6 + foot);
      const sound = q => minus(rod(FRONT, big + 0.45, 0.02, long + 0.6, q), front).volume() < 0.05 && minus(rod([0, 1, 0], big + 0.3, 0.02, foot + 1.2, q), back).volume() < 0.05, drop = q => { for (let i = all.length - 1; i >= 0; i--) if (V.len(V.sub(all[i], q)) < 0.6) all.splice(i, 1); }; // solid all the way, not just at the seam
      if (all.length) { const high = () => all.reduce((a, b) => b[2] - Math.abs(b[0]) * 0.01 > a[2] - Math.abs(a[0]) * 0.01 ? b : a); let first = null; while (all.length && !first) { const q = high(); if (sound(q)) first = q; else drop(q); } if (first) spots.push(first); while (first && spots.length < (z ? 6 : 4)) { let best = null; for (const q of all) { const d = Math.min(...spots.map(p => V.len(V.sub(p, q)))); if (d > 5 && (!best || d > best.d)) best = { d, q }; } if (!best) break; if (sound(best.q)) spots.push(best.q); else drop(best.q); } }
      if (cfg.torso === 'hollow') {
        // an even wall that follows the sculpt: 6% of the torso's width, between 1.2 and 2.5 mm, unless it was set by hand
        const b = whole.boundingBox(), wall = cfg.torsoWall > 0 ? clamp(cfg.torsoWall, 1, 4) : clamp(0.06 * (b.max[0] - b.min[0]), 1.2, 2.5), least = cfg.material === 'filament' ? Math.max(wall, 1.6) : wall;
        say?.('Hollowing the torso'); let core = insideSpace(whole, least);
        if (core) {
          for (const q of spots) core = minus(core, rod([0, 1, 0], big + (z ? 1.1 : 1.6), -60, 60, q)); // solid posts carry the locating pegs
          const v = front.volume() + back.volume(); front = largest(minus(front, core), rep0, 'Torso front'); back = largest(minus(back, core), rep0, 'Torso back');
          hollow = { wall: Math.round(least * 100) / 100, saved: Math.round(100 * (1 - (front.volume() + back.volume()) / v)) };
        } else warn.push('The torso is too thin to hollow, so it was left solid.');
      }
      front = tidy(front, m => T(m.trimByPlane(FRONT, -seam))); back = tidy(back, m => T(m.trimByPlane([0, 1, 0], seam)));
      const slack = Math.min(g * 0.6, 0.2);
      for (const q of spots) if (z) { const t = snapTools(z, Math.max(0.08, acc), FRONT, q, 1); back = t.on(back); front = minus(front, t.socket); } else {
        back = U(back, along(U(T(T(Manifold.cylinder(1.2 + long - 0.4, r, r, 40)).translate([0, 0, -1.2])), T(T(Manifold.cylinder(0.4, r, r - 0.3, 40)).translate([0, 0, long - 0.4]))), FRONT, q));
        front = minus(front, rod(FRONT, r + slack, -1, long + 0.25, q));
      }
      if (spots.length < 2) warn.push(z ? 'Torso halves: there was room for fewer than two snap studs, so glue the halves together.' : 'Torso halves: there was room for fewer than two locating pegs, so line the halves up by eye when gluing.');
      delete parts.Torso; parts['Torso front'] = front; parts['Torso back'] = back; nodeOf['Torso front'] = nodeOf['Torso back'] = 'Torso'; studs = z ? spots.length : 0;
    }
    /** Where a sleeve ends and a slimmer hand comes out of it. The best place to part a hand: the seam is the edge of the cuff, and the thick cuff has room for a strong peg. */
    function cuffEdge(m, E, W, level) {
      if (!level) { // a hem is seldom square to the arm, so try tilting the cut until the step from cloth to skin is sharpest
        const n0 = V.norm(V.sub(W, E)), x = V.norm(V.cross(Math.abs(n0[2]) < 0.9 ? [0, 0, 1] : [0, 1, 0], n0)), y = V.cross(n0, x), R0 = 14, ball0 = T(and(m, T(T(Manifold.sphere(R0, 24)).translate(V.add(W, V.mul(n0, 2)))))), go = (a, b) => { const n = V.norm(V.add(n0, V.add(V.mul(x, Math.tan(a * RAD)), V.mul(y, Math.tan(b * RAD))))), e = cuffEdge(ball0, V.sub(W, n), W, true); return e && e.hem.free > 1.9 && { a, b, e, s: e.hem.step - 0.004 * Math.hypot(a, b) }; };
        let top = go(0, 0); for (const h of [10, 5, 2.5]) { const c = top || { a: 0, b: 0 }; for (const [i, j] of [[1, 0], [-1, 0], [0, 1], [0, -1], [1, 1], [-1, 1], [1, -1], [-1, -1]]) { const q = go(c.a + i * h, c.b + j * h); if (q && Math.hypot(q.a, q.b) < 24 && (!top || q.s > top.s + 0.004)) top = q; } }
        return top ? top.e : cuffEdge(m, E, W, true); }
      const n = V.norm(V.sub(W, E)), x = V.norm(V.cross(Math.abs(n[2]) < 0.9 ? [0, 0, 1] : [0, 1, 0], n)), y = V.cross(n, x), row = (a, o) => [a[0], a[1], a[2], -V.dot(a, o)], A = [row(x, W), row(y, W), row(n, W)], back = [0, 1, 2, 3].flatMap(c => [A[0][c], A[1][c], A[2][c], c === 3 ? 1 : 0]);
      const flat = T(m.transform(back)), list = []; for (let z = -3; z <= 10; z += 0.25) { const c = T(flat.slice(z)); if (c.isEmpty()) break; list.push({ z, c, a: c.area() }); }
      // the sharpest step down in thickness within a millimetre
      let best = null; for (let i = 6; i + 5 < list.length; i++) { const up = Math.max(...list.slice(i - 5, i + 1).map(q => q.a)), low = list[i + 4].a, step = (list[i].a - low) / up; if (list[i].a > 0.85 * up && low > 1.5 && list[i].z < 8.5 && step > 0.13 && (!best || step > best.step)) best = { step, i }; } if (!best) return null;
      // the peg goes where the most sleeve is left all round it, over its whole depth
      const z0 = list[best.i].z - 0.4; const segs = [0, 1.2, 2.4, 3.6].flatMap(q => T(flat.slice(z0 - q)).toPolygons().flatMap(p => p.map((v, i) => [v, p[(i + 1) % p.length]])));
      const free2 = c => { let d = 99; for (const [a, b] of segs) { const ux = b[0] - a[0], uy = b[1] - a[1], t = clamp(((c[0] - a[0]) * ux + (c[1] - a[1]) * uy) / (ux * ux + uy * uy || 1), 0, 1); d = Math.min(d, Math.hypot(a[0] + t * ux - c[0], a[1] + t * uy - c[1])); } return d; };
      let spot = [0, 0], far2 = free2(spot); for (let h = 0.8; h > 0.02; h /= 2) for (let go = true, n2 = 0; go && n2 < 12; n2++) { go = false; for (let k = 0; k < 8; k++) { const c = [spot[0] + h * Math.cos(k * Math.PI / 4), spot[1] + h * Math.sin(k * Math.PI / 4)]; if (!inside(m, V.add(V.add(W, V.mul(n, z0)), V.add(V.mul(x, c[0]), V.mul(y, c[1]))))) continue; const d = free2(c); if (d > far2 + 1e-4) { far2 = d; spot = c; go = true; } } }
      const p = V.add(V.add(W, V.mul(n, z0)), V.add(V.mul(x, spot[0]), V.mul(y, spot[1]))), off = [-spot[0], -spot[1]], at = z0; let deep = 0.6, r = 0;
      let li = best.i + 3; while (li + 1 < Math.min(best.i + 10, list.length) && list[li].a - list[li + 1].a > 0.012 * list[li].a) li++; const under = T(list[li].c.translate(off)); for (const q of under.toPolygons()) for (const v of q) r = Math.max(r, Math.hypot(...v)); for (let k = best.i; k < best.i + 5; k++) if (list[k].a > 1.12 * list[best.i + 5].a) deep = list[k].z - at + 0.25;
      return { p, n, hem: { r: r + 0.05, under, deep: Math.min(deep, 2.4), axes: [x, y], back, at, off, low: list[li].z, step: best.step, free: far2 } };
    }
    /** The top of a shoe, where a slimmer sock or leg comes out of it. */
    /** A wrist or ankle with no cuff or shoe: cut straight across at W, with the middle of the limb there. n points from E to W. */
    function bareEdge(m, E, W) {
      const n = V.norm(V.sub(W, E)), q = centreIn(m, W, n), x = V.norm(V.cross(Math.abs(n[2]) < 0.9 ? [0, 0, 1] : [0, 1, 0], n)), y = V.cross(n, x), row = a => [a[0], a[1], a[2], -V.dot(a, q)], A = [row(x), row(y), row(n)], back = [0, 1, 2, 3].flatMap(c => [A[0][c], A[1][c], A[2][c], c === 3 ? 1 : 0]);
      const all = T(T(m.transform(back)).slice(0)).decompose().map(T).filter(c => { const b = c.bounds(); return b.min[0] < 0 && b.max[0] > 0 && b.min[1] < 0 && b.max[1] > 0; }).sort((a, b) => b.area() - a.area()); if (!all.length) return null;
      return { p: q, n, hem: { bare: true, under: all[0], axes: [x, y], back, at: 0, off: [0, 0], low: 0 } };
    }
    function shoeEdge(m, A) { const W = [A[0], A[1], Math.max(A[2] - 6, 4)]; if (!inside(m, W)) return null; const e = cuffEdge(m, V.sub(W, [0, 0, 5]), W, true); if (e) { const hi = T(T(T(m.transform(e.hem.back)).slice(e.hem.low + 2.5)).translate(e.hem.off)); const both = T(e.hem.under.intersect(T(hi.offset(0.35, 'Round')))); if (!both.isEmpty()) e.hem.sock = both; } return e; }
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
    if (type === 'tucked') { on.neck = true; const ring = (r0, r1, z0, z1, lean) => T(T(Manifold.cylinder(z1 - z0, r0, r1, 96)).translate([0, lean, z0])); const m = Manifold.union([hull([[[-15, 0, 0], 6], [[15, 0, 0], 6], [[-6, 0, 7], 6], [[6, 0, 7], 6]]), ring(4.6, 4.6, 5, 26, 0), hull([[[0, -1, 30], 8], [[0, 0, 37], 8.4]]), minus(ring(8.2, 7, 8, 19, 0), ring(6.4, 5.4, 12, 20, 0))]); pool = []; return build(m, { neck: [0, 0, 20], waist: [0, 0, -20] }, { ...cfg, on, tall: 100, types: { neck: 'tucked' } }); }
    if (type === 'swing') { const S = [8, 0, 30], E = [10, 0, 6]; on.shoulder = true; const m = Manifold.union([hull([[[0, -18, 33], 10], [[0, 18, 33], 10], [[0, -14, 27], 9], [[0, 14, 27], 9]]), hull([[S, 8], [[9.5, 0, 14], 5]]), hull([[[9.5, 0, 14], 5], [E, 4.4], [[10, 0, -4], 4.2]])]); pool = []; return build(m, { neck: [0, 0, 60], waist: [0, 0, 0], shoulderL: S, elbowL: E, wristL: [10, 0, -2], hipL: S, hipR: S }, { ...cfg, on, kind: 'four', sides: ['L'], types: {} }); }
    if (type === 'disc' || type === 'shoulder-ball') { const S = [15, 0, 30], E = [18, 0, 6]; on.shoulder = true; const m = Manifold.union([hull([[[-3, 0, 12], 7], [[4, 0, 12], 7], [[-3, 0, 29], 7], [[5, 0, 29], 7]]), hull([[S, 6], [E, 4.8]])]); pool = []; return build(m, { neck: [0, 0, 60], waist: [0, 0, 0], shoulderL: S, elbowL: E, wristL: [20, 0, -10] }, { ...cfg, on, sides: ['L'], types: { shoulderL: type === 'disc' ? 'disc' : 'ball' } }); }
    if (type === 'barbell' || type === 'tbar' || type === 'axle' || type === 'tdisc' || type === 'hip-ball') { on.hip = true; const X = type === 'hip-ball' ? 9 : 7, leg = q => hull([[[q * X, 0, 22], 6.6], [[q * (X + 0.6), 0, 0], 5.6]]), m = Manifold.union([hull([[[-6, 0, 38], 7], [[6, 0, 38], 7], [[-7, 0, 24], 6.8], [[7, 0, 24], 6.8]]), leg(1), leg(-1)]); pool = []; return build(m, { neck: [0, 0, 60], waist: [0, 0, 50], hipL: [X, 0, 22], hipR: [-X, 0, 22], kneeL: [X + 0.6, 0, 0], kneeR: [-X - 0.6, 0, 0], ankleL: [X + 0.6, 0, -30], ankleR: [-X - 0.6, 0, -30], shoulderL: [0, 0, 99], shoulderR: [0, 0, 99] }, { ...cfg, on, torso: 'whole', types: { hipL: type === 'hip-ball' ? 'ball' : type } }); }
    const bend = type === 'hinge', mid = type === 'ridge'; on[bend ? 'elbow' : mid ? 'bicep' : 'wrist'] = true; const m = Manifold.union([hull([[[0, 0, -15], 5], [[0, 0, 15], 5]])]); pool = [];
    return build(m, { shoulderL: [0, 0, 20], elbowL: [0, 0, bend ? 0 : mid ? -20 : 20], wristL: [0, 0, bend ? -20 : mid ? -40 : 0], neck: [0, 0, 0], waist: [0, 0, 0] }, { on, limb: true, sides: ['L'], types: { [mid ? 'bicepL' : 'wristL']: type } });
  }

  /** Build one recorded joint on a plain limb at its recorded size, and measure the result. */
  function testSample(kind, j, base) {
    const peg = kind === 'peg', bore = peg ? 0 : j.hole, collar = clamp(peg ? 0 : j.wall, 1.2, 4), R = peg ? Math.max(j.d / 2 + 0.9 + base.gap + 1.6, 4.5) : Math.max(bore / 2 + collar, 4.5, bore * 1.2), L = Math.max(24, R * 5);
    const ball = z => T(T(Manifold.sphere(R, 64)).translate([0, 0, z])), solid = T(Manifold.hull([ball(-L), ball(L)])), on = {};
    for (const k in DEFAULTS.on) on[k] = k === (peg ? 'wrist' : 'elbow');
    const points = { shoulderL: [0, 0, L], elbowL: [0, 0, peg ? L / 2 : 0], wristL: [0, 0, peg ? 0 : -L], neck: [0, 0, 0], waist: [0, 0, 0] };
    const keepSolid = Manifold.union([solid]); // build() clears the working set
    const b = build(keepSolid, points, { ...base, fix: 'rods', on, limb: true, exactGap: base.gap, sides: ['L'], soft: 0, ...(peg ? { neck: j.d / 2, types: { wristL: 'collar' } } : { rod: Math.max(j.pin, 0.5), bore, elbowBend: 90 }) });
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

  // ------------------------------------------------------------------ parts that already have joints: cleaned, never re-cut
  /** Closes small holes and takes out bad faces, without moving anything else. */
  function heal(P, F) {
    const nv0 = P.length / 3; let fixed = 0, holes = 0;
    const scan = F => { const k = new Float64Array(F.length), S = 2 ** 23; for (let i = 0; i < F.length; i++) { const a = F[i], b = F[i % 3 === 2 ? i - 2 : i + 1]; k[i] = (a < b ? a * S + b : b * S + a) * 2 + (a < b ? 0 : 1); } const q = k.slice().sort(), bad = new Set(), open = new Set(); for (let i = 0; i < q.length;) { const e = Math.floor(q[i] / 2); let j = i, up = 0; while (j < q.length && Math.floor(q[j] / 2) === e) { up += q[j] % 2 ? -1 : 1; j++; } if (j - i === 1) open.add(e); else if (j - i > 2 || up) bad.add(e); i = j; } return { k, bad, open }; };
    let r = scan(F); for (let pass = 0; pass < 10; pass++) { const from = new Map(), pin = new Set(); for (let i = 0; i < F.length; i++) if (r.open.has(Math.floor(r.k[i] / 2))) { if (from.has(F[i])) pin.add(F[i]); from.set(F[i], 1); } if (!r.bad.size && !pin.size) break;
      let w = 0; const out = new Uint32Array(F.length); for (let i = 0; i < F.length; i += 3) { const drop = [0, 1, 2].some(j => r.bad.has(Math.floor(r.k[i + j] / 2)) || pin.has(F[i + j])); if (drop) { fixed++; continue; } out[w++] = F[i]; out[w++] = F[i + 1]; out[w++] = F[i + 2]; } F = out.slice(0, w); r = scan(F); }
    if (r.open.size) { const next = new Map(); for (let i = 0; i < F.length; i++) if (r.open.has(Math.floor(r.k[i] / 2))) next.set(F[i % 3 === 2 ? i - 2 : i + 1], F[i]); const add = [], more = [], seen = new Set();
      for (const s of next.keys()) { if (seen.has(s)) continue; const loop = []; let q = s; while (q !== undefined && !seen.has(q)) { seen.add(q); loop.push(q); q = next.get(q); } if (loop.length < 3) continue; holes++; if (loop.length === 3) { add.push(...loop); continue; } const c = [0, 0, 0]; for (const v of loop) for (let k = 0; k < 3; k++) c[k] += P[3 * v + k] / loop.length; const id = nv0 + more.length / 3; more.push(...c); loop.forEach((v, i) => add.push(v, loop[(i + 1) % loop.length], id)); }
      const A = new Uint32Array(F.length + add.length); A.set(F); A.set(add, F.length); F = A; if (more.length) { const Q = new Float32Array(P.length + more.length); Q.set(P); Q.set(more, P.length); P = Q; } }
    return { P, F, fixed, holes };
  }
  /** One finished part: welded, healed, freed of loose specks and made lighter. The shape stays within about 0.01 mm, so the joints fit as before. */
  function cleanPart(pos, say) {
    const w = weld(pos), given = pos.length / 9, notes = []; say?.('Closing holes'); const h = heal(w.verts, w.tris); let m = null, bits = 0;
    const d = h.F.length / 3 > 250000 ? decimate(h.P, h.F, 200000, 0.006, say) : { verts: h.P, tris: h.F }; m = tryManifold(d.verts, d.tris) || (d.verts === h.P ? null : tryManifold(h.P, h.F));
    if (m && m.volume() < 0) { m.delete(); const F = h.F.slice(); for (let i = 0; i < F.length; i += 3) [F[i], F[i + 1]] = [F[i + 1], F[i]]; m = tryManifold(h.P, F); notes.push('it was inside out, and was turned the right way'); }
    if (!m) return { ok: false, notes: ['its surface is too broken to mend without changing the shape, so it was left as it is'] };
    const l = m.decompose(); if (l.length > 1) { const big = Math.max(...l.map(x => Math.abs(x.volume()))), keep = l.filter(x => Math.abs(x.volume()) > Math.max(0.02, 0.0005 * big)); bits = l.length - keep.length; const t = keep.length > 1 ? keep.every(x => x.volume() > 0) ? Manifold.union(keep) : null : keep[0]; if (bits && !t) bits = 0; if (bits) { m.delete(); m = t.translate([0, 0, 0]); } if (keep.length > 1) notes.push(`${keep.length} separate pieces are in this file`); l.forEach(x => x.delete()); }
    if (h.holes) notes.push(`${h.holes} small ${h.holes === 1 ? 'hole was' : 'holes were'} closed`); if (bits) notes.push(`${bits} loose ${bits === 1 ? 'speck was' : 'specks were'} removed`); if (m.numTri() < 0.9 * given) notes.push(`${given.toLocaleString('en')} triangles became ${m.numTri().toLocaleString('en')}`); if (!notes.length) notes.push('it was already clean');
    const mesh = meshOf(m); m.delete(); return { ok: true, notes, mesh };
  }
  /** Adds locator pins to two finished body halves. Their flat faces are matched up first, so the halves can lie anywhere on the print bed. Old shallow bumps and dimples are used as the places for the pins. */
  function locatorPins(front, back, o = {}, say) {
    const from = q => T(new Manifold(new Mesh({ numProp: 3, vertProperties: q.pos, triVerts: q.idx }))), acc = o.accuracy ?? 0.05, slack = Math.max(0.08, acc * 1.6 + 0.02);
    const seam = (q, want) => { // the biggest flat face
      const n = q.idx.length / 3, N = new Float32Array(3 * n), A = new Float32Array(n), bins = new Map(), P = q.pos, I = q.idx; for (let i = 0; i < n; i++) { const a = 3 * I[3 * i], b = 3 * I[3 * i + 1], c = 3 * I[3 * i + 2], x = V.cross([P[b] - P[a], P[b + 1] - P[a + 1], P[b + 2] - P[a + 2]], [P[c] - P[a], P[c + 1] - P[a + 1], P[c + 2] - P[a + 2]]), l = V.len(x); A[i] = l / 2; if (!l) continue; for (let k = 0; k < 3; k++) N[3 * i + k] = x[k] / l; if (want && V.dot(want, x) < 0.97 * l) continue; const key = [0, 1, 2].map(k => Math.round(N[3 * i + k] * 30)).join(); bins.set(key, (bins.get(key) || 0) + A[i]); }
      let best = null; for (const [key] of [...bins].sort((a, b) => b[1] - a[1]).slice(0, 12)) { let d = V.norm(key.split(',').map(Number)), at = 0, area = 0; for (const [cs, w] of [[0.9985, 0.3], [0.9998, 0.1], [0.9999, 0.03]]) { const H = new Map(); for (let i = 0; i < n; i++) if (N[3 * i] * d[0] + N[3 * i + 1] * d[1] + N[3 * i + 2] * d[2] > cs) { const v = 3 * I[3 * i], h = Math.round((P[v] * d[0] + P[v + 1] * d[1] + P[v + 2] * d[2]) / w), t = H.get(h) || [0, 0, 0, 0, 0]; t[0] += A[i]; for (let k = 0; k < 3; k++) t[1 + k] += A[i] * N[3 * i + k]; t[4] += A[i] * (P[v] * d[0] + P[v + 1] * d[1] + P[v + 2] * d[2]); H.set(h, t); } const t = [...H.values()].sort((a, b) => b[0] - a[0])[0]; if (!t) break; area = t[0]; at = t[4] / t[0]; const e = V.norm([t[1], t[2], t[3]]); at = at * 1; d = cs < 0.9999 ? e : d; }
        if (!best || area > best.area) best = { d, at, area }; } return best; };
    say?.('Matching the two halves'); const f = seam(front); const b = f && seam(back, V.mul(f.d, -1)); if (!b || Math.min(f.area, b.area) < 5) throw new Error('no matching flat faces were found on the two halves. They have to face each other, as they would on the finished body');
    // work in a frame where the seam is flat and +z points out of the front half's flat face
    const z = f.d, x = V.norm(V.cross(Math.abs(z[2]) < 0.9 ? [0, 0, 1] : [0, 1, 0], z)), y = V.cross(z, x), flat = h => [x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0, 0, 0, -h, 1], up = (h, t) => [...x, 0, ...y, 0, ...z, 0, ...V.add(V.mul(z, h), V.add(V.mul(x, -t[0]), V.mul(y, -t[1]))), 1];
    const A = from(front), B0 = from(back); let Fm = A.transform(flat(f.at)), Bm = B0.transform(flat(-b.at)); const sf = T(Fm.slice(-0.08)), sb = T(Bm.slice(0.08)), bf = sf.bounds(), bb = sb.bounds(); let sh = [0, 1].map(k => (bf.min[k] + bf.max[k] - bb.min[k] - bb.max[k]) / 2); const over = c => { const m = sb.translate(c), q = sf.intersect(m), a = q.area(); m.delete(); q.delete(); return a; }; let top = over(sh);
    for (let h = 1; h > 0.004; h /= 2) for (let go = true, k = 0; go && k < 30; k++) { go = false; for (let i = 0; i < 8; i++) { const c = [sh[0] + h * Math.cos(i * Math.PI / 4), sh[1] + h * Math.sin(i * Math.PI / 4)], a = over(c); if (a > top + 1e-6) { top = a; sh = c; go = true; } } }
    if (top < 0.75 * Math.min(sf.area(), sb.area())) throw new Error('the two halves do not have the same outline, so they could not be matched'); { const m = Bm; Bm = m.translate([...sh, 0]); m.delete(); } const sb2 = T(sb.translate(sh)), both = T(sf.intersect(sb2));
    // where the pins go: old dimples first, then the widest places that are left
    const dimples = (cs, other) => cs.toPolygons().map(p => { let a = 0, cx = 0, cy = 0, l = 0; p.forEach((v, i) => { const q = p[(i + 1) % p.length], c = v[0] * q[1] - q[0] * v[1]; a += c / 2; cx += (v[0] + q[0]) * c; cy += (v[1] + q[1]) * c; l += Math.hypot(q[0] - v[0], q[1] - v[1]); }); return { a: -a, c: [cx / (6 * a), cy / (6 * a)], round: 4 * Math.PI * Math.abs(a) / (l * l) }; }).filter(q => q.a > 0.5 && q.a < 9 && q.round > 0.8 && T(T(CrossSection.circle(0.3, 12)).translate(q.c)).intersect(other).area() > 0.2);
    const df = dimples(sf, sb2), db = dimples(sb2, sf), pinsOnBack = df.length >= db.length, spots = (pinsOnBack ? df : db).map(q => ({ c: q.c, r0: Math.sqrt(q.a / Math.PI), old: true }));
    const bump = (c, r, a, b2, tip) => T(T(tip ? U(T(Manifold.cylinder(b2 - a - tip, r, r, 48)), T(T(Manifold.cylinder(tip, r, r - 0.3, 48)).translate([0, 0, b2 - a - tip]))) : T(Manifold.cylinder(b2 - a, r, r, 48))).translate([...c, a]));
    // everything below is written for pins on the back (z from 0 down into the front); the other way round the parts are mirrored in name only
    const into = pinsOnBack ? -1 : 1, hole = pinsOnBack ? Fm : Bm, peg = pinsOnBack ? Bm : Fm, rod2 = (c, r, a, b2, tip) => into > 0 ? bump(c, r, a, b2, tip) : T(bump([0, 0], r, a, b2, tip).transform([1, 0, 0, 0, 0, -1, 0, 0, 0, 0, -1, 0, c[0], c[1], 0, 1]));
    const depth = (m, c, r, want, old, sgn) => { const box = T(T(Manifold.cube([9, 9, 16], true)).translate([...c, 0])), air = T(minus(box, m).trimByPlane([0, 0, sgn], 0.75)), clear = old ? minus(air, sgn === into ? rod2(c, old + 0.25, -2, 1.9) : rod2(c, old + 0.25, -1.9, 2)) : air; for (let L = want; L >= 1; L -= 0.1) { const t = sgn === into ? rod2(c, r + slack, 0.8, L + 0.25) : rod2(c, r, -L, -0.78); if (L + 0.25 > 0.9 && t.minGap(clear, 1) >= (r > 0.7 ? 0.5 : 0.3)) return Math.round(L * 10) / 10; } return 0; };
    say?.('Placing the locator pins'); const done = []; const fit = (c, old) => { for (const r of [0.75, 0.6, 0.5]) { const room = T(T(CrossSection.circle(r + slack + 0.28, 32)).translate(c)), flatA = old ? T(both.add(T(T(CrossSection.circle(old + 0.3, 32)).translate(c)))) : both; if (minusArea(room, flatA) > 0.02) continue; const L = depth(hole, c, r, 3.5, old, into), q = depth(peg, c, r, 1.6, old, -into); if (L >= 1.3 && q >= 1) { done.push({ c, r, L, q }); return true; } } return false; };
    const minusArea = (a, b2) => T(a.subtract(b2)).area();
    for (const s of spots) fit(s.c, s.r0); const apart = c => Math.min(99, ...done.map(d => Math.hypot(d.c[0] - c[0], d.c[1] - c[1])), ...spots.map(d => Math.hypot(d.c[0] - c[0], d.c[1] - c[1])));
    const cand = [1.15, 0.95].flatMap(r => T(both.offset(-r, 'Round')).toPolygons().flat()); let tries = 0; while (done.length < 8 && cand.length && tries++ < 40) { let bi = 0, bd = -1; cand.forEach((c, i) => { const d = done.length || spots.length ? apart(c) : 50 + c[1]; if (d > bd) { bd = d; bi = i; } }); const c = cand.splice(bi, 1)[0]; if (bd < 4.5) break; fit(c, 0); }
    if (done.length < 2) throw new Error('there is not enough solid edge on the two halves for locator pins');
    for (const d of done) { const h = rod2(d.c, d.r + slack, -0.5, d.L + 0.25), p = rod2(d.c, d.r, -d.q, d.L, 0.4); if (pinsOnBack) { const m = Fm.subtract(h), n = Bm.add(p); Fm.delete(); Bm.delete(); Fm = m; Bm = n; } else { const m = Bm.subtract(h), n = Fm.add(p); Fm.delete(); Bm.delete(); Bm = m; Fm = n; } }
    // does it close? the old bumps may have been touching already, so only what the pins add counts
    let hit = 0; for (let t = 0.3; t <= 4; t += 0.4) hit = Math.max(hit, and(T(Fm.translate([0, 0, -t])), Bm).volume());
    const out = { front: meshOf(T(Fm.transform(up(f.at, [0, 0])))), back: meshOf(T(Bm.transform(up(-b.at, sh)))), pins: done.map(d => ({ wide: r1(2 * d.r), long: d.L })), on: pinsOnBack ? 'back' : 'front', hit: r2(hit) }; Fm.delete(); Bm.delete(); flush([]); return out;
  }

  // ------------------------------------------------------------------ soft clothing: a kilt, belt, sporran, coat or bag, printed separately and put on the finished figure
  /** Brings in one garment. If it was saved in the same place as the sculpt it stays there; otherwise it is sized and set near where its name says it goes. */
  function loadWear(pos, name, body, G, place, say) {
    const lo = [1e9, 1e9, 1e9], hi = [-1e9, -1e9, -1e9]; for (let i = 0; i < pos.length; i++) { const k = i % 3; lo[k] = Math.min(lo[k], pos[i]); hi[k] = Math.max(hi[k], pos[i]); }
    const H = body.boundingBox().max[2], ext = lo.map((v, k) => hi[k] - v), notes = []; let m, fixed = false;
    if (place) { const map = place.up === 2 ? p => p : place.up === 1 ? ([x, y, z]) => [x, -z, y] : ([x, y, z]) => [-z, y, x], a = map(lo), b = map(hi), q = [0, 1, 2].map(k => (Math.min(a[k], b[k]) - place.c[k]) * place.s), r = [0, 1, 2].map(k => (Math.max(a[k], b[k]) - place.c[k]) * place.s), size = Math.max(...r.map((v, k) => v - q[k])); fixed = size > 0.03 * H && size < 0.9 * H && Math.abs(q[0] + r[0]) < 0.4 * H && Math.abs(q[1] + r[1]) < 0.4 * H && q[2] > -0.05 * H && r[2] < 1.1 * H;
      if (fixed) { const l = load(pos, { up: place.up, height: ext[place.up === 2 ? 2 : place.up === 1 ? 1 : 0] * place.s }, say); m = T(l.solid).translate([(q[0] + r[0]) / 2, (q[1] + r[1]) / 2, q[2]]); notes.push(...l.notes); } }
    if (!m) {
      const l = load(pos, { up: 2, height: 100 }, say), b = l.solid.boundingBox(), w = [0, 1, 2].map(k => b.max[k] - b.min[k]), z = G.waist[2], ring = T(body.slice(z - 0.02 * H)).toPolygons().filter(p => p.some(v => Math.abs(v[0] - G.waist[0]) < 0.05 * H)).flat(), wide = Math.max(...ring.map(v => v[0])) - Math.min(...ring.map(v => v[0])), front = Math.min(...ring.map(v => v[1])); notes.push(...l.notes);
      const kind = /kilt|skirt|coat|dress|robe|cloak/i.test(name) ? 'skirt' : /sporr?[aio]n|pouch|purse|bag/i.test(name) ? 'pouch' : /belt|strap/i.test(name) ? 'belt' : 'skirt';
      if (kind === 'pouch') { const k = 0.1 * H / w[2]; m = T(T(l.solid).scale(k)).translate([G.waist[0], front - 0.45 * w[1] * k - 1.2, z - 0.15 * H]); }
      else { const top = kind === 'belt' ? w[0] : (() => { const c = T(l.solid.slice(b.max[2] - 0.04 * w[2])), q = c.isEmpty() ? null : c.bounds(); return q ? q.max[0] - q.min[0] : w[0]; })(), k = (wide + 2.6) / top, c = T(l.solid.slice(b.max[2] - (kind === 'belt' ? 0.5 : 0.04) * w[2])), q = c.isEmpty() ? null : c.bounds(), mid = q ? (q.min[1] + q.max[1]) / 2 : 0, back = Math.max(...ring.map(v => v[1])); m = T(T(l.solid).scale(k)).translate([G.waist[0], (front + back) / 2 - mid * k, z - w[2] * k]); if (kind === 'skirt') m = settleWear(m, body, 0.15); }
      notes.push('It was not saved in the same place as the sculpt, so it was sized and placed by eye. Move it if it needs it.');
    }
    flush([body, m]); return { solid: m, notes, fixed };
  }
  const TAU = 2 * Math.PI;
  /** How far the body pokes through a garment that goes round it, all the way round and from bottom to top. null if it does not go round the body. */
  function squeeze(m, body, gap) {
    const A = 120, b = m.boundingBox(), lo = b.min[2] + 0.15, hi = b.max[2] - 0.15, R = Math.max(2, Math.min(60, Math.round(hi - lo))) + 1, zs = Array.from({ length: R }, (_, i) => lo + (hi - lo) * i / (R - 1)); let c = null; const rows = [];
    const reach = (ps, far) => { const r = new Float64Array(A).fill(far ? -1 : 1e9); for (const p of ps) for (let i = 0; i < p.length; i++) { const x0 = p[i][0] - c[0], y0 = p[i][1] - c[1], q = p[(i + 1) % p.length], x1 = q[0] - c[0], y1 = q[1] - c[1]; let a = Math.atan2(y0, x0) / TAU * A, d = Math.atan2(x0 * y1 - y0 * x1, x0 * x1 + y0 * y1) / TAU * A; const from = Math.ceil(Math.min(a, a + d)), to = Math.floor(Math.max(a, a + d)); for (let k = from; k <= to; k++) { const u = k / A * TAU, ux = Math.cos(u), uy = Math.sin(u), den = (x1 - x0) * uy - (y1 - y0) * ux; if (Math.abs(den) < 1e-9) continue; const t = (x0 * (y1 - y0) * -1 + y0 * (x1 - x0)) / den, j = ((k % A) + A) % A; if (t > 0) r[j] = far ? Math.max(r[j], t) : Math.min(r[j], t); } } return r; };
    const mid = T(m.slice((lo + hi) / 2)).toPolygons().flat(); if (!mid.length) return null; const box = p => [0, 1].map(k => [Math.min(...p.map(v => v[k])), Math.max(...p.map(v => v[k]))]), mb = box(mid); c = mb.map(v => (v[0] + v[1]) / 2);
    for (const z of zs) {
      const g = T(m.slice(z)).toPolygons(), all = g.flat(); if (!all.length) { rows.push(null); continue; } const inner = reach(g, false), gb = box(all);
      const near = T(body.slice(z)).toPolygons().filter(p => { const q = box(p), x = (q[0][0] + q[0][1]) / 2, y = (q[1][0] + q[1][1]) / 2; return x > gb[0][0] && x < gb[0][1] && y > gb[1][0] && y < gb[1][1]; }), outer = reach(near, true);
      rows.push([...inner].map((v, i) => v > 1e8 || outer[i] < 0 ? null : outer[i] + gap - v));
    }
    const some = rows.filter(Boolean); if (!some.length || some.filter(r => r.filter(v => v !== null).length > 0.7 * A).length < 0.5 * some.length) return null;
    return { A, R, c, lo, hi, rows };
  }
  /** Eases a garment outwards, skin and all, where the body is wider than it. Nothing is cut away, so belts, buckles and pleats stay whole. */
  function ease(m, body, gap) {
    let most = 0;
    for (let go = 0; go < 3; go++) {
      const q = squeeze(m, body, gap); if (!q) return { m, most }; const { A, R, c, lo, hi } = q, need = q.rows.map(r => Array.from({ length: A }, (_, i) => r && r[i] !== null ? Math.max(0, Math.min(r[i], 6)) : 0)), top = Math.max(...need.flat()); if (top < 0.03) break; most = Math.max(most, top);
      const at = (g, i, j) => g[Math.max(0, Math.min(R - 1, i))][((j % A) + A) % A];
      let g = need.map((r, i) => r.map((_, j) => { let v = 0; for (let a = -2; a <= 2; a++) for (let b = -6; b <= 6; b++) v = Math.max(v, at(need, i + a, j + b)); return v; }));
      for (let i = R - 2; i >= 0; i--) for (let j = 0; j < A; j++) g[i][j] = Math.max(g[i][j], g[i + 1][j] * 0.985); // cloth hangs from its widest place
      for (let k = 0; k < 2; k++) { const f = g; g = f.map((r, i) => r.map((_, j) => { let v = 0; for (let a = -1; a <= 1; a++) for (let b = -3; b <= 3; b++) v += at(f, i + a, j + b); return v / 21; })); }
      m = T(T(m.refineToLength(1.2)).warp(v => { const x = v[0] - c[0], y = v[1] - c[1], r = Math.hypot(x, y); if (r < 1e-6) return; const u = Math.max(0, Math.min(R - 1.0001, (v[2] - lo) / (hi - lo) * (R - 1))), i = Math.floor(u), f = u - i, w = Math.atan2(y, x) / TAU * A, j = Math.floor(w), h = w - j, d = (1 - f) * ((1 - h) * at(g, i, j) + h * at(g, i, j + 1)) + f * ((1 - h) * at(g, i + 1, j) + h * at(g, i + 1, j + 1)); v[0] += x / r * d; v[1] += y / r * d; }));
    }
    return { m, most };
  }
  /** The sideways move that leaves a garment pressing on the body as little as possible. */
  function settleWear(m, body, gap) {
    const q = squeeze(m, body, gap); if (!q) return m; let best = [1e18, 0, 0]; const cs = Array.from({ length: q.A }, (_, i) => [Math.cos(i / q.A * TAU), Math.sin(i / q.A * TAU)]);
    for (let x = -3; x <= 3.01; x += 0.25) for (let y = -3; y <= 3.01; y += 0.25) { let s = 0.002 * (x * x + y * y); for (const r of q.rows) if (r) for (let i = 0; i < q.A; i++) if (r[i] !== null) { const v = r[i] - x * cs[i][0] - y * cs[i][1]; if (v > 0) s += v * v; } if (s < best[0]) best = [s, x, y]; }
    return T(m.translate([best[1], best[2], 0]));
  }
  const moveWear = (m, f = {}) => { const b = m.boundingBox(), c = [0, 1, 2].map(k => (b.min[k] + b.max[k]) / 2), k = (f.size || 100) / 100; return T(T(T(T(m.translate(V.mul(c, -1))).scale(k)).rotate([0, 0, f.turn || 0])).translate(V.add(c, [f.x || 0, f.y || 0, f.z || 0]))); };

  /** Joins the garments into one soft piece, clears the body out of them, and hollows a solid skirt so the legs can move. */
  function fitWear(body, list, G, cfg = {}, say) {
    say?.('Fitting the clothing'); const H = body.boundingBox().max[2], gap = cfg.gap ?? 0.15, wall = cfg.wall ?? 1.1, warn = [], out = []; let items = list.map(q => ({ name: q.name, m: moveWear(q.solid, q.fit) })).sort((a, b) => b.m.volume() - a.m.volume());
    // a kilt that was modelled solid is opened up from below
    items = items.map(q => { const b = q.m.boundingBox(), z = b.min[2] + 0.3 * (b.max[2] - b.min[2]), y = (b.min[1] + b.max[1]) / 2; if (b.max[2] - b.min[2] < 0.12 * H || b.max[0] - b.min[0] < 0.14 * H || !inside(q.m, [0.011, y, z]) || inside(body, [0.011, y, z])) return q; const core = insideSpace(q.m, wall); if (!core) return q; warn.push(`${q.name} was solid, so it was hollowed from below with a ${wall} mm wall.`); return { ...q, m: minus(q.m, ...[0, 1, 2, 3].map(i => T(core.translate([0, 0, -i * wall * 0.8])))) }; });
    const near = m => { const b = m.boundingBox(); return T(T(and(body, T(T(Manifold.cube(b.max.map((v, k) => v - b.min[k] + 2))).translate(b.min.map(v => v - 1)))).simplify(0.03))); };
    const groups = []; for (const q of items) {
      let hit = cfg.join === false ? null : groups[0], m = q.m;
      if (hit) { const touch = x => and(x, hit.m).volume() > 0.4; if (!touch(m)) { const b = m.boundingBox(), c = [(b.min[0] + b.max[0]) / 2, (b.min[1] + b.max[1]) / 2, 0], h = hit.m.boundingBox(), to = V.norm(V.sub([(h.min[0] + h.max[0]) / 2, (h.min[1] + h.max[1]) / 2, 0], c)); let ok = false; for (let d = 0.2; d <= 5; d += 0.2) { const x = T(m.translate(V.mul(to, d))); if (touch(x)) { m = T(m.translate(V.mul(to, d + 0.3))); ok = true; warn.push(`${q.name} was moved ${r1(d + 0.3)} mm so that it joins on.`); break; } } if (!ok) { hit = null; warn.push(`${q.name} does not reach the other clothing, so it is a separate piece. Move it closer to join it.`); } } }
      if (hit) { hit.m = U(hit.m, m); hit.names.push(q.name); } else groups.push({ m, names: [q.name] });
    }
    for (const q of groups) {
      const eased = ease(q.m, body, gap + 0.05); q.m = eased.m; if (eased.most > 3) warn.push(`${q.names[0]} was up to ${r1(eased.most)} mm too tight, so it was eased outwards. Making it a little bigger may look better.`);
      const n = near(q.m), h = gap * 0.7, fat = [[0, 0, 0], [gap, 0, 0], [-gap, 0, 0], [0, gap, 0], [0, -gap, 0], [h, h, 0], [-h, h, 0], [h, -h, 0], [-h, -h, 0], [0, 0, gap], [0, 0, -gap]].map(v => T(n.translate(v))); let m = minus(q.m, ...fat);
      const bits = m.decompose().map(T).sort((a, b) => b.volume() - a.volume()); if (!bits.length) { warn.push(`${q.names[0]} is inside the body. Move it or make it bigger.`); continue; }
      const keep = bits.filter(x => x.volume() > 0.03 * bits[0].volume()); if (keep.length > 1) warn.push(`${q.names.join(' and ')}: ${keep.length} separate pieces are left after the body is cleared. Make it a little bigger.`); m = tidy(keep.length > 1 ? U(...keep) : bits[0]);
      out.push({ name: q.names.length > 1 ? q.names[0] + (q.names.length > 2 ? ', ' : '') + q.names.slice(1, -1).map(n => n.toLowerCase()).join(', ') + ' and ' + q.names.at(-1).toLowerCase() : q.names[0], m, soft: true });
    }
    flush([body, ...list.map(q => q.solid), ...out.map(q => q.m)]); return { wear: out, warn };
  }

  /** A pleated kilt with a belt and a sporran, made to measure for this figure. */
  function makeKilt(body, G, o = {}, say) {
    say?.('Measuring the figure for a kilt'); const H = body.boundingBox().max[2], zt = G.waist[2] - 0.2, zb = (G.kneeL[2] + G.kneeR[2]) / 2 + 0.03 * H, N = 720, M = 36, hx = Math.abs(G.hipL[0] - G.hipR[0]) / 2, cx = G.waist[0], cy = (G.waist[1] + G.hipL[1]) / 2, wall = 1, half = 180, size = H / 140;
    // how far the body reaches in each direction, wrapped tight like cloth, and never narrower lower down
    let R = new Float64Array(half).fill(0); const rows = [];
    for (let i = 0; i <= M; i++) { const z = zt - (zt - zb) * i / M, pts = T(body.slice(z)).toPolygons().filter(p => p.some(v => Math.abs(v[0] - cx) < hx * 1.2)).flat(), hull = pts.length > 2 ? T(CrossSection.hull(pts)).toPolygons()[0] : []; const r = new Float64Array(half);
      for (let a = 0; a < half; a++) { const d = [Math.cos(a * 2 * RAD), Math.sin(a * 2 * RAD)]; for (let k = 0; k < hull.length; k++) { const p = hull[k], q = hull[(k + 1) % hull.length], ex = q[0] - p[0], ey = q[1] - p[1], w = d[0] * ey - d[1] * ex; if (Math.abs(w) < 1e-9) continue; const px = p[0] - cx, py = p[1] - cy, t = (px * ey - py * ex) / w, u = (px * d[1] - py * d[0]) / w; if (t > 0 && u >= -1e-6 && u <= 1 + 1e-6) r[a] = Math.max(r[a], t); } }
      R = R.map((v, a) => Math.max(v, r[a])); rows.push(Float64Array.from(R)); }
    for (let k = 0; k < 3; k++) for (const r of rows) { const q = r.slice(); for (let a = 0; a < half; a++) r[a] = Math.max(q[a], (q[(a + half - 1) % half] + 2 * q[a] + q[(a + 1) % half]) / 4); }
    const at = (i, a) => { const u = a / N * half, k = Math.floor(u), f = u - k; return rows[i][k % half] * (1 - f) + rows[i][(k + 1) % half] * f; }, ease = (x, a, b) => { const t = clamp((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t); };
    const inner = (i, a) => at(i, a) + 0.12 + 1.3 * size * ease(i / M, 0.05, 1), front = a => { let q = a / N * 360 + 90; q = ((q + 180) % 360 + 360) % 360 - 180; return q; }; // degrees from the front, + towards the figure's left
    const fold = (i, a) => { const q = front(a), side = Math.abs(q), t = i / M, deep = size * (0.35 + 1.15 * ease(t, 0.05, 0.8)); if (side < 42) return q > -30 ? 0.45 * size * ease(q, -30, -28.5) : 0; const u = (side - 42) / 138 * 13, f = u - Math.floor(u); return deep * (f < 0.86 ? f / 0.86 : (1 - f) / 0.14) * ease(side, 42, 50) * (0.75 + 0.25 * t) + 0.2; };
    const v = [], t = [], ring = f => { const s = v.length / 3; for (let a = 0; a < N; a++) { const [r, z] = f(a), q = a / N * 2 * Math.PI; v.push(cx + r * Math.cos(q), cy + r * Math.sin(q), z); } return s; }, rings = [];
    for (let i = 0; i <= M; i++) rings.push(ring(a => [inner(i, a) + wall + fold(i, a), zt - (zt - zb) * i / M])); for (let i = M; i >= 0; i--) rings.push(ring(a => [inner(i, a), zt - (zt - zb) * i / M]));
    rings.forEach((p, i) => { const q = rings[(i + 1) % rings.length]; for (let a = 0; a < N; a++) { const b = (a + 1) % N; t.push(p + a, q + a, q + b, p + a, q + b, p + b); } });
    const solid3 = () => T(new Manifold(new Mesh({ numProp: 3, vertProperties: new Float32Array(v), triVerts: new Uint32Array(t) }))); let kilt = solid3(); if (kilt.volume() < 0) { for (let i = 0; i < t.length; i += 3) [t[i], t[i + 1]] = [t[i + 1], t[i]]; kilt = solid3(); }
    // belt: an even band round the top, and a buckle
    const outAt = (deg, i) => { const a = Math.round((deg - 90) / 360 * N + 2 * N) % N; return inner(i, a) + wall + fold(i, a); }, spot = (deg, i, more = 0) => { const q = (deg - 90) * RAD, r = outAt(deg, i) + more; return [cx + r * Math.cos(q), cy + r * Math.sin(q), zt - (zt - zb) * i / M]; };
    const tall = 0.03 * H, out = Array.from({ length: 180 }, (_, k) => { const p = spot(k * 2, 1, 0.75 * size); return [p[0], p[1]]; }), belt = minus(T(T(Manifold.extrude(T(CrossSection.hull(out)), tall)).translate([0, 0, zt - tall])), T(T(Manifold.extrude(poly(Array.from({ length: 180 }, (_, k) => { const q = 2 * k * RAD, r = inner(0, k * 4); return [cx + r * Math.cos(q), cy + r * Math.sin(q)]; })), tall + 2)).translate([0, 0, zt - tall - 1])));
    const face = spot(0, 1, 0.75 * size)[1], plate = (w, h, d, z, y, r) => T(T(T(Manifold.extrude(T(T(CrossSection.square([w - 2 * r, h - 2 * r], true)).offset(r, 'Round')), d)).rotate([90, 0, 0])).translate([cx, y, z])), bz = zt - tall / 2;
    const buckle = U(minus(plate(5.6 * size, 4.8 * size, 1.1 * size, bz, face + 0.35, 0.8 * size), plate(3.8 * size, 3 * size, 3, bz, face - 0.45 * size, 0.4 * size)), plate(1 * size, 3.4 * size, 0.95 * size, bz, face + 0.35, 0.3 * size));
    // sporran: pouch, flap, studs and three tassels, on a chain that runs round to the belt
    const row = Math.round(M * 0.36), sz = zt - 0.105 * H, sy = spot(0, row)[1], W = 0.042 * H, blob = (l, r) => T(Manifold.hull(l.map(([x, y, z]) => T(T(Manifold.sphere(r, 32)).translate([cx + x, y, z]))))), th = 1.2 * size;
    const pouch = blob([[-W + th, sy, sz + 0.03 * H], [W - th, sy, sz + 0.03 * H], [-0.8 * W, sy, sz - 0.022 * H], [0.8 * W, sy, sz - 0.022 * H], [0, sy, sz - 0.04 * H]], th * 1.25), flap = blob([[-W + th, sy - 0.65 * size, sz + 0.03 * H], [W - th, sy - 0.65 * size, sz + 0.03 * H], [-0.62 * W, sy - 0.65 * size, sz + 0.008 * H], [0.62 * W, sy - 0.65 * size, sz + 0.008 * H], [0, sy - 0.65 * size, sz - 0.006 * H]], th * 1.2);
    const fy = sy - 0.65 * size - 1.2 * th, bits = [blob([[0, fy + 0.2, sz + 0.002 * H]], 0.85 * size)]; for (const x of [-0.55, 0, 0.55]) { const y = sy - 1.35 * th, top = sz - (x ? 0.008 : 0.016) * H; bits.push(blob([[x * W, y, top]], 0.75 * size), T(T(Manifold.cylinder(0.026 * H, 1.05 * size, 0.55 * size, 32)).translate([cx + x * W, y, top - 0.027 * H])), blob([[x * W, y, top], [x * W, y + 0.3, top - 0.01 * H]], 0.45 * size)); }
    for (const q of [1, -1]) for (let d = 9; d <= 84; d += 2.6) { const f = (d - 9) / 75, z = sz + 0.034 * H + (zt - tall * 0.6 - sz - 0.034 * H) * f ** 0.8, i = clamp(Math.round((zt - z) / (zt - zb) * M), 0, M), p = spot(q * d, i, 0.05); bits.push(T(T(Manifold.sphere(0.62 * size, 16)).translate([p[0], p[1], z]))); }
    const made = { Kilt: kilt, Belt: U(belt, buckle), Sporran: largest(U(pouch, flap, ...bits), { warn: [] }, 'Sporran') }; flush([body, ...Object.values(made)]); return Object.entries(made).map(([name, solid]) => ({ name, solid }));
  }

  function meshOf(m) {
    const q = m.getMesh(), np = q.numProp, vp = q.vertProperties, n = vp.length / np, pos = new Float32Array(n * 3);
    for (let i = 0; i < n; i++) { pos[3 * i] = vp[np * i]; pos[3 * i + 1] = vp[np * i + 1]; pos[3 * i + 2] = vp[np * i + 2]; }
    return { pos, idx: new Uint32Array(q.triVerts) };
  }
  return { load, cleanPart, locatorPins, detect, settle, build, loadWear, moveWear, fitWear, makeKilt, testPiece, testSample, demo, meshOf, centre, span, inside, exit, turn: (m, x, y, z) => { const t = m.rotate([x, y, z]), b = t.boundingBox(); return t.translate([-(b.min[0] + b.max[0]) / 2, -(b.min[1] + b.max[1]) / 2, -b.min[2]]); } };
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
