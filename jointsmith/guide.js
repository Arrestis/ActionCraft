// The build guide: a small PDF writer, and the pages it fills. Everything happens on this device.
const REG = '278 278 355 556 556 889 667 191 333 333 389 584 278 333 278 278 556 556 556 556 556 556 556 556 556 556 278 278 584 584 584 556 1015 667 667 722 722 667 611 778 722 278 500 667 556 833 722 778 667 778 722 667 611 722 667 944 667 667 611 278 278 278 469 556 333 556 556 500 556 556 278 556 556 222 222 500 222 833 556 556 556 556 333 500 278 556 500 722 500 500 500 334 260 334 584'.split(' ').map(Number);
const BOLD = '278 333 474 556 556 889 722 238 333 333 389 584 278 333 278 278 556 556 556 556 556 556 556 556 556 556 333 333 584 584 584 611 975 722 722 722 722 667 611 778 722 278 556 722 611 833 722 778 667 778 722 667 611 722 667 944 667 667 611 333 278 333 584 556 333 556 611 556 611 556 333 611 611 278 278 556 278 889 611 611 611 611 389 556 333 611 556 778 556 556 500 389 280 389 584'.split(' ').map(Number);
const ODD = { '\u2019': 146, '\u2018': 145, '\u201c': 147, '\u201d': 148, '\u2022': 149, '\u2013': 150, '\u2026': 133 }, K = 72 / 25.4;
const code = c => ODD[c] ?? (c.charCodeAt(0) < 256 ? c.charCodeAt(0) : 63);
const n2 = x => +x.toFixed(2);

/** A4 pages measured in millimetres from the top left. */
class Pdf {
  constructor(title) { this.title = title; this.pages = []; this.images = []; this.W = 210; this.H = 297; }
  page() { this.pages.push([]); return this; }
  put(s) { this.pages.at(-1).push(s); }
  width(t, size, bold) { let w = 0; for (const c of t) { const k = c.codePointAt(0); w += (bold ? BOLD : REG)[k - 32] ?? 556; } return w * size / 1000 / K; }
  wrap(t, size, wide, bold) { const out = []; for (const para of String(t).split('\n')) { let line = ''; for (const word of para.split(' ')) { const next = line ? line + ' ' + word : word; if (line && this.width(next, size, bold) > wide) { out.push(line); line = word; } else line = next; } out.push(line); } return out; }
  line(t, x, y, size, { bold, color = [.17, .13, .11] } = {}) { const s = [...t].map(c => { const k = code(c); return k === 40 || k === 41 || k === 92 ? '\\' + String.fromCharCode(k) : k > 126 ? '\\' + k.toString(8).padStart(3, '0') : String.fromCharCode(k); }).join(''); this.put(`${color.map(n2).join(' ')} rg BT /${bold ? 'B' : 'R'} ${size} Tf ${n2(x * K)} ${n2((this.H - y) * K)} Td (${s}) Tj ET`); }
  /** Wrapped text; y is the first baseline. Returns the baseline after the last line. */
  text(t, x, y, size, wide, o = {}) { const lead = o.lead || size * 1.38 / K; for (const l of this.wrap(t, size, wide, o.bold)) { this.line(l, x, y, size, o); y += lead; } return y; }
  rect(x, y, w, h, color, stroke) { this.put(stroke ? `${color.map(n2).join(' ')} RG ${stroke} w ${n2(x * K)} ${n2((this.H - y - h) * K)} ${n2(w * K)} ${n2(h * K)} re S` : `${color.map(n2).join(' ')} rg ${n2(x * K)} ${n2((this.H - y - h) * K)} ${n2(w * K)} ${n2(h * K)} re f`); }
  dot(x, y, r, color) { const X = x * K, Y = (this.H - y) * K, R = r * K, c = .5523 * R, f = (...a) => a.map(n2).join(' '); this.put(`${color.map(n2).join(' ')} rg ${f(X + R, Y)} m ${f(X + R, Y + c, X + c, Y + R, X, Y + R)} c ${f(X - c, Y + R, X - R, Y + c, X - R, Y)} c ${f(X - R, Y - c, X - c, Y - R, X, Y - R)} c ${f(X + c, Y - R, X + R, Y - c, X + R, Y)} c f`); }
  tag(n, x, y, r = 2.7) { const s = String(n), z = r * 2.9; this.dot(x, y, r, [.17, .13, .11]); this.line(s, x - this.width(s, z, true) / 2, y + z * .35 / K, z, { bold: true, color: [1, 1, 1] }); }
  image(img, x, y, w) { let i = this.images.indexOf(img); if (i < 0) i = this.images.push(img) - 1; const h = w * img.h / img.w; this.put(`q ${n2(w * K)} 0 0 ${n2(h * K)} ${n2(x * K)} ${n2((this.H - y - h) * K)} cm /I${i} Do Q`); return h; }
  bytes() {
    const enc = new TextEncoder(), out = [], at = [], objs = 5 + this.pages.length * 2 + this.images.length; let len = 0;
    const add = d => { const u = typeof d === 'string' ? enc.encode(d) : d; out.push(u); len += u.length; }, obj = (i, head, body) => { at[i] = len; add(`${i} 0 obj\n${head}`); if (body) { add('\nstream\n'); add(body); add('\nendstream'); } add('\nendobj\n'); };
    const utf = '<FEFF' + [...Array(this.title.length)].map((_, i) => this.title.charCodeAt(i).toString(16).padStart(4, '0')).join('') + '>', pg = i => 6 + i * 2, im = i => 6 + this.pages.length * 2 + i;
    add('%PDF-1.4\n'); obj(1, '<< /Type /Catalog /Pages 2 0 R /Lang (en) /ViewerPreferences << /PrintScaling /None /DisplayDocTitle true >> >>'); obj(2, `<< /Type /Pages /Count ${this.pages.length} /Kids [${this.pages.map((_, i) => pg(i) + ' 0 R').join(' ')}] >>`);
    obj(3, '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>'); obj(4, '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>'); obj(5, `<< /Title ${utf} /Producer (JointSmith) >>`);
    this.pages.forEach((p, i) => { const s = enc.encode(p.join('\n')); obj(pg(i), `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${n2(this.W * K)} ${n2(this.H * K)}] /Contents ${pg(i) + 1} 0 R /Resources << /Font << /R 3 0 R /B 4 0 R >> /XObject << ${this.images.map((_, k) => `/I${k} ${im(k)} 0 R`).join(' ')} >> >> >>`); obj(pg(i) + 1, `<< /Length ${s.length} >>`, s); });
    this.images.forEach((m, i) => obj(im(i), `<< /Type /XObject /Subtype /Image /Width ${m.w} /Height ${m.h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length ${m.data.length} >>`, m.data));
    const x = len; add(`xref\n0 ${objs + 1}\n0000000000 65535 f \n${Array.from({ length: objs }, (_, i) => String(at[i + 1]).padStart(10, '0') + ' 00000 n \n').join('')}trailer\n<< /Size ${objs + 1} /Root 1 0 R /Info 5 0 R >>\nstartxref\n${x}\n%%EOF\n`);
    const u = new Uint8Array(len); let o = 0; for (const p of out) { u.set(p, o); o += p.length; } return u;
  }
}

const bare = s => s.replace(/ (left|right)( upper| middle| lower)?$/, '$2'), low = s => s.charAt(0).toLowerCase() + s.slice(1), join = l => l.length < 2 ? l.join('') : l.slice(0, -1).join(', ') + ' and ' + l.at(-1);

/** The order to build in, one entry for each kind of joint: hands and feet first, then the limbs, then the body. */
export function buildSteps(b) {
  const good = b.joints.filter(j => j.ok), halves = b.parts.some(p => p.name === 'Torso back'), order = ['wrist', 'elbow', 'bicep', 'ankle', 'knee', 'thigh', 'tail', 'shoulder', 'waist', 'hip', 'neck'], out = [];
  const kindOf = id => /[a-z][LR]$/.test(id) ? id.slice(0, -1) : id, hw = b.hardware.filter(h => !h.metal), first = halves ? ['shoulder', 'waist', 'neck'] : [];
  const groups = []; for (const k of order) for (const j of good.filter(j => kindOf(j.id) === k)) { const g = groups.find(g => g.kind === k && g.key === j.key && !!g.rod === !!rodsOf(j).length); g ? g.list.push(j) : groups.push({ kind: k, key: j.key, list: [j], rod: rodsOf(j).length }); }
  function rodsOf(j) { return b.rods.filter(r => r.joint === j.label); }
  for (const g of groups) {
    const j = g.list[0], pair = g.list.length > 1, nodes = b.nodes.filter(n => n.name === j.label), top = nodes[0], end = nodes.at(-1); if (!top) continue;
    const name = n => n === 'Torso' ? 'torso' : low(pair ? bare(n) : n), child = name(end.id), parent = name(top.parent), each = pair ? 'each ' : 'the ', cols = hw.filter(h => g.list.some(q => h.name.startsWith(q.label + ' ring'))), host = cols[0]?.node, peg = host && name(host === top.id ? top.parent : top.id);
    const rods = g.list.flatMap(rodsOf), shared = b.rods.filter(r => r.joint === bare(j.label) + 's'), all = [...rods, ...shared], items = [...new Set(g.list.flatMap(q => b.nodes.filter(n => n.name === q.label).flatMap(n => [n.parent, n.id])).flatMap(n => n === 'Torso' && halves ? ['Torso front', 'Torso back'] : [n]))];
    for (const h of hw) if (g.list.some(q => h.name.startsWith(q.label + ' ')) || g.kind === 'hip' && /^Hip (barbell|axle)$/.test(h.name)) items.push(h.name);
    const t = [], clip = (what, where) => t.push(`Clip the two ring halves round ${what}, just behind its wide end. Push peg and halves together into ${where}, as far as they go.`, 'If it turns, take it out, put a little glue on the outside of the ring halves only, and push it back in. Glue on the peg would lock the joint.');
    const mm = r => r.mm.toFixed(1) + ' mm', metal = !all.length ? '' : new Set(all.map(mm)).size === 1 ? `Metal rod: ${mm(all[0])}${rods.length > 1 ? ' each' : ''}.` : `Metal rod: ${join(all.map(r => `${mm(r)} on the ${r.joint.split(' ').at(-1)}`))}.`;
    if (g.key === 'collar') cols.length ? clip(`the peg on ${each}${peg}`, `the socket in the ${name(host)}`) : t.push(`The peg on the ${child} sits between the two torso halves. Lay it in the back half before you close the torso.`);
    else if (g.key === 'tucked') { if (cols.length) clip('the peg under the neck', 'the socket deep inside the shirt collar'); else t.push('Glue the rod into the hole under the neck. Lower the head into the shirt collar so the rod drops into the torso. Keep glue out of the torso.'); t.push('The head turns about 25° each way.'); }
    else if (g.key === 'rodpin') t.push(`Glue the rod into ${each}${child} only. When it has set, push the other end into the ${parent}. That end stays dry, so it can turn.`);
    else if (g.key === 'hinge' || g.key === 'rocker') t.push(`Slide the tongue on ${each}${child} into the slot in the ${parent} and line up the holes.`, 'Push the rod in from the side with the open hole. It should bend freely before you glue. Then put one small drop at the open end of the hole only.');
    else if (g.key === 'disc' || g.key === 'tdisc') { const link = b.nodes.find(n => n.name === j.label && / link /.test(n.id)); clip(`the peg on ${each}${name(link.id)}`, g.kind === 'hip' ? `its side of the hole through the ${parent}` : `the shoulder socket in the ${parent}`); t.push(`Slide the ${child} over the flat end of the link. Push the rod in from the back, and put one small drop of glue at the open end only.`); }
    else if (g.key === 'swing') { if (shared.length) t.push(`One rod goes right through the body and carries both legs. Glue it into one leg only. When it has set, pass it through the body and press the other leg on tight, so each leg can still turn by itself.`); else if (cols.length) clip(`the peg on ${each}${child}`, `the socket in the side of the ${parent}`); else t.push(`Glue the rod into ${each}${child} only. When it has set, push the other end into the side of the ${parent}, with no glue there.`); }
    else if (g.key === 'ball' && (g.kind === 'shoulder' || g.kind === 'hip')) t.push(`Glue the plain end of each ball stud into its hole in the ${parent} and let it set.`, `Clip the ring halves round the stem, behind the ball. Push the ball into its seat in the ${child}, then glue only the outside of the ring halves.`);
    else if (g.key === 'ball') t.push(`Clip the ring halves round the stem, behind the ball. Push the ball into its seat in the ${host ? name(host) : parent}, then glue only the outside of the ring halves.`, 'If the ball is floppy, a thin coat of clear varnish on it tightens the hold.');
    else if (g.key === 'barbell') t.push('Slide the barbell through the crotch and glue its middle there. Let it set.', 'Clip the ring halves round each stem, behind the ball. Push each ball into its thigh, then glue only the outside of the ring halves.');
    else if (g.key === 'tbar') t.push('Slide the axle through the crotch and glue it there. Let it set.', 'Fit the ring halves on each end of the axle, then push a thigh on each side and glue the rings into the thighs. Keep glue off the axle ends.');
    const caught = halves && first.includes(g.kind) && !cols.length; if (caught && g.key === 'disc') t.splice(0, t.length, `Do this once the torso is closed. Slide each ${bare(end.id).toLowerCase()} over the flat end of its link.`, 'Push the rod in from the back, and put one small drop of glue at the open end only.');
    const kind = b.nameOf(g.kind); out.push({ kind: g.kind, id: j.id, title: pair ? kind + 's' : /[LR]$/.test(j.id) && kindOf(j.id) !== j.id ? j.label : kind, text: t, metal, items, caught, whole: g.key !== 'disc' });
  }
  if (halves) { // the pegs that sit on the seam go in before the torso is closed, so those joints need no rings
    const held = out.filter(s => s.caught), rest = out.filter(s => !(s.caught && s.whole)), links = b.parts.filter(p => /^Shoulder link/.test(p.name)).map(p => p.name), pegs = [...(held.some(s => s.kind === 'shoulder') ? ['the pegs on both shoulder links'] : []), ...(held.some(s => s.kind === 'waist') ? ['the peg on top of the pelvis'] : []), ...(held.some(s => s.kind === 'neck') ? ['the peg under the neck'] : [])];
    const close = { kind: 'torso', title: 'Close the torso', text: [...(pegs.length ? [`Lay the back half flat. Rest ${join(pegs)} in their grooves.`] : []), 'Bring the front half down so its pins drop into the holes in the back half. Nothing should need forcing.', 'Hold it shut and check that everything turns. Then open it, put a thin line of glue on the flat edges and the pins only, and close it for good. Keep glue away from the pegs. Clamp it lightly until it sets.', 'To hide the join, fill the line down the sides with putty or resin and sand it smooth.'], metal: '', items: ['Torso front', 'Torso back', ...links, ...held.filter(s => s.whole).flatMap(s => s.items)] };
    const i = rest.findIndex(s => ['shoulder', 'waist', 'hip', 'neck'].includes(s.kind)); return i < 0 ? [...rest, close] : [...rest.slice(0, i), close, ...rest.slice(i)];
  }
  return out;
}

/** d: { title, height, material, rod, accuracy, b, steps, shots: { cover, apart: {img, tags}, parts: Map(name -> img), steps: [{img, tags}] } } */
export function makeGuide(d) {
  const { b, shots } = d, P = new Pdf(`${d.title} build guide`), ink = [.17, .13, .11], soft = [.42, .36, .33], hot = [.77, .32, .23], pale = [.965, .925, .905], L = 16, R = 194, wide = R - L;
  const printed = [...b.parts.map(p => ({ name: p.name, names: [p.name] }))], num = new Map();
  for (const h of b.hardware.filter(h => !h.metal)) { const base = h.name.replace(/ ring [12]$/, ' ring halves'), g = printed.find(q => q.name === base); g ? g.names.push(h.name) : printed.push({ name: base, names: [h.name], dark: true }); }
  printed.forEach((q, i) => q.names.forEach(n => num.set(n, i + 1))); const pieces = printed.reduce((s, q) => s + q.names.length, 0), moves = b.nodes.reduce((s, n) => s + n.dofs.length, 0);
  const head = t => { P.page(); P.line(t, L, 24, 20, { bold: true }); P.rect(L, 28.5, wide, .5, hot); return 37; };
  const bullets = (l, x, y, w, size = 10.5) => { for (const t of l) { P.dot(x + 1, y - 1.25, .7, hot); y = P.text(t, x + 4.5, y, size, w - 4.5) + 1.3; } return y; };
  const marks = (tags, x, y, w, img) => { const used = []; for (const t of tags) { const n = num.get(t.name); if (!n) continue; let X = x + t.x * w, Y = y + t.y * w * img.h / img.w; if (t.x < .02 || t.x > .98 || t.y < .02 || t.y > .98) continue; for (let k = 0; k < 6 && used.some(u => Math.hypot(u[0] - X, u[1] - Y) < 5.6); k++) { const u = used.find(u => Math.hypot(u[0] - X, u[1] - Y) < 5.6), a = Math.atan2(Y - u[1] || .01, X - u[0] || .01); X = u[0] + Math.cos(a) * 5.7; Y = u[1] + Math.sin(a) * 5.7; } if (used.some(u => u[2] === n)) continue; used.push([X, Y, n]); P.tag(n, X, Y); } };

  // cover
  P.page(); P.rect(0, 0, 210, 58, hot); { const size = P.width(d.title, 34, true) > wide ? Math.max(16, 34 * wide / P.width(d.title, 34, true)) : 34; P.line(d.title, L, 31, size, { bold: true, color: [1, 1, 1] }); } P.line('Build guide', L, 43, 17, { color: [1, 1, 1] });
  { const w = Math.min(wide, 192 * shots.cover.w / shots.cover.h); P.image(shots.cover, 105 - w / 2, 64, w); }
  { const facts = [['Height', `${d.height} mm`], ['Printed pieces', String(pieces)], ['Metal rods', String(b.rods.length)], ['Points of movement', String(moves)]]; facts.forEach(([a, v], i) => { const x = L + i * wide / 4; P.line(v, x, 270, 18, { bold: true }); P.line(a, x, 276, 9.5, { color: soft }); }); }

  // what you need
  let y = head('Before you start');
  P.line('Print', L, y, 13, { bold: true }); y = bullets([`Print every STL file at 100%. They are already in millimetres and lie ready to place. This figure was planned for ${d.material}, with a printer accurate to ±${d.accuracy} mm.`, 'Keep supports out of the sockets, the slots and the rod holes, and off the pegs.', ...(d.material === 'resin' ? ['Resin is brittle. For the dark connector pieces, use a tough resin or mix in some flexible resin.'] : ['Print the small connector pieces solid, with the pegs lying flat so the layers run along them.'])], L, y + 7, wide) + 3;
  P.line('Gather', L, y, 13, { bold: true }); y = bullets([...(b.rods.length ? [`${d.rod} mm metal rod, about ${Math.ceil((b.rods.reduce((s, r) => s + r.mm + 1.5, 0)) / 10) + 1} cm in total, and cutters for metal`] : []), 'Super glue, a toothpick to place small drops, and fine sandpaper', ...(b.rods.length ? [`A ${d.rod} mm drill bit to hold in your fingers and clear the holes`] : [])], L, y + 7, wide) + 3;
  P.line('Stay safe', L, y, 13, { bold: true }); y = bullets(['Wear eye protection when you cut rod, because the ends fly off. File the cut ends smooth.', ...(d.material === 'resin' ? ['Wear gloves until resin parts are washed and cured. Wet-sand resin so you do not breathe the dust.'] : []), 'Glue with a window open. The figure has small parts, so keep it away from young children.'], L, y + 7, wide) + 3;
  if (b.rods.length) {
    const title = again => { P.line(again ? 'Rods to cut, continued' : 'Rods to cut', L, y, 13, { bold: true }); y += 5.5; if (!again) y = P.text('The yellow bars are drawn at actual size if you print this page at 100%. Hold the rod against one to mark it.', L, y, 9.5, wide, { color: soft }) + 1.5; };
    if (y > 225) y = head('Rods to cut'); title();
    for (const r of [...b.rods].sort((a, c) => a.mm - c.mm)) { if (y > 278) { y = head('Before you start'); title(true); y += 2; } P.line(r.joint, L, y + 1.2, 10); P.line(`${r.mm.toFixed(1)} mm`, L + 50, y + 1.2, 10, { bold: true }); P.rect(L + 70, y - 1.1, r.mm, Math.max(d.rod, 1), [.93, .7, .12]); const note = `Glue ${r.glue}`, nx = L + 74 + Math.max(r.mm, 30); const lines = P.wrap(note, 8.5, R - nx); lines.forEach((l, i) => P.line(l, nx, y + 1.2 + i * 3.7, 8.5, { color: soft })); y += Math.max(6.2, 2.6 + lines.length * 3.7); }
  }

  // parts
  y = head('What each part is'); { const w = Math.min(wide, 168 * shots.apart.img.w / shots.apart.img.h), x = 105 - w / 2, h = P.image(shots.apart.img, x, y - 3, w); marks(shots.apart.tags, x, y - 3, w, shots.apart.img); y += h + 3; P.text('Tick each piece off as you clean it. Dark pieces are connectors, and yellow is metal rod. Left and right are the figure’s own left and right.', L, y, 10, wide, { color: soft }); }
  y = head('Parts checklist'); const cw = wide / 5; printed.forEach((q, i) => { const c = i % 5, x = L + c * cw; if (i && !c) { y += 40.5; if (y > 242) y = head('Parts checklist, continued'); } P.rect(x, y - 3, cw - 2.5, 38, pale); const img = shots.parts.get(q.names[0]); if (img) P.image(img, x + 1, y - 2, cw - 4.5); P.tag(i + 1, x + 4, y + 1); P.rect(x + cw - 7.6, y - 1.2, 3.4, 3.4, ink, .8); const lines = P.wrap(q.name + (q.names.length > 1 ? ` (${q.names.length})` : ''), 8.5, cw - 5); lines.slice(0, 3).forEach((l, k) => P.line(l, x + 1.6, y + 30.2 + k * 3.5, 8.5)); });

  // steps
  const prep = ['Wash, cure or clean every piece, and take off the supports. Sand the pegs lightly if they are rough.', 'Run the drill bit through each rod hole by hand.', 'Fit every joint dry first. If you paint the figure, keep paint out of the sockets and off the pegs, because it takes up the gap.'];
  y = head('Putting it together'); P.line('1. Get the pieces ready', L, y, 13, { bold: true }); y = bullets(prep, L, y + 7, wide) + 4;
  d.steps.forEach((s, i) => {
    const shot = shots.steps[i], iw = 82, ih = shot ? iw * shot.img.h / shot.img.w : 0, tx = shot ? L + iw + 7 : L, tw = R - tx, need = [...new Set(s.items.map(n => num.get(n)).filter(Boolean))].sort((a, c) => a - c), names = need.map(n => `${n} ${printed[n - 1].name}`).join(', ');
    let h = 8; for (const t of s.text) h += P.wrap(t, 10.5, tw - 4.5).length * 10.5 * 1.38 / K + 1.3; if (s.metal) h += P.wrap(s.metal, 10.5, tw, true).length * 5.2 + 1.5; h += P.wrap(names, 8.5, tw).length * 4.2 + 6; h = Math.max(h, ih + 8);
    if (y + h > 284) y = head('Putting it together, continued');
    P.line(`${i + 2}. ${s.title}`, L, y, 13, { bold: true }); const y0 = y + 4; if (shot) { P.image(shot.img, L, y0, iw); marks(shot.tags, L, y0, iw, shot.img); }
    let t = y + 7.2; t = bullets(s.text, tx, t, tw); if (s.metal) t = P.text(s.metal, tx, t + .5, 10.5, tw, { bold: true }) + 1; P.line('You need', tx, t + 1, 8.5, { bold: true, color: soft }); P.text(names, tx, t + 5, 8.5, tw, { color: soft }); y += h + 6;
  });
  { const l = ['Move every joint through its range, slowly, before the glue has fully set.', 'Leave it overnight before you pose it hard.']; if (y > 272) y = head('Putting it together, continued'); P.line(`${d.steps.length + 2}. Last checks`, L, y, 13, { bold: true }); bullets(l, L, y + 7, wide); }

  // fits
  y = head('How each joint should fit'); y = P.text(`Your printer can be off by ±${d.accuracy} mm, so each gap can end up that much smaller or bigger.`, L, y, 10, wide, { color: soft }) + 3; const cols = [L, L + 36, L + 76, L + 94, L + 126], row = () => ['Joint', 'Type', 'Gap', 'After printing', 'Moves'].forEach((t, i) => P.line(t, cols[i], y, 9, { bold: true, color: soft })); row(); y += 5.5;
  for (const j of b.joints.filter(j => j.ok)) { if (y > 276) { y = head('How each joint should fit, continued'); row(); y += 5.5; } const f = [...j.fits].filter(f => !f.grips).sort((a, c) => a.least - c.least)[0], dofs = b.nodes.filter(n => n.name === j.label).flatMap(n => n.dofs).map(q => `${q.name.toLowerCase()} ${q.limit[0]}° to ${q.limit[1]}°`), c = [[j.label], P.wrap(j.type, 9, 38), [f.gap.toFixed(2) + ' mm'], [`${Math.max(0, f.least).toFixed(2)} to ${f.most.toFixed(2)} mm`], dofs.flatMap(t => P.wrap(t, 8, R - cols[4]))]; c.forEach((l, i) => l.forEach((t, k) => P.line(t, cols[i], y + k * 3.9, i === 4 ? 8 : 9))); y += Math.max(...c.map(l => l.length)) * 3.9 + 1.9; P.rect(L, y - 3.6, wide, .15, [.85, .8, .77]); }
  if (y > 235) y = head('If something does not fit'); else { y += 7; P.line('If something does not fit', L, y, 13, { bold: true }); y += 7; }
  y = bullets(['Too tight: sand the peg, or clear the hole with the drill bit. Do not force it, because pegs snap.', 'Too loose: brush a thin coat of clear varnish on the peg or ball, and let it dry before you try again.', 'Tight or loose all over: change the printer accuracy in JointSmith, build again, and print one arm to check.'], L, y, wide);
  if (b.joints.some(j => !j.ok)) { y += 3; if (y > 262) y = head('Left solid'); P.text(`Left solid on this figure: ${join(b.joints.filter(j => !j.ok).map(j => low(j.label)))}.`, L, y, 10, wide, { color: soft }); }
  const all = P.pages; all.forEach((p, i) => { if (!i) return; P.pages = [p]; P.line(`${d.title} build guide`, L, 290, 8.5, { color: soft }); const t = `${i + 1} of ${all.length}`; P.line(t, R - P.width(t, 8.5), 290, 8.5, { color: soft }); }); P.pages = all;
  return P.bytes();
}
