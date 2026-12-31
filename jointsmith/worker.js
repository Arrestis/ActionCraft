import Module from './manifold.js';
import kernel from './kernel.js';
import { makeEngine } from './engine.js';

const bytes = b64 => { const s = atob(b64), a = new Uint8Array(s.length); for (let i = 0; i < a.length; i++) a[i] = s.charCodeAt(i); return a; };
const ready = Module({ wasmBinary: bytes(kernel) }).then(w => { w.setup(); return makeEngine(w); });
let solid = null;

const pack = (e, m, move) => { const q = e.meshOf(m); move.push(q.pos.buffer, q.idx.buffer); return { ...q, volume: m.volume() }; };
function packBuild(e, b, move) {
  const parts = Object.entries(b.parts).map(([name, m]) => { const o = { name, node: b.nodeOf[name] || name, ...pack(e, m, move) }; m.delete(); return o; });
  const hardware = b.hardware.map(({ m, ...h }) => { const o = { ...h, ...pack(e, m, move) }; m.delete(); return o; });
  return { parts, hardware, nodes: b.nodes, rods: b.rods, joints: b.joints, warn: b.warn, hollow: b.hollow };
}

onmessage = async ({ data: { id, op, args } }) => {
  const say = text => postMessage({ id, say: text }), move = [];
  try {
    const e = await ready; let out;
    if (op === 'load') { const r = e.load(args.pos, args, say); solid?.delete(); solid = r.solid; say('Finding the joints'); const q = e.settle(solid, args.height || 140, args.kind), d = q.found; solid = q.solid; out = { mesh: pack(e, solid, move), notes: r.notes, found: d }; }
    if (op === 'turn') { const t = e.turn(solid, ...args.by), b = t.boundingBox(), s = args.height / (b.max[2] - b.min[2]); solid.delete(); solid = t.scale(s); t.delete(); let found = e.detect(solid, args.kind, true); if (found.turn && !found.points.neck) { const q = e.settle(solid, args.height, args.kind); solid = q.solid; found = q.found; } out = { mesh: pack(e, solid, move), notes: [], found }; }
    if (op === 'detect') out = { found: e.detect(solid, args.kind, true) };
    if (op === 'centre') out = args.list.map(p => e.centre(solid, p, args.dir));
    if (op === 'build') out = packBuild(e, e.build(solid, args.points, args.cfg, say), move);
    if (op === 'test') { const t = e.testPiece(args.cfg, say); out = packBuild(e, t, move); t.solid.delete(); }
    if (op === 'testhip') out = packBuild(e, e.demo(args.type, args.cfg), move);
    if (op === 'sample') out = e.testSample(args.kind, args.joint, args.cfg);
    postMessage({ id, out }, move);
  } catch (err) { postMessage({ id, error: String(err?.message || err) }); }
};
