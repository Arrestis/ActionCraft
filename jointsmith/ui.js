import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { VERTS, TRIS } from './sample.js';
import { V, rotAbout, matMul, MATERIALS, DEFAULTS } from './engine.js';
import { LIBRARY, learn, readPartFile } from './library.js';
import { zip, stl, readMesh } from './files.js';

const $ = id => document.getElementById(id);
const el = (tag, text, cls) => { const e = document.createElement(tag); if (text != null) e.textContent = text; if (cls) e.className = cls; return e; };

// ------------------------------------------------------------------ the geometry worker
const worker = globalThis.JOINTSMITH_WORKER ? new Worker(URL.createObjectURL(new Blob([globalThis.JOINTSMITH_WORKER], { type: 'text/javascript' }))) : new Worker(new URL('worker.js', import.meta.url), { type: 'module' }), waiting = new Map();
let calls = 0;
worker.onmessage = ({ data }) => { const w = waiting.get(data.id); if (!w) return; if (data.say) return busy(data.say); waiting.delete(data.id); data.error ? w.no(new Error(data.error)) : w.yes(data.out); };
worker.onerror = e => { for (const w of waiting.values()) w.no(new Error(e.message || 'The geometry engine could not start')); waiting.clear(); };
const ask = (op, args, move = []) => new Promise((yes, no) => { const id = ++calls; waiting.set(id, { yes, no }); worker.postMessage({ id, op, args }, move); });
function busy(text) { $('busy').hidden = !text; $('busy').textContent = text ? text + '…' : ''; $('hint').hidden = !!text; }
let working = false;
async function job(text, fn) {
  if (working) return; working = true; busy(text); document.querySelectorAll('#panel button, #file').forEach(b => b.disabled = true);
  try { await fn(); } catch (e) { hint('That did not work: ' + e.message); }
  working = false; busy(''); document.querySelectorAll('#panel button, #file').forEach(b => b.disabled = false); draw();
}
const hint = t => { $('hint').textContent = t; };

// ------------------------------------------------------------------ 3D view
const stage = $('stage'), gl = new THREE.WebGLRenderer({ antialias: true, alpha: true });
gl.setPixelRatio(Math.min(devicePixelRatio, 2)); stage.prepend(gl.domElement);
const scene = new THREE.Scene(), cam = new THREE.OrthographicCamera(-1, 1, 1, -1, -2000, 2000), orbit = new OrbitControls(cam, gl.domElement);
cam.up.set(0, 0, 1); orbit.enableDamping = false; orbit.addEventListener('change', () => { draw(); });
scene.add(new THREE.HemisphereLight(0xffffff, 0x8a4a3a, 1.7));
const key = new THREE.DirectionalLight(0xffffff, 2.4); scene.add(key); key.target.position.set(0, 0, 0);
const world = new THREE.Group(); scene.add(world);
const grey = [0xe9e4df, 0xcfc8c1], mats = {
  whole: new THREE.MeshStandardMaterial({ color: 0xe4ded8, roughness: .75, flatShading: true }),
  a: new THREE.MeshStandardMaterial({ color: grey[0], roughness: .75, flatShading: true }), b: new THREE.MeshStandardMaterial({ color: grey[1], roughness: .75, flatShading: true }),
  hw: new THREE.MeshStandardMaterial({ color: 0x2b211d, roughness: .6, flatShading: true }), metal: new THREE.MeshStandardMaterial({ color: 0xffd84a, roughness: .35, metalness: .3 }),
};
let height = 140, view = 'front';
function size() { const w = stage.clientWidth, h = stage.clientHeight; if (!w || !h) return; gl.setSize(w, h, false); const k = Math.max(height * .5 * h / Math.max(h - 124, 80), height * .42 * h / w); cam.top = k; cam.bottom = -k; cam.left = -k * w / h; cam.right = k * w / h; cam.updateProjectionMatrix(); draw(); }
new ResizeObserver(size).observe(stage);
function look(v) {
  view = v; for (const [id, n] of [['vFront', 'front'], ['vSide', 'side'], ['vFree', 'free']]) $(id).setAttribute('aria-pressed', n === v);
  const d = v === 'front' ? [0, -1, 0] : v === 'side' ? [1, 0, 0] : [.55, -.8, .3]; cam.zoom = 1; cam.updateProjectionMatrix();
  orbit.target.set(0, 0, height / 2); cam.position.set(d[0] * 300, d[1] * 300, height / 2 + d[2] * 300); orbit.enableRotate = v === 'free'; orbit.update();
  if (!built) hint(v === 'free' ? 'Drag to look around. Switch to Front or Side to move the dots.' : 'Drag a dot to the middle of its joint. Pinch or scroll to zoom.'); draw();
}
$('vFront').onclick = () => look('front'); $('vSide').onclick = () => look('side'); $('vFree').onclick = () => look('free');
let due = 0;
function draw() { if (due) return; due = requestAnimationFrame(() => { due = 0; key.position.copy(cam.position).add(new THREE.Vector3(-60, 0, 160)); key.target.updateMatrixWorld(); gl.render(scene, cam); placeDots(); }); }
function geo({ pos, idx }) { const g = new THREE.BufferGeometry(); g.setAttribute('position', new THREE.BufferAttribute(pos, 3)); g.setIndex(new THREE.BufferAttribute(idx, 1)); g.computeBoundingBox(); return g; }
function clear() { world.traverse(o => o.geometry?.dispose()); world.clear(); }

// ------------------------------------------------------------------ joints
const KINDS = [['neck', 'Neck'], ['waist', 'Waist'], ['shoulder', 'Shoulders'], ['bicep', 'Bicep swivels'], ['elbow', 'Elbows'], ['wrist', 'Wrists'], ['hip', 'Hips'], ['thigh', 'Thigh swivels'], ['knee', 'Knees'], ['ankle', 'Boot tops']];
const on = Object.fromEntries(KINDS.map(k => [k[0], true]));
for (const [k, name] of KINDS) { const l = el('label'), c = el('input'); c.type = 'checkbox'; c.checked = true; c.id = 'on-' + k; c.onchange = () => { on[k] = c.checked; stale(); draw(); }; l.append(c, name); $('ticks').append(l); }
let points = {}, dots = {}, picked = null, fileName = 'sample-figure', source = null;
const title = k => { const s = k.slice(-1), base = /[LR]$/.test(k) ? k.slice(0, -1) : k; const n = { neck: 'Neck', waist: 'Waist', shoulder: 'Shoulder', elbow: 'Elbow', wrist: 'Wrist', hip: 'Hip', knee: 'Knee', ankle: 'Boot top' }[base]; return base === k ? n : `${n}, ${s === 'L' ? "figure's left" : "figure's right"}`; };
const kind = k => /[LR]$/.test(k) ? k.slice(0, -1) : k;
function makeDots() {
  $('dots').replaceChildren(); dots = {};
  for (const k of Object.keys(points)) {
    const b = el('button', null, 'dot'); b.append(el('span', title(k))); b.setAttribute('aria-label', title(k)); b.setAttribute('aria-pressed', 'false');
    b.onpointerdown = e => { pick(k); if (view === 'free') return; e.preventDefault(); b.focus(); b.setPointerCapture(e.pointerId); b.onpointermove = m => { move(k, m.clientX, m.clientY); }; };
    b.onpointerup = b.onpointercancel = () => { if (b.onpointermove) { b.onpointermove = null; settle(k); } };
    b.onkeydown = e => { const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] }[e.key]; if (!d || view === 'free') return; e.preventDefault(); const p = points[k], s = e.shiftKey ? 2 : .5; view === 'front' ? p[0] += d[0] * s : p[1] += d[0] * s; p[2] += d[1] * s; twin(k); settle(k); };
    $('dots').append(b); dots[k] = b;
  }
}
function pick(k) { picked = k; for (const n in dots) dots[n].setAttribute('aria-pressed', n === k); }
function twin(k) { if (!$('mirror').checked || !/[LR]$/.test(k)) return; const o = kind(k) + (k.endsWith('L') ? 'R' : 'L'), p = points[k]; points[o] = [-p[0], p[1], p[2]]; }
const tmp = new THREE.Vector3();
function move(k, x, y) {
  const r = stage.getBoundingClientRect(), p = points[k]; tmp.set(...p).project(cam); tmp.x = (x - r.left) / r.width * 2 - 1; tmp.y = 1 - (y - r.top) / r.height * 2; tmp.unproject(cam);
  if (view === 'front') p[0] = tmp.x; else p[1] = tmp.y; p[2] = tmp.z; twin(k); stale(); draw();
}
/** After a drag, sit the dot in the middle of the limb along the direction we are looking. */
async function settle(k) {
  const list = [k]; if ($('mirror').checked && /[LR]$/.test(k)) list.push(kind(k) + (k.endsWith('L') ? 'R' : 'L'));
  stale(); draw(); if (view === 'side') return; // the side view is for setting depth by hand
  const r = await ask('centre', { list: list.map(n => points[n]), dir: [0, 1, 0] });
  let off = false; list.forEach((n, i) => { if (r[i]) points[n] = r[i]; else off = true; });
  hint(off ? 'That dot is outside the sculpt. Move it onto the body.' : `${title(k)} placed and centred from front to back.`); draw();
}
function placeDots() {
  const w = stage.clientWidth, h = stage.clientHeight;
  for (const k in dots) { const b = dots[k]; b.hidden = !!built || !on[kind(k)] && !(kind(k) === 'shoulder' || kind(k) === 'hip'); if (b.hidden) continue; tmp.set(...points[k]).project(cam); b.style.left = (tmp.x + 1) / 2 * w + 'px'; b.style.top = (1 - tmp.y) / 2 * h + 'px'; b.classList.toggle('flip', tmp.x > .3); }
}

// ------------------------------------------------------------------ load
function showWhole(r) {
  clear(); built = null; $('s4').hidden = true; world.add(new THREE.Mesh(geo(r.mesh), mats.whole));
  points = r.found.points; makeDots(); const legs = r.found.legs;
  for (const k of ['hip', 'thigh', 'knee', 'ankle']) { on[k] = legs; $('on-' + k).checked = legs; }
  $('notes').replaceChildren(...[...r.notes, ...r.found.notes].map(t => el('li', t))); size(); look('front');
}
async function load(pos, name, opt = {}) {
  source = pos; fileName = name.replace(/\.[^.]+$/, '').replace(/[^\p{L}\p{N}_-]+/gu, '-') || 'figure'; height = clampH();
  const copy = pos.slice(); showWhole(await ask('load', { pos: copy, height, ...opt }, [copy.buffer])); $('fname').textContent = `${name}, ${(pos.length / 9).toLocaleString()} triangles`;
}
const clampH = () => Math.min(400, Math.max(60, +$('height').value || 140));
const bytes = s => { const a = atob(s), u = new Uint8Array(a.length); for (let i = 0; i < u.length; i++) u[i] = a.charCodeAt(i); return new Uint16Array(u.buffer); };
function sample() { const v = bytes(VERTS), t = bytes(TRIS), p = new Float32Array(t.length * 3), o = [-60, -60, -5]; for (let i = 0; i < t.length; i++) for (let k = 0; k < 3; k++) p[3 * i + k] = v[3 * t[i] + k] / 65535 * 150 + o[k]; return p; }
const open = f => job('Opening ' + f.name, async () => load(await readMesh(f), f.name));
$('file').onchange = e => { const f = e.target.files[0]; e.target.value = ''; if (f) open(f); };
addEventListener('dragover', e => e.preventDefault()); addEventListener('drop', e => { e.preventDefault(); const f = e.dataTransfer.files[0]; if (f) open(f); });
$('demo').onclick = () => job('Loading the sample figure', () => load(sample(), 'Sample figure'));
$('height').onchange = () => { $('height').value = clampH(); keep(); job('Resizing', async () => { height = clampH(); showWhole(await ask('turn', { by: [0, 0, 0], height })); }); };
const turn = by => job('Turning the sculpt', async () => showWhole(await ask('turn', { by, height })));
$('tFace').onclick = () => turn([0, 0, 180]); $('tX').onclick = () => turn([90, 0, 0]); $('tY').onclick = () => turn([0, 90, 0]);
$('rebuild').onclick = () => job('Rebuilding the skin', () => load(source, $('fname').textContent.split(',')[0], { rebuild: true }));
$('redo').onclick = () => job('Finding the joints', async () => { const r = await ask('detect'); points = r.found.points; makeDots(); if (built) back(); draw(); });

// ------------------------------------------------------------------ settings, remembered in this browser
const FIELDS = ['height', 'material', 'gap', 'rod', 'shoulder', 'torso', 'torsoWall', 'elbowBend', 'kneeBend'];
function keep() { try { localStorage.setItem('jointsmith', JSON.stringify(Object.fromEntries(FIELDS.map(f => [f, $(f).value])))); } catch { } }
try { const s = JSON.parse(localStorage.getItem('jointsmith') || '{}'); for (const f of FIELDS) if (s[f]) $(f).value = s[f]; } catch { }
for (const f of FIELDS) $(f).addEventListener('change', () => { if (f === 'material') $('gap').value = MATERIALS[$('material').value].gap; const i = $(f); if (i.type === 'number') i.value = Math.min(+i.max, Math.max(+i.min, i.value === '' ? +i.defaultValue : +i.value)); keep(); stale(); });
const showWall = () => { $('wallRow').hidden = $('torso').value !== 'hollow'; }; $('torso').addEventListener('change', showWall); showWall();
const config = () => ({ fits: $('useLib').checked ? learn(library) : null, material: $('material').value, gap: +$('gap').value, rod: +$('rod').value, shoulder: $('shoulder').value, torso: $('torso').value, torsoWall: +$('torsoWall').value, elbowBend: +$('elbowBend').value, kneeBend: +$('kneeBend').value, on: { ...on, boot: on.ankle } });

// ------------------------------------------------------------------ imported part files
let added = []; try { added = JSON.parse(localStorage.getItem('jointsmith-parts') || '[]'); if (!Array.isArray(added)) added = []; } catch { }
let library = [...LIBRARY, ...added], results = new Map();
const recorded = p => p.hinges.length + p.pegs.length;
function showLibrary() {
  const f = learn(library), h = library.reduce((s, p) => s + p.hinges.length, 0), g = library.reduce((s, p) => s + p.pegs.length, 0);
  $('libSum').textContent = `${library.length} part files with ${h} hinges and ${g} pegs. ` + (f.snug != null && f.free != null ? `Typical gap round the rod: ${f.snug.toFixed(2)} mm where it grips, ${f.free.toFixed(2)} mm where it turns.` : 'There are too few rod holes to learn a fit from.');
  $('libList').replaceChildren(...library.map(p => { const r = results.get(p.hash), bad = r?.filter(x => !x.ok) || [], n = recorded(p); return el('li', `${p.part}: ` + (n ? `${n} joint${n > 1 ? 's' : ''}` + (r ? (bad.length ? `, ${bad.length} failed (${bad[0].note})` : ', passed') : '') : 'no joint recorded'), bad.length ? 'bad' : ''); }));
}
$('partFiles').onchange = e => { const files = [...e.target.files]; e.target.value = ''; if (files.length) job('Reading part files', async () => {
  let fresh = 0, known = 0; const wrong = [], have = new Set(library.map(p => p.hash));
  for (const f of files) try { for (const p of readPartFile(await f.text(), f.name)) { if (have.has(p.hash)) known++; else { have.add(p.hash); added.push(p); library.push(p); fresh++; } } } catch (x) { wrong.push(x.message); }
  try { localStorage.setItem('jointsmith-parts', JSON.stringify(added)); } catch { }
  showLibrary(); $('libState').textContent = `${fresh} added, ${known} already in the library.` + (wrong.length ? ` ${wrong.length} not used: ${wrong.slice(0, 3).join('; ')}.` : '');
}); };
$('testLib').onclick = () => job('Testing the parts', async () => {
  const cfg = { material: $('material').value, gap: +$('gap').value }; let n = 0, ok = 0; results = new Map(); const list = library.filter(recorded);
  for (const [i, p] of list.entries()) { busy(`Testing part ${i + 1} of ${list.length}`); const r = []; for (const [kind, joint] of [...p.hinges.map(h => ['hinge', h]), ...p.pegs.map(g => ['peg', g])]) { let x; try { x = await ask('sample', { kind, joint, cfg }); } catch (e) { x = { ok: false, note: e.message }; } r.push(x); n++; if (x.ok) ok++; } results.set(p.hash, r); }
  showLibrary(); $('libState').textContent = `${ok} of ${n} recorded joints built, stayed in one piece and moved freely. ${library.length - list.length} files have no joint recorded.`;
});
$('useLib').onchange = () => stale(); showLibrary();

// ------------------------------------------------------------------ build and pose
let built = null, pose = {};
function stale() { if (built) $('sum').textContent = 'Settings changed. Build again to update.'; }
function back() { if (!source) return; job('Going back', async () => { const p = points; showWhole({ ...(await ask('turn', { by: [0, 0, 0], height })) }); points = p; makeDots(); draw(); }); }
$('back').onclick = back;
$('build').onclick = () => job('Cutting the joints', async () => { const keepOn = { ...on }; showBuild(await ask('build', { points, cfg: config() }), fileName); Object.assign(on, keepOn); });
$('test').onclick = () => job('Making the test arm', async () => showBuild(await ask('test', { cfg: config() }), 'test-arm'));
function showBuild(b, name) {
  clear(); built = b; b.file = name; pose = {}; b.meshes = [];
  b.parts.forEach((p, i) => add(p, p.name.startsWith('Shoulder link') ? mats.hw : i % 2 ? mats.b : mats.a)); b.hardware.forEach(h => add(h, h.metal ? mats.metal : mats.hw));
  function add(p, m) { const g = geo(p), o = new THREE.Mesh(g, m), c = g.boundingBox.getCenter(new THREE.Vector3()); o.matrixAutoUpdate = false; world.add(o); b.meshes.push({ o, node: p.node, half: p.name === 'Torso front' ? -1 : p.name === 'Torso back' ? 1 : 0, c: [c.x, c.y, c.z] }); }
  const bad = b.joints.filter(j => !j.ok), good = b.joints.length - bad.length, moves = b.nodes.reduce((s, n) => s + n.dofs.length, 0);
  $('sum').textContent = `${moves} points of movement, ${b.parts.length} parts`;
  const tight = b.nodes.flatMap(n => n.dofs.filter(d => d.limit[1] - d.limit[0] < .7 * (d.max - d.min)).map(d => `${n.name}: ${d.name.toLowerCase()} is limited to ${d.limit[0]}° to ${d.limit[1]}° before parts touch.`));
  $('report').replaceChildren(...bad.map(j => el('li', `${j.label} was left solid: ${j.note}.`, 'bad')), ...b.warn.map(t => el('li', t)), ...tight.map(t => el('li', t)));
  if (!$('report').children.length) $('report').append(el('li', 'Every joint built and moves through its full range.'));
  if (b.hollow) $('report').append(el('li', `The torso is hollow with a ${b.hollow.wall} mm wall, which uses ${b.hollow.saved}% less material.`));
  $('dofs').replaceChildren(...b.nodes.flatMap(n => n.dofs.map(d => { const l = el('label', null, 'dof'), v = el('span', '0°'), i = el('input'); i.type = 'range'; i.min = d.limit[0]; i.max = d.limit[1]; i.value = 0; i.id = 'pose-' + d.id.replace(/\W+/g, '-'); i.oninput = () => { pose[d.id] = +i.value; v.textContent = i.value + '°'; apply(); }; d.show = q => { i.value = q; pose[d.id] = +i.value; v.textContent = i.value + '°'; }; l.append(el('span', n.name + (n.dofs.length > 1 || /Shoulder/.test(n.name) ? ', ' + d.name.toLowerCase() : '')), v, i); return l; })));
  $('rods').replaceChildren(...b.rods.map(r => { const t = el('tr'); t.append(el('td', r.joint), el('td', r.mm.toFixed(1) + ' mm')); return t; }));
  $('how').replaceChildren(...steps(b).map(t => el('li', t))); $('s4').hidden = false; $('saved').textContent = ''; $('explode').value = 0; const f = $('explode'); f.value = 0; look(name === 'test-arm' ? 'free' : 'free'); hint('Dark parts are printed connectors. Yellow parts are metal rod.');
  if (name === 'test-arm') { orbit.target.set(8, 0, 22); cam.position.set(170, -240, 110); cam.zoom = 2.2; cam.updateProjectionMatrix(); orbit.update(); }
  apply(); if (matchMedia('(max-width:800px)').matches) $('s4').scrollIntoView();
}
function apply() {
  if (!built) return; const mat = {}, k = +$('explode').value / 100 * .9, mid = built.file === 'test-arm' ? [0, 0, 22] : [0, 0, height * .6];
  const get = n => { if (mat[n.id]) return mat[n.id]; const up = built.nodes.find(x => x.id === n.parent); let m = up ? get(up) : rotAbout([0, 0, 0], [0, 0, 1], 0); for (const d of n.dofs) if (pose[d.id]) m = matMul(m, rotAbout(d.p, d.axis, pose[d.id])); return mat[n.id] = m; };
  for (const n of built.nodes) get(n);
  for (const { o, node, c, half } of built.meshes) { const s = V.mul(V.sub(c, mid), k), t = rotAbout([0, 0, 0], [0, 0, 1], 0); t[12] = s[0] * 1.2; t[13] = s[1] * 1.5 + half * k * 26; t[14] = s[2] * .6; o.matrix.fromArray(matMul(t, mat[node] || rotAbout([0, 0, 0], [0, 0, 1], 0))); o.matrixWorldNeedsUpdate = true; }
  if (built.file !== 'test-arm') { cam.zoom = 1 / (1 + k * .55); cam.updateProjectionMatrix(); }
  draw();
}
$('explode').oninput = apply;
const setAll = f => { for (const n of built.nodes) for (const d of n.dofs) d.show(f(d.id)); apply(); };
$('rest').onclick = () => { $('explode').value = 0; setAll(() => 0); };
$('act').onclick = () => { $('explode').value = 0; const p = { 'Head.turn': 25, 'Shoulder link right.swing': 75, 'armR.raise': 15, 'Forearm right.bend': 35, 'Shoulder link left.swing': -20, 'armL.raise': 30, 'Forearm left.bend': 70, 'Thigh left.kick': 40, 'Shin left.bend': 45, 'Thigh right.kick': -15, 'Shin right.bend': 10, 'armL.swing': -20, 'armR.swing': 75 }; setAll(id => p[id] || 0); };

function steps(b) {
  const l = ['Wash, cure and clean the parts. Test every fit dry before using glue.'];
  if (b.hardware.some(h => /collar/.test(h.name))) l.push('Captive swivels: clip the two collar halves around the thin neck of the peg, behind its wide end. Push peg and collar into the socket together, then glue only the outside of the collar. Keep glue off the peg, so it can turn.');
  if (b.parts.some(p => p.name === 'Torso back')) l.push('Torso: lay the shoulder links, neck peg and waist peg in the back half, then close the front half over them. Check that everything turns, then glue only the flat edges. Keep glue away from the pegs. Fit the arms afterwards.');
  else if (b.parts.some(p => /link/.test(p.name))) l.push('Shoulders: fit the link and its collar to the torso first. Then slide the arm over the flat end and push the rod in from the back.');
  if (b.hardware.some(h => h.name === 'Hip axle')) l.push('Hips: slide the axle through the crotch and glue it there. Fit the collar halves on each end, then glue the collars into the thighs.');
  l.push('Elbows and knees: line up the holes and push the rod in from the inner side. If it is stiff, clear the lower part with a drill bit held in your fingers.', 'Wrists and other rod swivels: glue the rod into the outer part only. The other side turns on it.', 'Resin is brittle. Mix in some flexible resin, or use a tough one, for the dark connector parts.');
  return l;
}

// ------------------------------------------------------------------ save
$('save').onclick = async () => {
  const b = built, say = t => { $('saved').textContent = t; }, dl = await window.claude?.use?.('downloads').catch(() => null), files = [];
  for (const p of [...b.parts, ...b.hardware.filter(h => !h.metal)]) files.push([`${b.file}/${p.name.replace(/ /g, '-')}.stl`, stl(p, p.name)]);
  const c = config(), text = [`${b.file}: parts from JointSmith`, '', `Printing in ${MATERIALS[c.material].label.toLowerCase()}, ${c.gap} mm gap, ${c.rod} mm metal rod.`, 'All files are in millimetres. Print at 100%.', '', 'RODS TO CUT', ...b.rods.map(r => `${r.joint}: ${r.mm.toFixed(1)} mm (glue ${r.glue})`), '', 'CONNECTORS', ...b.hardware.filter(h => !h.metal).map(h => `${h.name}: glue into ${h.glue}`), '', 'PUTTING IT TOGETHER', ...steps(b).map((s, i) => `${i + 1}. ${s}`), ''].join('\r\n');
  files.push([`${b.file}/Assembly.txt`, new TextEncoder().encode(text)]);
  const blob = zip(files); if (new URLSearchParams(location.search).has('selftest')) { window.lastZip = blob; }
  if (!dl && !window.claude) { // running from a file on your own computer
    const a = document.createElement('a'); a.href = URL.createObjectURL(blob); a.download = b.file + '-parts.zip'; a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 60000);
    return say('Saved to your downloads folder. Unzip it and open the STL files in your slicer.');
  }
  if (!dl) return say('Saving is not available in this view. Open the page on claude.ai in a browser.');
  try { await dl.save({ filename: b.file + '-parts.zip', data: blob }); say('Saved. Unzip it and open the STL files in your slicer.'); } catch (e) { say(e.code === 'declined' ? 'Not saved.' : 'Could not save: ' + (e.message || e.code)); }
};

look('front'); job('Loading the sample figure', () => load(sample(), 'Sample figure'));
