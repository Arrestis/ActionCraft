import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { VERTS, TRIS } from './sample.js';
import { V, rotAbout, matMul, MATERIALS, plannedGap } from './engine.js';
import { typeInfo, KINDS, JOINT_IDS, kindOf, jointName, setBody, setFix } from './types.js';
import { PICTURES } from './pictures.js';
import { LIBRARY, learn, readPartFile } from './library.js';
import { zip, stl, readMesh } from './files.js';
import { buildSteps, makeGuide } from './guide.js';

const $ = id => document.getElementById(id);
const el = (tag, text, cls) => { const e = document.createElement(tag); if (text != null) e.textContent = text; if (cls) e.className = cls; return e; };

// ------------------------------------------------------------------ the geometry worker
const spawn = () => globalThis.JOINTSMITH_WORKER ? new Worker(URL.createObjectURL(new Blob([globalThis.JOINTSMITH_WORKER], { type: 'text/javascript' }))) : new Worker(new URL('worker.js', import.meta.url), { type: 'module' }), waiting = new Map(); let worker;
let calls = 0;
function start() { worker = spawn(); worker.onmessage = ({ data }) => { const w = waiting.get(data.id); if (!w) return; if (data.say) return busy(data.say); waiting.delete(data.id); data.error ? w.no(new Error(data.error)) : w.yes(data.out); };
worker.onerror = e => { for (const w of waiting.values()) w.no(new Error(e.message || 'The geometry engine could not start')); waiting.clear(); }; }
start();
const ask = (op, args, move = []) => { if (['load', 'turn', 'detect'].includes(op) && $('body').value !== 'auto') args.kind = $('body').value; return send(op, args, move); };
const send = (op, args, move) => new Promise((yes, no) => { const id = ++calls; waiting.set(id, { yes, no }); worker.postMessage({ id, op, args }, move); });
// The bar counts the steps a job has reported against how many the same job took last time.
const USUAL = { 'Cutting the joints': 25 }; let usual = {}, jobName = '', said = 0; try { usual = JSON.parse(localStorage.getItem('jointsmith-said')) || {}; } catch { }
function busy(text) {
  $('busy').hidden = !text; $('hint').hidden = !!text;
  if (!text) { if (jobName && said > 1) { usual[jobName] = said; try { localStorage.setItem('jointsmith-said', JSON.stringify(usual)); } catch { } } jobName = ''; said = 0; tell(undefined); return; }
  if (!jobName) jobName = text.replace(/[\d.]+.*$/, ''); said++;
  const all = usual[jobName] || USUAL[jobName], at = all ? Math.min(.97, said / all) : null, bar = el('div', null, at === null ? 'pbar wait' : 'pbar'), fill = el('i'); bar.append(fill);
  if (at !== null) fill.style.width = at * 100 + '%'; $('busy').replaceChildren(text + '…', bar); tell(at, text);
}
const tell = (progress, text) => { if (parent !== window) parent.postMessage({ progress, text }, '*'); };
let working = false;
async function job(text, fn) {
  if (working) return; working = true; busy(text); document.querySelectorAll('#panel button, #file').forEach(b => b.disabled = true);
  try { await fn(); } catch (e) {
    if (/Aborted|memory|allocation|unreachable|out of bounds/i.test(e.message)) { // a crashed engine cannot be used again, so start a fresh one and put the sculpt back
      const why = 'The geometry engine could not finish that, so it was restarted and your sculpt is back. Try another type for the joint it stopped at, or press "Rebuild a messy mesh".'; worker.terminate(); waiting.clear(); start();
      try { if (source) { const p = points, mine = [...own], t = { ...types }; await load(await source(), $('fname').textContent.split(', ')[0], {}, source); points = p; mine.forEach(k => own.add(k)); Object.assign(types, t); makeDots(); showJoints(); } } catch { }
      hint(why);
    } else hint('That did not work: ' + e.message);
  }
  working = false; busy(''); document.querySelectorAll('#panel button, #file').forEach(b => b.disabled = false); draw();
}
const hint = t => { $('hint').textContent = t; };

// ------------------------------------------------------------------ 3D view
const stage = $('stage'), gl = new THREE.WebGLRenderer({ antialias: true, alpha: true });
gl.setPixelRatio(Math.min(devicePixelRatio, 2)); stage.prepend(gl.domElement);
const scene = new THREE.Scene(), cam = new THREE.OrthographicCamera(-1, 1, 1, -1, -2000, 2000), orbit = new OrbitControls(cam, gl.domElement);
cam.up.set(0, 0, 1); orbit.enableDamping = false; orbit.addEventListener('change', () => { draw(); });
scene.add(new THREE.HemisphereLight(0xffffff, parent !== window ? 0x3f6a94 : 0x8a4a3a, 1.7));
const key = new THREE.DirectionalLight(0xffffff, 2.4); scene.add(key); key.target.position.set(0, 0, 0);
const world = new THREE.Group(); scene.add(world);
const grey = [0xe9e4df, 0xcfc8c1], mats = {
  whole: new THREE.MeshStandardMaterial({ color: 0xe4ded8, roughness: .75, flatShading: true }),
  a: new THREE.MeshStandardMaterial({ color: grey[0], roughness: .75, flatShading: true }), b: new THREE.MeshStandardMaterial({ color: grey[1], roughness: .75, flatShading: true }),
  hw: new THREE.MeshStandardMaterial({ color: 0x2b211d, roughness: .6, flatShading: true }), metal: new THREE.MeshStandardMaterial({ color: 0xffd84a, roughness: .35, metalness: .3 }), soft: new THREE.MeshStandardMaterial({ color: 0x6d8a78, roughness: .9, flatShading: true }),
};
let height = 140, wide = 0, view = 'front';
function size() { const w = stage.clientWidth, h = stage.clientHeight; if (!w || !h) return; gl.setSize(w, h, false); const k = Math.max(height * .5 * h / Math.max(h - 124, 80), Math.max(height * .42, wide * .54) * h / w); cam.top = k; cam.bottom = -k; cam.left = -k * w / h; cam.right = k * w / h; cam.updateProjectionMatrix(); draw(); }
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
const store = (k, v) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch { } }, recall = k => { try { return JSON.parse(localStorage.getItem(k) || '{}') || {}; } catch { return {}; } };
const saved = recall('jointsmith-types'); if (saved.v !== 19) delete saved.types; // the joints changed in version 1.9, so old picks are let go
const types = {}, gaps = {};
let hipTop = +saved.hipTop > 0 ? +saved.hipTop : 0; // room above the thighs, 0 for the usual
for (const id of JOINT_IDS) { const t = saved.types?.[id], k = KINDS[kindOf(id)]; types[id] = k.types.includes(t) ? t : k.types[0]; if (+saved.gaps?.[id] > 0) gaps[id] = +saved.gaps[id]; }
const twinId = id => KINDS[kindOf(id)].pair ? kindOf(id) + (id.endsWith('L') ? 'R' : 'L') : null, both = id => { const t = twinId(id); return t && ($('mirror').checked || KINDS[kindOf(id)].together) ? [id, t] : [id]; };
const own = new Set(); // biceps and thighs placed by hand; the rest follow the joints either side
const was = {}; // leg joint types put aside while a sculpt's legs are joined
let points = {}, dots = {}, picked = null, fileName = 'sample-figure', source = null;
const title = k => jointName(k), kind = kindOf;
function follow() { for (const s of ['L', 'R']) for (const [k, a, b, f] of [['bicep', 'shoulder', 'elbow', .56], ['thigh', 'hip', 'knee', .45]]) if (!own.has(k + s) || !points[k + s]) points[k + s] = V.lerp(points[a + s], points[b + s], f); }
function makeDots() {
  follow();
  $('dots').replaceChildren(); dots = {};
  for (const k of Object.keys(points)) {
    const b = el('button', null, 'dot'); b.append(el('span', title(k))); b.setAttribute('aria-label', title(k)); b.setAttribute('aria-pressed', 'false');
    b.onpointerdown = e => { pick(k, true); if (view === 'free') return; e.preventDefault(); b.focus(); b.setPointerCapture(e.pointerId); b.onpointermove = m => { move(k, m.clientX, m.clientY); }; };
    b.onpointerup = b.onpointercancel = () => { if (b.onpointermove) { b.onpointermove = null; settle(k); } };
    b.onkeydown = e => { const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] }[e.key]; if (!d || view === 'free') return; e.preventDefault(); const p = points[k], s = e.shiftKey ? 2 : .5; view === 'front' ? p[0] += d[0] * s : p[1] += d[0] * s; p[2] += d[1] * s; twin(k); own.add(k); follow(); settle(k); };
    $('dots').append(b); dots[k] = b;
  }
}
function pick(k, scroll) { picked = k; for (const n in dots) dots[n].setAttribute('aria-pressed', n === k); showJoints(); if (scroll && !matchMedia('(max-width:800px)').matches) document.getElementById('row-' + k)?.scrollIntoView({ block: 'nearest' }); }
function twin(k) { if (!$('mirror').checked || !/[LR]$/.test(k)) return; const o = kind(k) + (k.endsWith('L') ? 'R' : 'L'), p = points[k]; points[o] = [-p[0], p[1], p[2]]; }
const tmp = new THREE.Vector3();
function move(k, x, y) {
  const r = stage.getBoundingClientRect(), p = points[k]; tmp.set(...p).project(cam); tmp.x = (x - r.left) / r.width * 2 - 1; tmp.y = 1 - (y - r.top) / r.height * 2; tmp.unproject(cam);
  if (view === 'front') p[0] = tmp.x; else p[1] = tmp.y; p[2] = tmp.z; twin(k); own.add(k); if ($('mirror').checked && twinId(k)) own.add(twinId(k)); follow(); stale(); draw();
}
/** After a drag, sit the dot in the middle of the limb along the direction we are looking. */
async function settle(k) {
  const list = [k]; if ($('mirror').checked && /[LR]$/.test(k)) list.push(kind(k) + (k.endsWith('L') ? 'R' : 'L'));
  stale(); draw(); if (view === 'side') return; // the side view is for setting depth by hand
  const r = await ask('centre', { list: list.map(n => points[n]), dir: [0, 1, 0] });
  let off = false; list.forEach((n, i) => { if (r[i]) points[n] = r[i]; else off = true; });
  follow(); hint(off ? 'That dot is outside the sculpt. Move it onto the body.' : `${title(k)} placed and centred from front to back.`); draw();
}
function placeDots() {
  const w = stage.clientWidth, h = stage.clientHeight;
  for (const k in dots) { const b = dots[k]; b.hidden = !!built; if (b.hidden) continue; b.classList.toggle('off', types[k] === 'none'); tmp.set(...points[k]).project(cam); b.style.left = (tmp.x + 1) / 2 * w + 'px'; b.style.top = (1 - tmp.y) / 2 * h + 'px'; b.classList.toggle('flip', tmp.x > .3); }
}

// ------------------------------------------------------------------ load
let found = { kind: 'person' }, tucked = false;
const chosen = {}; // joint types picked for each kind of body
function useBody(kind) {
  if (kind !== found.kind) { chosen[found.kind] = { ...types }; const mine = chosen[kind] || {}; setBody(kind); for (const id of JOINT_IDS) { const l = KINDS[kindOf(id)].types; types[id] = l.includes(mine[id]) ? mine[id] : l[0]; } for (const k in was) delete was[k]; }
  const beast = kind !== 'person'; for (const id of ['spreadRow', 'torsoRow', 'test', 'testhip']) $(id).hidden = beast; $('wallRow').hidden = beast || $('torso').value !== 'hollow';
  $('scale').hidden = !beast; $('scale').textContent = kind === 'ape' ? 'Beside a 5.5 inch figure, a gorilla on its knuckles is about 110 mm tall, or 135 mm standing up.' : 'Beside a 5.5 inch figure, a large dog is about 60 mm to the top of its head, and a horse about 170 mm. Thin legs below about 4 mm stay solid.';
}
// soft clothing: each garment keeps its mesh, and where it was moved to
let wears = [];
const fitOf = w => { const c = w.c, k = w.fit.size / 100, a = w.fit.turn * Math.PI / 180, m = new THREE.Matrix4().makeTranslation(c[0] + w.fit.x, c[1] + w.fit.y, c[2] + w.fit.z); return m.multiply(new THREE.Matrix4().makeRotationZ(a)).multiply(new THREE.Matrix4().makeScale(k, k, k)).multiply(new THREE.Matrix4().makeTranslation(-c[0], -c[1], -c[2])); };
function hang(w) { if (built) return; const g = geo({ pos: w.mesh.pos.slice(), idx: w.mesh.idx.slice() }), c = g.boundingBox.getCenter(new THREE.Vector3()); w.c = [c.x, c.y, c.z]; w.o = new THREE.Mesh(g, mats.soft); w.o.matrixAutoUpdate = false; w.o.matrix.copy(fitOf(w)); w.o.matrixWorldNeedsUpdate = true; world.add(w.o); }
const newWear = q => ({ ...q, fit: { size: 100, x: 0, y: 0, z: 0, turn: 0 } });
function showWear() {
  $('joinRow').hidden = wears.length < 2;
  $('wearList').replaceChildren(...wears.map(w => {
    const box = el('details', null, 'wear'), sum = el('summary', w.name); box.open = !!w.open; box.ontoggle = () => { w.open = box.open; }; box.append(sum); for (const t of w.notes) box.append(el('p', t, 'soft'));
    for (const [k, label, a, b, s] of [['size', 'Size (%)', 30, 300, 1], ['z', 'Up (mm)', -80, 80, .5], ['y', 'Back (mm)', -60, 60, .5], ['x', 'To its left (mm)', -60, 60, .5], ['turn', 'Turn (degrees)', -180, 180, 5]]) { const l = el('label', null, 'f'), i = el('input'); i.type = 'number'; i.min = a; i.max = b; i.step = s; i.value = w.fit[k]; i.id = `wear-${w.id}-${k}`; i.oninput = () => { const v = +i.value; if (i.value === '' || !(v >= a && v <= b)) return; w.fit[k] = v; stale(); if (w.o && !built) { w.o.matrix.copy(fitOf(w)); w.o.matrixWorldNeedsUpdate = true; draw(); } }; l.append(el('span', label), i); box.append(l); }
    const off = el('button', 'Remove'); off.setAttribute('aria-label', 'Remove ' + w.name); off.onclick = () => job('Removing', async () => { await ask('unwear', { id: w.id }); wears = wears.filter(q => q !== w); if (w.o) { world.remove(w.o); w.o.geometry.dispose(); } stale(); showWear(); draw(); }); box.append(off); return box;
  }));
}
const wearName = f => { const t = f.replace(/\.[^.]+$/, '').replace(/[-_]+/g, ' ').replace(/[^\p{L}\p{N} ]+/gu, '').trim().slice(0, 40) || 'Clothing', n = t.charAt(0).toUpperCase() + t.slice(1); let k = 2, m = n; while (wears.some(w => w.name === m)) m = `${n} ${k++}`; return m; };
$('wearFiles').onchange = e => { const files = [...e.target.files]; e.target.value = ''; if (files.length) job('Opening the clothing', async () => { for (const f of files) { busy('Opening ' + f.name); const pos = await readMesh(f), w = newWear(await ask('wear', { pos, name: wearName(f.name), points }, [pos.buffer])); w.open = !w.fixed; wears.push(w); hang(w); } stale(); showWear(); hint('Move the clothing with the numbers beside it, then build.'); draw(); }); };
$('kilt').onclick = () => job('Making a kilt', async () => { if (found.kind !== 'person' || !found.legs) throw new Error('A kilt needs a standing person with two separate legs.'); for (const w of wears.filter(w => w.made)) { await ask('unwear', { id: w.id }); if (w.o) world.remove(w.o); } wears = wears.filter(w => !w.made); for (const q of await ask('kilt', { points })) { const w = newWear({ ...q, name: wearName(q.name), made: true }); wears.push(w); hang(w); } stale(); showWear(); draw(); });
$('joinWear').onchange = () => stale();
// parts that already have joints: cleaned and given back just as they were laid out
let tidyParts = [];
const partName = f => { const t = f.replace(/(\.(stl|obj))+/gi, ' ').replace(/\((\d+)\)/g, (_, n) => ` ${+n + 1}`).replace(/\s+/g, ' ').trim() || 'Part'; let n = t, k = 2; while (tidyParts.some(p => p.name.toLowerCase() === n.toLowerCase())) n = `${t} ${k++}`; return n; };
function showParts() {
  $('tidyList').replaceChildren(...tidyParts.map(p => el('li', `${p.name}: ${p.notes.join('; ')}.`))); const ok = tidyParts.filter(p => p.mesh); $('saveParts').hidden = !ok.length; $('pinBox').hidden = ok.length < 2;
  for (const [id, re] of [['halfF', /front|bod[a-z]*\s*f\b|bodf/i], ['halfB', /back|bod[a-z]*\s*b\b|bodb|bback/i]]) { const old = $(id).value; $(id).replaceChildren(...[['', 'Choose'], ...ok.map(p => [p.name, p.name])].map(([v, t]) => { const o = el('option', t); o.value = v; return o; })); $(id).value = ok.some(p => p.name === old) ? old : ok.find(p => re.test(p.name))?.name || ''; }
}
$('tidyFiles').onchange = e => { const files = [...e.target.files]; e.target.value = ''; if (!files.length) return; tidyParts = []; $('tidyNote').textContent = ''; job('Opening your parts', async () => { let i = 0; for (const f of files) { busy(`${++i} of ${files.length}: ${f.name}`); const name = partName(f.name); try { const pos = await readMesh(f), r = await ask('clean', { pos }, [pos.buffer]); tidyParts.push({ name, notes: r.notes, mesh: r.mesh, raw: r.ok ? null : f }); } catch (x) { tidyParts.push({ name, notes: [`could not be read (${x.message})`] }); } showParts(); } }); };
$('saveParts').onclick = () => job('Saving your parts', async () => {
  const files = [], f = $('halfF').value, b = $('halfB').value, get = n => tidyParts.find(p => p.name === n).mesh, swap = new Map(); let note = '';
  if (!$('pinBox').hidden && $('addPins').checked) { if (!f || !b || f === b) note = 'No locator pins were added: choose the front half and the back half first. ';
    else try { const r = await ask('pins', { front: get(f), back: get(b), accuracy: +$('accuracy').value }); swap.set(f, r.front); swap.set(b, r.back); const n = r.pins.length; note = `${n} locator pins were added to the ${r.on} half, with matching holes in the other. `; } catch (x) { note = `No locator pins were added: ${x.message}. `; } }
  for (const p of tidyParts) if (p.mesh) files.push([`Cleaned parts/${p.name}.stl`, stl(swap.get(p.name) || p.mesh, p.name, true)]); else if (p.raw) files.push([`Cleaned parts/${p.name} (not changed).stl`, new Uint8Array(await p.raw.arrayBuffer())]);
  const blob = zip(files); if (new URLSearchParams(location.search).has('selftest')) window.lastZip = blob; await give(blob, 'cleaned-parts.zip', '', 'Choose where to save the zip.'); $('tidyNote').textContent = note + `${files.length} files were saved.`; });
function showWhole(r) {
  if (r.wear) wears = r.wear.map(q => ({ ...wears.find(w => w.id === q.id), ...q }));
  useBody(r.found.kind || 'person'); found = r.found; { const b = geo(r.mesh).boundingBox, s = b.getSize(new THREE.Vector3()); wide = Math.max(s.x, s.y); }
  clear(); built = null; $('s4').hidden = true; world.add(new THREE.Mesh(geo(r.mesh), mats.whole));
  wears.forEach(hang); showWear(); own.clear(); points = r.found.points; makeDots();
  for (const id of JOINT_IDS) if (found.kind === 'person' && ['hip', 'thigh', 'knee', 'ankle'].includes(kindOf(id))) { if (!r.found.legs) { if (types[id] !== 'none') { was[id] = types[id]; types[id] = 'none'; } } else if (was[id]) { types[id] = was[id]; delete was[id]; } }
  // a collar gets its own neck cut, unless another was picked by hand
  if (found.kind === 'person') { if (r.found.collar && types.neck === 'collar') { types.neck = 'tucked'; tucked = true; } else if (!r.found.collar && tucked) { types.neck = 'collar'; tucked = false; } }
  showJoints();
  $('notes').replaceChildren(...[...r.notes, ...r.found.notes].map(t => el('li', t))); size(); look('front');
}
async function load(pos, name, opt = {}, again) {
  wears = [];
  source = again || (() => pos); fileName = name.replace(/\.[^.]+$/, '').replace(/[^\p{L}\p{N}_-]+/gu, '-') || 'figure'; height = clampH();
  const count = (pos.length / 9).toLocaleString(), copy = again ? pos : pos.slice(); // a file is read again if it is needed, so a big one is not held twice
  showWhole(await ask('load', { pos: copy, height, ...opt }, [copy.buffer])); $('fname').textContent = `${name}, ${count} triangles`;
}
const clampH = () => Math.min(400, Math.max(30, +$('height').value || 140));
const bytes = s => { const a = atob(s), u = new Uint8Array(a.length); for (let i = 0; i < u.length; i++) u[i] = a.charCodeAt(i); return new Uint16Array(u.buffer); };
function sample() { const v = bytes(VERTS), t = bytes(TRIS), p = new Float32Array(t.length * 3), o = [-60, -60, -5]; for (let i = 0; i < t.length; i++) for (let k = 0; k < 3; k++) p[3 * i + k] = v[3 * t[i] + k] / 65535 * 150 + o[k]; return p; }
let figure = 'sample'; // whose sculpt is showing: the sample, one of 'yours', or one 'sent' by ActionCraft V2
const open = (f, from = 'yours') => job('Opening ' + f.name, async () => { await load(await readMesh(f), f.name, {}, () => readMesh(f)); figure = from; if (parent !== window) parent.postMessage({ opened: f.name.replace(/\.[^.]+$/, ''), from }, '*'); });
$('file').onchange = e => { const f = e.target.files[0]; e.target.value = ''; if (f) open(f); };
addEventListener('message', async e => { const d = e.data; if (parent === window || e.source !== parent) return; if (d?.ask === 'figure') return parent.postMessage({ figure, built: !!built }, '*'); if (!(d?.sculpt instanceof ArrayBuffer)) return; while (working) await new Promise(r => setTimeout(r, 200)); open(new File([d.sculpt], String(d.name || 'figure') + '.stl'), 'sent'); }); // ActionCraft V2 hands over a sculpt
if (parent !== window) parent.postMessage({ ready: 'joints' }, '*');
addEventListener('dragover', e => e.preventDefault()); addEventListener('drop', e => { e.preventDefault(); const f = e.dataTransfer.files[0]; if (f) open(f); });
$('demo').onclick = () => job('Loading the sample figure', async () => { await load(sample(), 'Sample figure'); figure = 'sample'; });
$('body').onchange = () => job('Finding the joints', async () => showWhole(await ask('turn', { by: [0, 0, 0], height })));
$('height').onchange = () => { $('height').value = clampH(); keep(); job('Resizing', async () => { height = clampH(); showWhole(await ask('turn', { by: [0, 0, 0], height })); }); };
const turn = by => job('Turning the sculpt', async () => showWhole(await ask('turn', { by, height })));
$('tFace').onclick = () => turn([0, 0, 180]); $('tX').onclick = () => turn([90, 0, 0]); $('tY').onclick = () => turn([0, 90, 0]);
$('rebuild').onclick = () => job('Rebuilding the skin', async () => load(await source(), $('fname').textContent.split(', ')[0], { rebuild: true }, source));
$('redo').onclick = () => job('Finding the joints', async () => { const r = await ask('detect', {}); found = r.found; points = r.found.points; makeDots(); showJoints(); if (built) back(); draw(); });

// ------------------------------------------------------------------ settings, remembered in this browser
const FIELDS = ['hipSpread', 'height', 'material', 'accuracy', 'rod', 'torso', 'torsoWall', 'elbowBend', 'kneeBend', 'fix'];
function keep() { try { localStorage.setItem('jointsmith', JSON.stringify({ version: 18, ...Object.fromEntries(FIELDS.map(f => [f, $(f).value])) })); } catch { } }
try { const s = JSON.parse(localStorage.getItem('jointsmith') || '{}'); if (s.version !== 18) { delete s.hipSpread; delete s.torso; if (s.material === 'resin') delete s.material; } for (const f of FIELDS) if (s[f]) $(f).value = s[f]; } catch { }
for (const f of FIELDS) $(f).addEventListener('change', () => { if (f === 'material') $('accuracy').value = MATERIALS[$('material').value].accuracy; const i = $(f); if (i.type === 'number') i.value = Math.min(+i.max, Math.max(+i.min, i.value === '' ? +i.defaultValue : +i.value)); keep(); stale(); showJoints(); });
setFix($('fix').value); $('fix').addEventListener('change', () => { setFix($('fix').value); showJoints(); });
const showWall = () => { $('wallRow').hidden = found.kind !== 'person' || $('torso').value !== 'hollow'; }; $('torso').addEventListener('change', showWall); showWall();
const config = () => ({ kind: found.kind, dirs: found.dirs, tailTip: found.tailTip, fits: $('useLib').checked ? learn(library) : null, fix: $('fix').value, material: $('material').value, accuracy: +$('accuracy').value, types: { ...types }, hipTop, gaps: { ...gaps }, rod: +$('rod').value, torso: $('torso').value, torsoWall: +$('torsoWall').value, elbowBend: +$('elbowBend').value, kneeBend: +$('kneeBend').value, spread: +$('hipSpread').value });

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
  const cfg = { material: $('material').value, gap: plannedGap('hinge', $('material').value, +$('accuracy').value) }; let n = 0, ok = 0; results = new Map(); const list = library.filter(recorded);
  for (const [i, p] of list.entries()) { busy(`Testing part ${i + 1} of ${list.length}`); const r = []; for (const [kind, joint] of [...p.hinges.map(h => ['hinge', h]), ...p.pegs.map(g => ['peg', g])]) { let x; try { x = await ask('sample', { kind, joint, cfg }); } catch (e) { x = { ok: false, note: e.message }; } r.push(x); n++; if (x.ok) ok++; } results.set(p.hash, r); }
  showLibrary(); $('libState').textContent = `${ok} of ${n} recorded joints built, stayed in one piece and moved freely. ${library.length - list.length} files have no joint recorded.`;
});
$('useLib').onchange = () => stale(); showLibrary();

// ------------------------------------------------------------------ the list of joints, and the one that is open
let built = null, pose = {}, closeUp = null;
function showJoints() {
  const pairUp = $('mirror').checked, ids = JOINT_IDS.filter(id => (id !== 'tail' || points.tail) && !(id.endsWith('R') && KINDS[kindOf(id)].pair && (pairUp || KINDS[kindOf(id)].together)));
  $('joints').replaceChildren(...ids.flatMap(id => {
    const k = KINDS[kindOf(id)], group = both(id), openNow = group.includes(picked), row = el('button', null, 'jr'), res = built?.byId?.[id];
    row.id = 'row-' + id; if (group.length > 1) row.dataset.pair = group[1]; row.setAttribute('aria-expanded', openNow);
    row.append(el('span', group.length > 1 ? k.name + 's' : jointName(id)), el('span', typeInfo(id, types[id]).name + (res && !built.stale ? res.ok ? (res.state === 'ok' ? '' : ', ' + { binds: 'may bind', tight: 'stiff', loose: 'some wobble' }[res.state]) : types[id] === 'none' ? '' : ', not built' : '')));
    row.onclick = () => pick(openNow ? null : id);
    return openNow ? [row, card(group.includes(picked) ? picked : id, group)] : [row];
  }));
}
const picture = (id, t) => PICTURES[`${kindOf(id)}-${t}`] || PICTURES[t];
function card(id, group) {
  const c = el('div', null, 'jc'), k = KINDS[kindOf(id)], t = types[id], T = typeInfo(id, t), res = !built?.stale && built?.byId?.[id], keepAt = $('panel').scrollTop;
  if (picture(id, t)) { const i = el('img'); i.src = picture(id, t); i.width = 720; i.height = 440; i.alt = `${T.name}: in use on the left, taken apart on the right`; c.append(i); }
  const lead = el('p'); lead.append(el('strong', `${T.name}. ${T.does}. `), T.how); c.append(lead);
  const grid = el('div', null, 'types'); grid.setAttribute('role', 'group'); grid.setAttribute('aria-label', 'Joint type');
  for (const n of k.types) { const b = el('button'); b.id = `type-${id}-${n}`; b.setAttribute('aria-pressed', n === t); if (picture(id, n)) { const i = el('img'); i.src = picture(id, n); i.alt = ''; b.append(i); } b.append(typeInfo(id, n).name, el('small', typeInfo(id, n).does)); b.onclick = () => { for (const g of both(id)) { types[g] = n; delete was[g]; } remember(); stale(); showJoints(); $('panel').scrollTop = keepAt; document.getElementById(b.id)?.focus({ preventScroll: true }); draw(); }; grid.append(b); }
  c.append(grid);
  if (t !== 'none') {
    const acc = +$('accuracy').value, auto = plannedGap(t, $('material').value, acc), now = gaps[id] || auto, l = el('label', null, 'f'), i = el('input'); i.type = 'number'; i.id = 'gap-' + id; i.min = .03; i.max = 1; i.step = .01; i.value = now.toFixed(2);
    i.onchange = () => { const v = +i.value; for (const g of both(id)) if (v > 0 && Math.abs(v - auto) > .004) gaps[g] = Math.min(1, Math.max(.03, v)); else delete gaps[g]; remember(); stale(); showJoints(); };
    l.append(el('span', gaps[id] ? `Gap each side (mm), set by you. Calculated: ${auto.toFixed(2)}` : 'Gap each side (mm), calculated'), i); c.append(l);
    if (gaps[id]) { const b = el('button', 'Use the calculated gap'); b.onclick = () => { for (const g of both(id)) delete gaps[g]; remember(); stale(); showJoints(); }; c.append(b); }
    if (kindOf(id) === 'hip' && (t === 'axle' || t === 'tbar') && found.kind === 'person') { const usual = $('material').value === 'filament' ? .5 : .35, h = el('label', null, 'f'), n = el('input'); n.type = 'number'; n.id = 'hiptop-' + id; n.min = .1; n.max = 2; n.step = .05; n.value = (hipTop || usual).toFixed(2); n.onchange = () => { const v = +n.value; hipTop = v > 0 && Math.abs(v - usual) > .004 ? Math.min(2, Math.max(.1, v)) : 0; remember(); stale(); showJoints(); }; h.append(el('span', `Space above the thighs (mm), usually ${usual.toFixed(2)}. Raise it if the hips rub.`), n); c.append(h); }
    if (res?.ok) {
      const tb = el('table'); tb.style.marginTop = '8px'; const line = (a, b) => { const r = el('tr'); r.append(el('td', a), el('td', b)); tb.append(r); };
      for (const f of res.fits) line(f.name, `${f.gap.toFixed(2)} mm (${f.least.toFixed(2)} to ${f.most.toFixed(2)})`);
      if (res.measured != null) line('Closest the two parts come', res.measured.toFixed(2) + ' mm'); line('Size', res.size); if (res.wall) line('Thinnest wall around it', res.wall.toFixed(1) + ' mm'); if (res.play) line('Wobble', `about ${res.play}°`); if (res.snap) line('Snap catch', `${res.snap.hold.toFixed(2)} mm, stretching the plastic ${(100 * res.snap.bend).toFixed(1)}% (limit ${(100 * res.snap.limit).toFixed(1)}%)`); if (res.twist) line('Lock', `two solid lugs, ${res.twist.toFixed(2)} mm behind the lip`);
      c.append(tb, el('p', res.advice + (res.fits.some(f => f.grips && /^Rod/.test(f.name)) ? ' If the rod will not go in, open the hole with a drill bit of the rod’s size.' : ''), res.state === 'binds' ? 'bad' : '')); if (res.swapped) c.append(el('p', res.swapped));
    } else if (res && !res.ok) c.append(el('p', `Not built: ${res.note}.`, 'bad'));
    else c.append(el('p', `After printing, at ±${acc.toFixed(2)} mm, the gap will be ${Math.max(0, now - acc).toFixed(2)} to ${(now + acc).toFixed(2)} mm. ${now - acc <= 0 ? 'It may bind.' : ''} Build to see the full result.`, now - acc <= 0 ? 'bad' : 'soft'));
  }
  const row = el('div', null, 'row'), again = el('button', built ? 'Build again' : 'Build the figure', 'go'); again.onclick = () => $('build').click(); if (!built || built.stale) row.append(again);
  if (res?.ok) { const b = el('button', closeUp?.id === id ? 'Show the whole figure' : 'See this joint'); b.onclick = () => { lookAt(closeUp?.id === id ? null : id); showJoints(); }; row.append(b); }
  c.append(row); return c;
}
const remember = () => store('jointsmith-types', { v: 19, types: found.kind === 'person' ? { ...types, ...was } : { ...chosen.person }, gaps, hipTop });
$('mirror').onchange = () => { if ($('mirror').checked) for (const id of JOINT_IDS) if (id.endsWith('L')) { const r = twinId(id); types[r] = types[id]; if (gaps[id]) gaps[r] = gaps[id]; else delete gaps[r]; } remember(); showJoints(); };
/** Close-up of one built joint, pulled apart. */
function lookAt(id) {
  if (!built) return; const n = id && built.nodes.filter(n => n.name === jointName(id)).at(-1);
  if (!n) { closeUp = null; $('explode').value = 0; look('free'); apply(); return; }
  const near = new Set([n.id, n.parent, ...built.nodes.filter(x => x.name === n.name).flatMap(x => [x.id, x.parent])]), p = n.dofs[0].p;
  const kid = built.meshes.find(m => m.name === n.id), out = V.norm(kind(id) === 'hip' || types[id] === 'swing' ? [id.endsWith('L') ? 1 : -1, 0, types[id] === 'swing' ? 0 : -.35] : V.sub(kid.c, p));
  // pull the joint apart along the limb, with the ring halves opened to the sides
  const push = (name, node, c, k) => { const far = k * 42; if (name === n.id) return V.mul(out, far); const part = !built.hardware.some(h => h.name === name); if (part) return /link/.test(name) ? V.mul(out, far * .45) : [0, 0, 0]; if (/ ring /.test(name)) { const r = V.sub(c, p), side = V.norm(V.sub(r, V.mul(out, V.dot(r, out)))); return V.add(V.mul(out, far * .5), V.mul(side, far * .28)); } if (/^Hip (barbell|axle)$/.test(name)) return [0, 0, 0]; if (/ pin$/.test(name)) { const d = n.dofs.at(-1).axis, s = V.dot(V.sub(c, p), d); return V.add(V.mul(out, far * .3), V.mul(d, far * .6 * (pinWay(name) || (s < 0 ? -1 : 1)))); } return /stud/.test(name) ? V.mul(out, far * .25) : V.mul(out, far * .5); };
  function pinWay(name) { const h = built.hardware.find(h => h.name === name); return h?.way ? Math.sign(V.dot(h.way, n.dofs.at(-1).axis)) || 1 : 0; }
  closeUp = { id, p, push, shows: (name, node) => name.startsWith(jointName(id) + ' ') || near.has(node) && !built.hardware.some(h => h.name === name) || kindOf(id) === 'hip' && /^Hip (barbell|axle)$/.test(name) };
  $('explode').value = 45; view = 'free'; orbit.enableRotate = true; const q = V.add(p, V.mul(out, 8)); orbit.target.set(...q); cam.position.set(p[0] + 160 * (p[0] < -1 ? -1 : 1), p[1] - 240, p[2] + 110); cam.zoom = height / 74; cam.updateProjectionMatrix(); orbit.update(); hint(`${jointName(id)}, pulled apart. Drag to look around.`); apply();
}

// ------------------------------------------------------------------ build and pose
function stale() { if (built) { $('sum').textContent = 'Settings changed. Build again to update.'; built.stale = true; } }
function back() { if (!source) return; job('Going back', async () => { const p = points, mine = [...own]; showWhole({ ...(await ask('turn', { by: [0, 0, 0], height })) }); mine.forEach(k => own.add(k)); points = p; makeDots(); showJoints(); draw(); }); }
$('back').onclick = back;
$('build').onclick = () => job('Cutting the joints', async () => { const at = picked, close = closeUp; const cfg = config(); showBuild(await ask('build', { points, cfg, wear: { join: $('joinWear').checked, items: wears.map(w => ({ id: w.id, fit: w.fit })) } }), fileName, cfg); if (at) { pick(at); if (close) lookAt(at); } });
$('test').onclick = () => job('Making the test arm', async () => { const cfg = config(); showBuild(await ask('test', { cfg }), 'test-arm', cfg); });
$('testhip').onclick = () => job('Making the test hip', async () => showBuild(await ask('testhip', { type: { tbar: 'tbar', axle: 'axle', ball: 'hip-ball', barbell: 'barbell' }[types.hipL] || 'tdisc', cfg: config() }), 'test-hip'));
function showBuild(b, name, cfg = config()) {
  b.cfg = cfg;
  clear(); closeUp = null; built = b; b.file = name; b.byId = Object.fromEntries(b.joints.map(j => [j.id, j])); pose = {}; b.meshes = [];
  b.parts.forEach((p, i) => add(p, /^Hip link /.test(p.name) ? mats.hw : / link /.test(p.name) ? mats.b : i % 2 ? mats.b : mats.a)); b.hardware.forEach(h => add(h, h.metal ? mats.metal : mats.hw)); b.wear ||= []; { const hold = b.parts.some(p => p.name === 'Pelvis') ? 'Pelvis' : b.parts.some(p => p.node === 'Torso') ? 'Torso' : null; b.wear.forEach(w => { w.node = hold; add(w, mats.soft); b.meshes.at(-1).wear = true; }); } $('wearRow').hidden = !b.wear.length; $('showWear').checked = true;
  function add(p, m) { const g = geo(p), o = new THREE.Mesh(g, m), c = g.boundingBox.getCenter(new THREE.Vector3()); o.matrixAutoUpdate = false; world.add(o); b.meshes.push({ o, name: p.name, node: p.node, half: p.name === 'Torso front' ? -1 : p.name === 'Torso back' ? 1 : 0, c: [c.x, c.y, c.z] }); }
  const bad = b.joints.filter(j => !j.ok), good = b.joints.length - bad.length, moves = b.nodes.reduce((s, n) => s + n.dofs.length, 0);
  $('sum').textContent = `${moves} points of movement, ${b.parts.length} parts`;
  const tight = b.nodes.flatMap(n => n.dofs.filter(d => d.limit[1] - d.limit[0] < .7 * (d.max - d.min)).map(d => `${n.name}: ${d.name.toLowerCase()} is limited to ${d.limit[0]}° to ${d.limit[1]}° before parts touch.`));
  $('report').replaceChildren(...bad.map(j => el('li', `${j.label} was left solid: ${j.note}.`, 'bad')), ...b.joints.filter(j => j.swapped).map(j => el('li', `${j.label}: ${j.swapped}`)), ...b.warn.map(t => el('li', t)), ...tight.map(t => el('li', t)));
  if (!$('report').children.length) $('report').append(el('li', 'Every joint built and moves through its full range.'));
  if (b.studs > 1) $('report').append(el('li', `The torso halves snap together with ${b.studs} studs.`)); if (b.wear.length) $('report').append(el('li', `${b.wear.map(w => w.name).join('; ')}: print in flexible resin or TPU.`));
  if (b.hollow) $('report').append(el('li', `The torso is hollow with a ${b.hollow.wall} mm wall, which uses ${b.hollow.saved}% less material.`));
  $('dofs').replaceChildren(...b.nodes.flatMap(n => n.dofs.map(d => { const l = el('label', null, 'dof'), v = el('span', '0°'), i = el('input'); i.type = 'range'; i.min = d.limit[0]; i.max = d.limit[1]; i.value = 0; i.id = 'pose-' + d.id.replace(/\W+/g, '-'); i.oninput = () => { pose[d.id] = +i.value; v.textContent = i.value + '°'; apply(); }; d.show = q => { i.value = q; pose[d.id] = +i.value; v.textContent = i.value + '°'; }; l.append(el('span', n.name + (n.dofs.length > 1 || /Shoulder/.test(n.name) ? ', ' + d.name.toLowerCase() : '')), v, i); return l; })));
  $('rodBox').hidden = !b.rods.length; $('rods').replaceChildren(...b.rods.map(r => { const t = el('tr'); t.append(el('td', r.joint), el('td', r.mm.toFixed(1) + ' mm')); return t; }));
  $('clearNote').textContent = `Your printer can be off by ±${(b.joints.find(j => j.ok)?.accuracy ?? 0).toFixed(2)} mm, so each gap can end up that much smaller or bigger.`;
  $('clear').tBodies[0].replaceChildren(...b.joints.filter(j => j.ok).map(j => { const f = j.fits.filter(f => !f.grips).sort((a, b) => a.least - b.least)[0], t = el('tr'); t.append(el('td', j.label), el('td', f.gap.toFixed(2) + ' mm'), el('td', `${Math.max(0, f.least).toFixed(2)} to ${f.most.toFixed(2)} mm`), el('td', j.advice, j.state === 'binds' ? 'bad' : '')); ['', 'Gap each side', 'After printing', ''].forEach((l, i) => { t.cells[i].dataset.l = l; }); return t; }));
  { let lo = 1e9, hi = -1e9; for (const m of b.meshes) { lo = Math.min(lo, m.o.geometry.boundingBox.min.z); hi = Math.max(hi, m.o.geometry.boundingBox.max.z); } b.tall = hi - lo; }
  showJoints();
  $('how').replaceChildren(...steps(b).map(t => el('li', t))); $('s4').hidden = false; $('saved').textContent = ''; $('explode').value = 0; const f = $('explode'); f.value = 0; look('free'); hint('Dark parts are printed connectors.' + (b.rods.length ? ' Yellow parts are metal rod.' : '') + (b.wear.length ? ' Green is soft clothing.' : ''));
  if (name === 'test-hip') { orbit.target.set(0, 0, 18); cam.position.set(120, -260, 100); cam.zoom = 2; cam.updateProjectionMatrix(); orbit.update(); }
  if (name === 'test-arm') { orbit.target.set(8, 0, 22); cam.position.set(170, -240, 110); cam.zoom = 2.2; cam.updateProjectionMatrix(); orbit.update(); }
  apply(); if (matchMedia('(max-width:800px)').matches) $('s4').scrollIntoView();
}
function apply() {
  if (!built) return; const mat = {}, k = +$('explode').value / 100 * .9, mid = closeUp ? closeUp.p : built.file.startsWith('test-') ? [0, 0, 22] : [0, 0, height * .6];
  const get = n => { if (mat[n.id]) return mat[n.id]; const up = built.nodes.find(x => x.id === n.parent); let m = up ? get(up) : rotAbout([0, 0, 0], [0, 0, 1], 0); for (const d of n.dofs) if (pose[d.id]) m = matMul(m, rotAbout(d.p, d.axis, pose[d.id])); return mat[n.id] = m; };
  for (const n of built.nodes) get(n);
  mats.b.color.setHex(k || closeUp ? grey[1] : grey[0]); // together, the figure is one colour, as it will be printed
  for (const { o, name, node, c, half, wear } of built.meshes) { o.visible = wear ? !closeUp && $('showWear').checked : !closeUp || closeUp.shows(name, node); const s = closeUp ? closeUp.push(name, node, c, k) : V.mul(V.sub(c, mid), k), t = rotAbout([0, 0, 0], [0, 0, 1], 0); if (closeUp) { t[12] = s[0]; t[13] = s[1]; t[14] = s[2]; } else { t[12] = s[0] * 1.2; t[13] = s[1] * 1.5 + half * k * 26 - (wear ? k * 75 : 0); t[14] = s[2] * .6; } o.matrix.fromArray(matMul(t, mat[node] || rotAbout([0, 0, 0], [0, 0, 1], 0))); o.matrixWorldNeedsUpdate = true; }
  if (!built.file.startsWith('test-') && !closeUp) { cam.zoom = 1 / (1 + k * .55); cam.updateProjectionMatrix(); }
  draw();
}
$('explode').oninput = apply; $('showWear').onchange = apply;
const setAll = f => { for (const n of built.nodes) for (const d of n.dofs) d.show(f(d.id)); apply(); };
$('rest').onclick = () => { if (closeUp) lookAt(null); $('explode').value = 0; setAll(() => 0); };
$('act').onclick = () => { if (closeUp) lookAt(null); $('explode').value = 0; const p = found.kind !== 'person' && !built.file.startsWith('test-') ? { 'Head.turn': 20, 'armL.swing': found.kind === 'ape' ? 45 : 28, 'armR.swing': -18, 'Forearm left.bend': 25, 'Hand left.bend': 25, 'Thigh left.kick': -20, 'Thigh right.kick': 25, 'Shin right.bend': 20, 'Foot right.bend': 12, 'Shin left.bend': 10, 'Tail.turn': 15 } : { 'Head.turn': 25, 'Shoulder link right.swing': 75, 'armR.raise': 15, 'Forearm right.bend': 35, 'Shoulder link left.swing': -20, 'armL.raise': 30, 'Forearm left.bend': 70, 'Thigh left.kick': 40, 'Shin left.bend': 45, 'Thigh right.kick': -15, 'Shin right.bend': 10, 'armL.swing': -20, 'armR.swing': 75, 'Thigh left.spread': 12, 'Upper arm right.turn': 0 }; setAll(id => p[id] || 0); };

const steps = b => buildSteps({ ...b, nameOf: k => KINDS[k].name }).map(s => `${s.title}: ${s.text.join(' ')}${s.metal ? ' ' + s.metal : ''}`);

// ------------------------------------------------------------------ the build guide
/** Photographs the built figure for the guide, then puts the view back as it was. */
async function takeShots(b, steps) {
  const keep = { pose: { ...pose }, explode: $('explode').value, view, closeUp, target: orbit.target.clone(), at: cam.position.clone(), zoom: cam.zoom, hint: $('hint').textContent, rot: orbit.enableRotate, bg: scene.background };
  const ratio = gl.getPixelRatio(), out = { parts: new Map(), steps: [] }, v = new THREE.Vector3(), shown = () => b.meshes.filter(m => m.o.visible), C = document.createElement('canvas'), pause = () => new Promise(r => setTimeout(r));
  const corners = m => { const q = m.o.geometry.boundingBox, l = []; for (const x of [q.min.x, q.max.x]) for (const y of [q.min.y, q.max.y]) for (const z of [q.min.z, q.max.z]) l.push(new THREE.Vector3(x, y, z).applyMatrix4(m.o.matrix)); return l; };
  /** Frames what is visible, or a window of `half` mm round the target, and returns a JPEG. */
  const snap = (w, h, dir, half, about) => {
    gl.setPixelRatio(1); gl.setSize(w, h, false); const mid = about || new THREE.Vector3(), pts = half ? null : shown().flatMap(corners); if (pts) { const box = new THREE.Box3().setFromPoints(pts); box.getCenter(mid); }
    cam.zoom = 1; cam.position.copy(mid).add(v.set(...dir).normalize().multiplyScalar(500)); cam.up.set(0, 0, 1); cam.lookAt(mid); cam.updateMatrixWorld(); let X = half * w / h, Y = half, cx = 0, cy = 0;
    if (pts) { let a = 1e9, c = -1e9, d = 1e9, e = -1e9; for (const p of pts) { p.applyMatrix4(cam.matrixWorldInverse); a = Math.min(a, p.x); c = Math.max(c, p.x); d = Math.min(d, p.y); e = Math.max(e, p.y); } Y = Math.max((e - d) / 2, (c - a) / 2 * h / w) * 1.05; X = Y * w / h; cx = (a + c) / 2; cy = (d + e) / 2; }
    cam.left = cx - X; cam.right = cx + X; cam.top = cy + Y; cam.bottom = cy - Y; cam.updateProjectionMatrix(); key.position.copy(cam.position).add(v.set(-60, 0, 160)); key.target.position.set(0, 0, 0); key.target.updateMatrixWorld(); world.updateMatrixWorld(true); gl.render(scene, cam);
    C.width = w; C.height = h; const g = C.getContext('2d'); g.fillStyle = '#f6ece7'; g.fillRect(0, 0, w, h); g.drawImage(gl.domElement, 0, 0, w, h); const s = atob(C.toDataURL('image/jpeg', .86).split(',')[1]), data = new Uint8Array(s.length); for (let i = 0; i < s.length; i++) data[i] = s.charCodeAt(i); return { w, h, data };
  };
  const spot = p => { v.copy(p).project(cam); return { x: (v.x + 1) / 2, y: (1 - v.y) / 2 }; }, middle = m => { const q = m.o.geometry.boundingBox.getCenter(new THREE.Vector3()); return q.applyMatrix4(m.o.matrix); };
  /** Can the camera see any of this piece, or is it behind another? Tries a spread of its own points. */
  const eye = new THREE.Raycaster(), clearView = m => { const g = m.o.geometry.attributes.position, list = shown().map(q => q.o); let seen = 0; for (let i = 0; i < 9; i++) { v.fromBufferAttribute(g, Math.floor(g.count * (i + .5) / 9)).applyMatrix4(m.o.matrix); eye.setFromCamera(new THREE.Vector2(...v.project(cam).toArray()), cam); if (eye.intersectObjects(list, false)[0]?.object === m.o) seen++; } return seen > 1; };
  try {
    closeUp = null; pose = {}; $('explode').value = 0; apply(); out.cover = snap(1100, 1180, [.5, -.85, .16]);
    $('explode').value = 55; apply(); const apart = snap(1240, 1180, [.42, -.9, .12]); out.apart = { img: apart, tags: b.meshes.filter(m => !b.hardware.some(h => h.name === m.name)).map(m => ({ name: m.name, ...spot(middle(m)) })) }; await pause();
    $('explode').value = 0; apply(); for (const m of b.meshes) { if (b.hardware.some(h => h.name === m.name && h.metal)) continue; for (const q of b.meshes) q.o.visible = q === m; out.parts.set(m.name, snap(300, 260, /back$/.test(m.name) ? [-.5, .85, .25] : [.5, -.85, .25])); if (out.parts.size % 8 === 0) await pause(); }
    for (const s of steps) {
      const n = s.id && b.nodes.filter(n => n.name === b.byId[s.id].label).at(-1), hs = b.meshes.filter(m => m.half);
      if (s.kind === 'clothing') { closeUp = null; $('explode').value = 0; apply(); const low = /^(Pelvis|Hip|Thigh|Knee|Lower thigh|Shin|Foot|Boot)/; for (const m of b.meshes) m.o.visible = !!m.wear || low.test(m.name); const g = b.meshes.filter(m => m.wear); for (const m of g) { const q = m.o.matrix.clone(); q.elements[14] += height * .3; m.o.matrix.copy(q); m.o.matrixWorldNeedsUpdate = true; } const img = snap(720, 700, [.4, -.88, .3]); out.steps.push({ img, tags: g.map(m => ({ name: m.name, ...spot(middle(m)) })) }); apply(); continue; }
      if (!n && hs.length === 2) { closeUp = null; $('explode').value = 35; apply(); for (const m of b.meshes) m.o.visible = !!m.half; const img = snap(720, 560, [.8, -.42, .3]); out.steps.push({ img, tags: hs.map(m => ({ name: m.name, ...spot(middle(m)) })) }); continue; }
      if (!n) { out.steps.push(null); continue; }
      lookAt(s.id); if (!closeUp) { out.steps.push(null); continue; } apply();
      const p = closeUp.p, kid = b.meshes.find(m => m.name === n.id), k = .45 * .9, moved = closeUp.push(kid.name, n.id, kid.c, k), away = V.norm(V.len(moved) > .1 ? moved : V.sub(kid.c, p)), at = V.add(p, V.mul(moved, .45)), up = Math.abs(away[2]) > .7, half = Math.min(Math.max(height * .15, 13), 24);
      // look from where a rod is seen side-on, not as a dot
      const rod = n.dofs[0].axis, dirs = up ? [[.62, -.8, .22], [-.62, -.8, .22], [.15, -.97, .2]] : [[away[0] < -.3 ? -.45 : .45, -.85, .35]], dir = b.byId[s.id].key.match(/hinge|rocker/) ? dirs.sort((x, y) => Math.abs(V.dot(V.norm(x), rod)) - Math.abs(V.dot(V.norm(y), rod)))[0] : dirs[0];
      const img = snap(720, 560, dir, half, new THREE.Vector3(...at)), tags = [], put = (name, q) => tags.push({ name, ...spot(new THREE.Vector3(...q)) });
      put(kid.name, V.add(V.add(p, moved), V.mul(away, half * .42))); { const top = b.nodes.find(x => x.name === n.name); const par = b.meshes.find(m => m.name === top.parent) || b.meshes.find(m => m.node === top.parent); if (par) put(par.name, V.sub(p, V.mul(away, half * .5))); }
      for (const m of b.meshes) if (m.o.visible && m !== kid && !m.wear && (/ link /.test(m.name) || b.hardware.some(h => h.name === m.name && !h.metal)) && clearView(m)) tags.push({ name: m.name, ...spot(middle(m)) });
      out.steps.push({ img, tags }); await pause();
    }
  } finally {
    pose = keep.pose; closeUp = keep.closeUp; view = keep.view; $('explode').value = keep.explode; gl.setPixelRatio(ratio); size(); orbit.enableRotate = keep.rot; orbit.target.copy(keep.target); cam.position.copy(keep.at); cam.zoom = keep.zoom; cam.updateProjectionMatrix(); orbit.update(); hint(keep.hint); apply(); cam.zoom = keep.zoom; cam.updateProjectionMatrix(); draw();
  }
  return out;
}
const niceName = n => { const t = n.replace(/[-_]+/g, ' ').trim(); return t.charAt(0).toUpperCase() + t.slice(1); };
async function guide(b) {
  const c = b.cfg, steps = buildSteps({ ...b, nameOf: k => KINDS[k].name }), shots = await takeShots(b, steps);
  return makeGuide({ title: niceName(b.file), height: Math.round(b.tall), material: c.material === 'mix' ? 'a hard and flexible resin mix' : MATERIALS[c.material].label.toLowerCase(), rod: c.rod, accuracy: c.accuracy, b, steps, shots });
}

// ------------------------------------------------------------------ save
async function give(blob, name, done, ask) {
  const say = t => { $('saved').textContent = t; }, dl = await window.claude?.use?.('downloads').catch(() => null);
  if (!dl && !window.claude) { // running from a file on your own computer
    const a = document.createElement('a'); a.href = URL.createObjectURL(blob); a.download = name; a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 60000); return say((/JointSmithApp/.test(navigator.userAgent) ? ask : 'Saved to your downloads folder.') + done);
  }
  if (!dl) return say('Saving is not available in this view. Open the page on claude.ai in a browser.');
  try { await dl.save({ filename: name, data: blob }); say('Saved.' + done); } catch (e) { say(e.code === 'declined' ? 'Not saved.' : 'Could not save: ' + (e.message || e.code)); }
}
$('guide').onclick = () => job('Drawing the build guide', async () => { const b = built; await give(new Blob([await guide(b)], { type: 'application/pdf' }), b.file + '-build-guide.pdf', ' Print it at 100% so the rods are the right size.', 'Choose where to save the guide.'); });
$('save').onclick = () => job('Drawing the build guide', async () => {
  const b = built, files = []; let pdf = null; try { pdf = await guide(b); } catch (e) { console.error('guide', e); }
  busy('Packing the parts');
  for (const p of [...b.parts, ...b.hardware.filter(h => !h.metal), ...b.wear]) files.push([`${b.file}/${b.wear.includes(p) ? 'Soft-' : ''}${p.name.replace(/[ ,]+/g, '-')}.stl`, stl(p, p.name)]);
  if (pdf) files.push([`${b.file}/Build-guide.pdf`, pdf]);
  const c = b.cfg, text = [`${b.file}: parts from JointSmith`, '', `Printing in ${MATERIALS[c.material].label.toLowerCase()}, printer accuracy ±${c.accuracy} mm${b.rods.length ? `, ${c.rod} mm metal rod` : ''}.`, 'All files are in millimetres. Print at 100%.', ...(b.wear.length ? ['Files that start with Soft- are clothing. Print them in flexible resin or TPU.'] : []), ...(b.rods.length ? ['', 'RODS TO CUT'] : []), ...b.rods.map(r => `${r.joint}: ${r.mm.toFixed(1)} mm (glue ${r.glue})`), '', 'CLEARANCES (each side, and the range after printing)', ...b.joints.filter(j => j.ok).flatMap(j => [`${j.label}: ${j.type}, ${j.size}`, ...j.fits.map(f => `   ${f.name}: ${f.gap.toFixed(2)} mm (${f.least.toFixed(2)} to ${f.most.toFixed(2)})`), `   ${j.advice}`]), '', 'CONNECTORS', ...b.hardware.filter(h => !h.metal).map(h => `${h.name}: ${h.glue ? h.pin ? 'push in, ' + h.glue : 'glue into ' + h.glue : 'pushes in until it clicks'}`), '', 'PUTTING IT TOGETHER', ...steps(b).map((s, i) => `${i + 1}. ${s}`), ''].join('\r\n');
  files.push([`${b.file}/Assembly.txt`, new TextEncoder().encode(text)]);
  const blob = zip(files); if (new URLSearchParams(location.search).has('selftest')) { window.lastZip = blob; }
  await give(blob, b.file + '-parts.zip', pdf ? ' Unzip it, start with Build-guide.pdf, and open the STL files in your slicer.' : ' Unzip it and open the STL files in your slicer. The picture guide could not be drawn, so follow Assembly.txt.', 'Choose where to save the zip.');
});

look('front'); job('Loading the sample figure', () => load(sample(), 'Sample figure'));
