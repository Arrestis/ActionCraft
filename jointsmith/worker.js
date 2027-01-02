import Module from './manifold.js';
import kernel from './kernel.js';
import { makeEngine } from './engine.js';

const bytes = b64 => { const s = atob(b64), a = new Uint8Array(s.length); for (let i = 0; i < a.length; i++) a[i] = s.charCodeAt(i); return a; };
const ready = Module({ wasmBinary: bytes(kernel) }).then(w => { w.setup(); return makeEngine(w); });
let solid = null, place = null, wears = new Map(), next = 1; const dropWear = () => { for (const w of wears.values()) w.solid.delete(); wears.clear(); };

const pack = (e, m, move) => { const q = e.meshOf(m); move.push(q.pos.buffer, q.idx.buffer); return { ...q, volume: m.volume() }; };
function packBuild(e, b, move) {
  const parts = Object.entries(b.parts).map(([name, m]) => { const o = { name, node: b.nodeOf[name] || name, ...pack(e, m, move) }; m.delete(); return o; });
  const hardware = b.hardware.map(({ m, ...h }) => { const o = { ...h, ...pack(e, m, move) }; m.delete(); return o; });
  return { parts, hardware, nodes: b.nodes, rods: b.rods, joints: b.joints, warn: b.warn, hollow: b.hollow, fix: b.fix, studs: b.studs, wear: (b.wear || []).map(({ m, ...w }) => { const o = { ...w, ...pack(e, m, move) }; m.delete(); return o; }) };
}

onmessage = async ({ data: { id, op, args } }) => {
  const say = text => postMessage({ id, say: text }), move = [];
  try {
    const e = await ready; let out;
    if (op === 'load') { const r = e.load(args.pos, args, say); solid?.delete(); dropWear(); solid = r.solid; place = r.place; say('Finding the joints'); const q = e.settle(solid, args.height || 140, args.kind), d = q.found; if (q.solid !== solid) place = null; solid = q.solid; out = { mesh: pack(e, solid, move), notes: r.notes, found: d }; }
    if (op === 'turn') { const t = e.turn(solid, ...args.by), b = t.boundingBox(), s = args.height / (b.max[2] - b.min[2]); solid.delete(); solid = t.scale(s); t.delete(); if (args.by.some(Boolean)) { place = null; dropWear(); } else { if (place) place.s *= s; for (const w of wears.values()) { const o = w.solid; w.solid = o.scale(s); o.delete(); } } let found = e.detect(solid, args.kind, true); if (found.turn && !found.points.neck) { const q = e.settle(solid, args.height, args.kind); solid = q.solid; found = q.found; } out = { mesh: pack(e, solid, move), notes: [], found, wear: [...wears].map(([id, w]) => ({ id, name: w.name, mesh: pack(e, w.solid, move) })) }; }
    if (op === 'detect') out = { found: e.detect(solid, args.kind, true) };
    if (op === 'centre') out = args.list.map(p => e.centre(solid, p, args.dir));
    if (op === 'wear') { const r = e.loadWear(args.pos, args.name, solid, args.points, place, say), id = next++; wears.set(id, { name: args.name, solid: r.solid }); out = { id, name: args.name, notes: r.notes, fixed: r.fixed, mesh: pack(e, r.solid, move) }; }
    if (op === 'kilt') out = e.makeKilt(solid, args.points, {}, say).map(q => { const id = next++; wears.set(id, q); return { id, name: q.name, notes: [], mesh: pack(e, q.solid, move) }; });
    if (op === 'unwear') { wears.get(args.id)?.solid.delete(); wears.delete(args.id); out = {}; }
    if (op === 'build') { const b = e.build(solid, args.points, args.cfg, say), list = (args.wear?.items || []).filter(q => wears.has(q.id)).map(q => ({ ...wears.get(q.id), fit: q.fit })); if (list.length) { const f = e.fitWear(solid, list, args.points, { join: args.wear.join }, say); b.wear = f.wear; b.warn.push(...f.warn); } out = packBuild(e, b, move); }
    if (op === 'clean') { const r = e.cleanPart(args.pos, say); if (r.mesh) move.push(r.mesh.pos.buffer, r.mesh.idx.buffer); out = r; }
    if (op === 'pins') { const r = e.locatorPins(args.front, args.back, args, say); move.push(r.front.pos.buffer, r.front.idx.buffer, r.back.pos.buffer, r.back.idx.buffer); out = r; }
    if (op === 'test') { const t = e.testPiece(args.cfg, say); out = packBuild(e, t, move); t.solid.delete(); }
    if (op === 'testhip') out = packBuild(e, e.demo(args.type, args.cfg), move);
    if (op === 'sample') out = e.testSample(args.kind, args.joint, args.cfg);
    postMessage({ id, out }, move);
  } catch (err) { postMessage({ id, error: String(err?.message || err) }); }
};
