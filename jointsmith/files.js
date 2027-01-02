// Reading sculpts and writing parts.
export async function readMesh(file) {
  const buf = await file.arrayBuffer(), name = file.name.toLowerCase();
  if (name.endsWith('.obj')) return readObj(new TextDecoder().decode(buf));
  if (!name.endsWith('.stl')) throw new Error('please choose an STL or OBJ file');
  const d = new DataView(buf), n = buf.byteLength > 84 ? d.getUint32(80, true) : 0;
  if (n && 84 + 50 * n <= buf.byteLength) { // binary
    const p = new Float32Array(n * 9);
    for (let i = 0; i < n; i++) for (let k = 0; k < 9; k++) p[9 * i + k] = d.getFloat32(96 + 50 * i + 4 * k, true);
    return check(p);
  }
  const out = [], re = /vertex\s+(\S+)\s+(\S+)\s+(\S+)/g, t = new TextDecoder().decode(buf); let m;
  while ((m = re.exec(t))) out.push(+m[1], +m[2], +m[3]);
  return check(new Float32Array(out));
}
function readObj(t) {
  const v = [], out = [];
  for (const line of t.split('\n')) {
    const s = line.trim().split(/\s+/);
    if (s[0] === 'v') v.push([+s[1], +s[2], +s[3]]);
    if (s[0] === 'f') { const f = s.slice(1).map(x => { const i = parseInt(x); return v[i < 0 ? v.length + i : i - 1]; }); for (let i = 2; i < f.length; i++) if (f[0] && f[i - 1] && f[i]) out.push(...f[0], ...f[i - 1], ...f[i]); }
  }
  return check(new Float32Array(out));
}
function check(p) { if (p.length < 36) throw new Error('there is no 3D shape in that file'); for (const x of p) if (!Number.isFinite(x)) throw new Error('the file has broken coordinates'); return p; }

/** Binary STL, moved so the part sits on the print bed around the origin. */
export function stl({ pos, idx }, name, stay) {
  const lo = [1e9, 1e9, 1e9], hi = [-1e9, -1e9, -1e9]; for (let i = 0; i < pos.length; i++) { const k = i % 3; lo[k] = Math.min(lo[k], pos[i]); hi[k] = Math.max(hi[k], pos[i]); }
  const c = stay ? [0, 0, 0] : [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, lo[2]], n = idx.length / 3, u = new Uint8Array(84 + 50 * n), d = new DataView(u.buffer);
  u.set(new TextEncoder().encode('JointSmith ' + name).slice(0, 79)); d.setUint32(80, n, true);
  for (let i = 0; i < n; i++) {
    const q = [0, 1, 2].map(j => [0, 1, 2].map(k => pos[3 * idx[3 * i + j] + k] - c[k])), a = q[1].map((x, k) => x - q[0][k]), b = q[2].map((x, k) => x - q[0][k]);
    const m = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]], l = Math.hypot(...m) || 1; let o = 84 + 50 * i;
    for (const x of [...m.map(x => x / l), ...q[0], ...q[1], ...q[2]]) { d.setFloat32(o, x, true); o += 4; }
  }
  return u;
}

const CRC = new Uint32Array(256).map((_, i) => { for (let k = 0; k < 8; k++) i = i & 1 ? 0xedb88320 ^ (i >>> 1) : i >>> 1; return i; });
const crc = u => { let c = ~0; for (let i = 0; i < u.length; i++) c = CRC[(c ^ u[i]) & 255] ^ (c >>> 8); return ~c >>> 0; };
/** A plain, uncompressed ZIP. */
export function zip(files) {
  const out = [], dir = []; let at = 0;
  const now = new Date(), time = now.getHours() << 11 | now.getMinutes() << 5 | now.getSeconds() >> 1, date = now.getFullYear() - 1980 << 9 | now.getMonth() + 1 << 5 | now.getDate();
  for (const [name, data] of files) {
    const n = new TextEncoder().encode(name), c = crc(data), h = new DataView(new ArrayBuffer(30)), e = new DataView(new ArrayBuffer(46));
    const common = (v, o) => { v.setUint16(o, 20, true); v.setUint16(o + 2, 0x800, true); v.setUint16(o + 6, time, true); v.setUint16(o + 8, date, true); v.setUint32(o + 10, c, true); v.setUint32(o + 14, data.length, true); v.setUint32(o + 18, data.length, true); v.setUint16(o + 22, n.length, true); };
    h.setUint32(0, 0x04034b50, true); common(h, 4); e.setUint32(0, 0x02014b50, true); e.setUint16(4, 20, true); common(e, 6); e.setUint32(42, at, true);
    out.push(h.buffer, n, data); dir.push(e.buffer, n); at += 30 + n.length + data.length;
  }
  const len = dir.reduce((s, x) => s + (x.byteLength ?? x.length), 0), z = new DataView(new ArrayBuffer(22));
  z.setUint32(0, 0x06054b50, true); z.setUint16(8, files.length, true); z.setUint16(10, files.length, true); z.setUint32(12, len, true); z.setUint32(16, at, true);
  return new Blob([...out, ...dir, z.buffer], { type: 'application/zip' });
}
