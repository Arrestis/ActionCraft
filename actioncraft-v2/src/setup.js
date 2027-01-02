// Downloads and installs what sculpting needs. Each step can tell whether it is already done, so a stopped setup carries on.
// SPDX-License-Identifier: GPL-3.0-or-later
const { spawn, execFile } = require('node:child_process'), { createHash } = require('node:crypto'), fs = require('node:fs'), path = require('node:path'), os = require('node:os');
const log = require('./log'), { python, env } = require('./engine');
const win = process.platform === 'win32', GB = 1e9, MB = 1e6;
const UV = '0.14.0', UVFILE = win ? 'uv-x86_64-pc-windows-msvc.zip' : 'uv-x86_64-unknown-linux-gnu.tar.gz';
const HUNYUAN = 'f8db63096c8282cb27354314d896feba5ba6ff8a';
const TORCH = [['torch', '2.7.1'], ['torchvision', '0.22.1']], CUDA = 'cu128';
const has = p => { try { return fs.statSync(p).size > 0 || fs.statSync(p).isDirectory(); } catch { return false; } };
const size = n => n >= GB ? (n / GB).toFixed(2) + ' GB' : Math.max(1, Math.round(n / MB)) + ' MB';
const left = s => s > 5400 ? `about ${Math.round(s / 3600)} hours left` : s > 90 ? `about ${Math.round(s / 60)} min left` : 'less than 2 min left';

module.exports = function makeSetup({ code, data, fetch }) {
  const at = (...p) => path.join(data(), ...p), uv = () => at('tools', win ? 'uv.exe' : 'uv');
  const uvEnv = () => ({ ...env(data()), UV_PYTHON_INSTALL_DIR: at('tools', 'python'), UV_CACHE_DIR: at('tools', 'cache'), UV_NO_PROGRESS: '1' });
  const packages = () => { // every package in the Python environment, as name==version
    let dir = at('python-env', 'Lib', 'site-packages'); if (!win) try { const l = at('python-env', 'lib'); dir = path.join(l, fs.readdirSync(l).find(f => f.startsWith('python')), 'site-packages'); } catch { }
    try { return new Set(fs.readdirSync(dir).filter(f => f.endsWith('.dist-info')).map(f => f.slice(0, -10).toLowerCase().replace(/[-_.]+(?=.*-)/g, '-').replace(/-([^-]+)$/, '==$1'))); } catch { return new Set(); }
  };
  const list = f => fs.readFileSync(path.join(code, f), 'utf8').split(/\r?\n/).map(s => s.trim().toLowerCase()).filter(Boolean);
  const installed = f => { const got = packages(), names = new Set([...got].map(g => g.split('==')[0])); return list(f).every(r => { const [n, v] = r.split('=='), k = n.replace(/[-_.]+/g, '-'); return v ? got.has(`${k}==${v}`) : names.has(k); }); };

  // ---------------------------------------------------------------- helpers
  async function download(url, file, { sha256, md5, signal, say, label }) {
    fs.mkdirSync(path.dirname(file), { recursive: true }); const part = file + '.part';
    for (let go = 1; ; go++) {
      try {
        let from = has(part) ? fs.statSync(part).size : 0;
        const r = await fetch(url, { signal, headers: from ? { Range: `bytes=${from}-` } : {} });
        if (r.status === 416) { fs.rmSync(part, { force: true }); throw new Error('starting that file again'); }
        if (!r.ok) throw new Error(`${new URL(url).host} answered ${r.status}`);
        if (from && r.status !== 206) from = 0;
        const total = from + (+r.headers.get('content-length') || 0), out = fs.createWriteStream(part, { flags: from ? 'a' : 'w' }); let got = from, shown = 0; const past = [];
        const broke = new Promise((_, no) => out.once('error', no)); broke.catch(() => {});
        try {
          for await (const bit of r.body) {
            if (!out.write(bit)) await Promise.race([new Promise(y => out.once('drain', y)), broke]);
            got += bit.length; const now = Date.now();
            if (now - shown > 300) { shown = now; past.push([now, got]); if (past.length > 40) past.shift(); const rate = (got - past[0][1]) / Math.max((now - past[0][0]) / 1000, .3); say(total > from ? got / total : null, `${label}: ${size(got)}${total > from ? ' of ' + size(total) : ''}${rate > 1e4 && past.length > 5 ? `, ${(rate / MB).toFixed(1)} MB/s, ${left((total - got) / rate)}` : ''}`); }
          }
        } finally { await new Promise(y => out.end(y)); }
        if (total > from && got < total) throw new Error('the connection dropped');
        break;
      } catch (e) {
        if (signal.aborted) throw new Error('Paused'); if (go >= 6) throw new Error(`${label} did not download: ${e.message}. Check the internet connection, then press Install again to carry on.`);
        log.add('setup', `${label}: ${e.message}. Trying again.`); say(null, `${label}: trying again`); await new Promise(y => setTimeout(y, 2000 * go));
      }
    }
    if (sha256 || md5) {
      say(null, `${label}: checking the file`); const h = createHash(sha256 ? 'sha256' : 'md5'); for await (const b of fs.createReadStream(part)) h.update(b);
      if (h.digest('hex') !== (sha256 || md5)) { fs.rmSync(part, { force: true }); throw new Error(`${label} arrived damaged, so it was thrown away. Press Install to download it again.`); }
    }
    fs.renameSync(part, file); return file;
  }
  const run = (exe, args, { signal, line = () => {}, label, ...o }) => new Promise((yes, no) => {
    log.add('setup', `> ${path.basename(exe)} ${args.join(' ')}`); const c = spawn(exe, args, { windowsHide: true, cwd: data(), env: uvEnv(), ...o }); let tail = [];
    const end = () => { if (win) execFile('taskkill', ['/PID', String(c.pid), '/T', '/F'], { windowsHide: true }, () => {}); else c.kill(); }; signal.addEventListener('abort', end, { once: true });
    for (const s of [c.stdout, c.stderr]) { let rest = ''; s.setEncoding('utf8'); s.on('data', t => { const l = (rest + t).split(/\r?\n|\r/); rest = l.pop(); for (const q of l) if (q.trim()) { tail = [...tail, q].slice(-6); log.add('setup', q); line(q); } }); }
    c.on('error', no); c.on('close', n => { signal.removeEventListener('abort', end); if (signal.aborted) no(new Error('Paused')); else n ? no(new Error(`${label} failed. ${tail.slice(-2).join(' ').slice(0, 300)}`)) : yes(); });
  });
  /** uv names each large file when its download starts and again when it ends, which is enough for a bar. */
  async function pip(args, { signal, say, label }) {
    const files = new Map(); let done = 0;
    await run(uv(), ['pip', 'install', '--python', python(data()), ...args], { signal, label, line: q => {
      let m; if ((m = q.match(/^\s*Downloading (\S+) \(([\d.]+)([KMG])iB\)/))) files.set(m[1], +m[2] * { K: 1 / 1024, M: 1, G: 1024 }[m[3]]);
      else if ((m = q.match(/^\s*Downloaded (\S+)/))) done += files.get(m[1]) || 0; else if (/^(Prepared|Installed)/.test(q)) return say(.95, `${label}: putting the files in place`); else return;
      const all = [...files.values()].reduce((a, b) => a + b, 0); say(all ? .9 * done / all : null, `${label}: ${Math.round(done)} of ${Math.round(all)} MB`);
    } });
  }
  const unpack = (zip, to, o) => run(win ? path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'tar.exe') : 'tar', ['-xf', zip, '-C', to], o);
  async function wheel(name, version) { // the address and checksum, from PyTorch's own list
    const base = `https://download.pytorch.org/whl/${CUDA}/${name}/`, r = await fetch(base); if (!r.ok) throw new Error(`download.pytorch.org answered ${r.status}`);
    const want = `${name}-${version}%2B${CUDA}-cp311-cp311-${win ? 'win_amd64' : 'manylinux_2_28_x86_64'}.whl`, m = (await r.text()).match(new RegExp(`href="([^"]*${want.replace(/[.+]/g, '\\$&')})#sha256=([0-9a-f]{64})`));
    if (!m) throw new Error(`PyTorch no longer lists ${name} ${version}`); return { url: new URL(m[1], base).href, sha256: m[2], file: decodeURIComponent(want) };
  }
  const gpu = () => new Promise(yes => execFile('nvidia-smi', ['--query-gpu=name,memory.total,driver_version', '--format=csv,noheader,nounits'], { windowsHide: true, timeout: 15000 }, (e, t) => { if (e || !t) return yes(null); const [name, mb, driver] = t.trim().split('\n')[0].split(', '); yes({ name, gb: Math.round(mb / 102.4) / 10, driver, old: parseFloat(driver) < 528 }); }));
  const dlls = ['msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'], u2net = path.join(process.env.U2NET_HOME || path.join(os.homedir(), '.u2net'), 'u2net.onnx');

  // ---------------------------------------------------------------- the steps. size is what it downloads
  const steps = [
    { id: 'vc', name: 'Microsoft Visual C++ runtime', from: 'Microsoft', size: 25 * MB, only: win,
      done: () => dlls.every(f => has(path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', f))),
      async go(o) {
        const exe = await download('https://aka.ms/vs/17/release/vc_redist.x64.exe', at('tools', 'vc_redist.x64.exe'), { ...o, label: 'Microsoft runtime' });
        await run('powershell.exe', ['-NoProfile', '-Command', "$s = Get-AuthenticodeSignature -LiteralPath $env:AC_FILE; if ($s.Status -ne 'Valid' -or $s.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') { Write-Output 'The file is not signed by Microsoft'; exit 1 }"], { ...o, label: 'Checking the Microsoft runtime', env: { ...process.env, AC_FILE: exe } });
        o.say(null, 'Microsoft runtime: Windows will ask for permission to install it');
        await run('powershell.exe', ['-NoProfile', '-Command', "$p = Start-Process -FilePath $env:AC_FILE -ArgumentList '/install','/quiet','/norestart' -Verb RunAs -Wait -PassThru; if ($p.ExitCode -notin 0,1638,3010) { Write-Output \"Exit code $($p.ExitCode)\"; exit 1 }"], { ...o, label: 'The Microsoft runtime', env: { ...process.env, AC_FILE: exe } });
        fs.rmSync(exe, { force: true });
      } },
    { id: 'python', name: 'Python 3.11, kept inside ActionCraft', from: 'Astral (uv) and python-build-standalone', size: 60 * MB,
      done: () => has(uv()) && has(python(data())),
      async go(o) {
        if (!has(uv())) {
          const site = `https://github.com/astral-sh/uv/releases/download/${UV}/${UVFILE}`, zip = at('tools', UVFILE);
          const sum = win ? '4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f' : undefined;
          await download(site, zip, { ...o, sha256: sum, label: 'Python installer' }); await unpack(zip, at('tools'), { ...o, label: 'Unpacking the Python installer' });
          if (!win) fs.copyFileSync(at('tools', 'uv-x86_64-unknown-linux-gnu', 'uv'), uv()); fs.rmSync(zip, { force: true });
        }
        o.say(null, 'Python: downloading and unpacking'); await run(uv(), ['venv', '--clear', '--managed-python', '--python', '3.11', at('python-env')], { ...o, label: 'Setting up Python' });
      } },
    { id: 'basics', name: 'Sculpting tools', from: 'PyPI', size: 130 * MB, done: () => installed('requirements.txt'), go: o => pip(['-r', path.join(code, 'requirements.txt')], { ...o, label: 'Sculpting tools' }) },
    { id: 'cutout', name: 'Background remover', from: 'rembg on GitHub', size: 176 * MB, done: () => has(u2net), go: o => download('https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2net.onnx', u2net, { ...o, md5: '60024c5c889badc19c04ad937298a77b', label: 'Background remover' }) },
    { id: 'torch', ai: true, name: 'PyTorch for NVIDIA cards', from: 'pytorch.org', size: 3.4 * GB, done: () => TORCH.every(([n, v]) => packages().has(`${n}==${v}+${CUDA}`)),
      async go(o) {
        const got = [], parts = [.9, .03]; let base = 0;
        for (const [i, [n, v]] of TORCH.entries()) { const w = await wheel(n, v), to = at('tools', w.file); got.push(to); const from = base; if (!has(to)) await download(w.url, to, { ...o, sha256: w.sha256, label: n === 'torch' ? 'PyTorch' : 'PyTorch pictures', say: (f, t) => o.say(f == null ? null : from + f * parts[i], t) }); base += parts[i]; }
        o.say(null, 'PyTorch: unpacking. This takes a few minutes'); await pip(['--no-cache', ...got, 'numpy==1.26.4'], { ...o, label: 'PyTorch', say: (f, t) => o.say(null, t) }); for (const f of got) fs.rmSync(f, { force: true });
      } },
    { id: 'aiparts', ai: true, name: 'AI sculpting parts', from: 'PyPI', size: 250 * MB, done: () => installed('requirements-ai.txt'), go: o => pip(['-r', path.join(code, 'requirements-ai.txt')], { ...o, label: 'AI sculpting parts' }) },
    { id: 'hunyuan', ai: true, name: 'Hunyuan3D-2 code', from: 'Tencent on GitHub', size: 60 * MB, done: () => has(at('hunyuan', 'hy3dgen')),
      async go(o) {
        const zip = await download(`https://github.com/Tencent-Hunyuan/Hunyuan3D-2/archive/${HUNYUAN}.zip`, at('tools', 'hunyuan.zip'), { ...o, label: 'Hunyuan3D-2 code' }), to = at('tools', 'hy');
        fs.rmSync(to, { recursive: true, force: true }); fs.mkdirSync(to, { recursive: true }); o.say(null, 'Hunyuan3D-2 code: unpacking'); await unpack(zip, to, { ...o, label: 'Unpacking the Hunyuan3D-2 code' });
        fs.rmSync(at('hunyuan'), { recursive: true, force: true }); fs.renameSync(path.join(to, 'Hunyuan3D-2-' + HUNYUAN), at('hunyuan')); fs.rmSync(to, { recursive: true, force: true }); fs.rmSync(zip, { force: true });
      } },
    { id: 'model', ai: true, name: 'Hunyuan3D-2mv AI model', from: 'Tencent on Hugging Face', size: 4.93 * GB,
      done: () => { const d = at('ai-models', 'hub', 'models--tencent--Hunyuan3D-2mv', 'snapshots'); try { return fs.readdirSync(d).some(s => has(path.join(d, s, 'hunyuan3d-dit-v2-mv', 'model.fp16.safetensors'))); } catch { return false; } },
      go: o => { let why = ''; return run(python(data()), [path.join(code, 'app', 'fetch.py')], { ...o, label: 'The AI model', line: q => { try { const j = JSON.parse(q); if (j.error) why = j.error; else o.say(j.at, j.text); } catch { } } }).catch(e => { throw new Error(why || e.message); }); } },
  ].filter(s => s.only !== false);

  async function status() {
    const card = await gpu(); let free = null; try { let d = data(); while (!fs.existsSync(d)) d = path.dirname(d); const s = fs.statfsSync(d); free = s.bavail * s.bsize; } catch { }
    return { card, free, steps: steps.map(({ id, name, from, size, ai, done }) => ({ id, name, from, size, ai: !!ai, done: done() })) };
  }
  async function install({ ai, only, signal, tell }) {
    const todo = steps.filter(s => (only ? only.includes(s.id) : ai || !s.ai) && !s.done()), total = todo.reduce((a, s) => a + s.size, 0); let before = 0; fs.mkdirSync(at('tools'), { recursive: true });
    const s = await status(); if (s.free != null && s.free < total * 2.2) throw new Error(`This needs about ${size(total * 2.2)} of free space, and the drive has ${size(s.free)}. Free some space or choose another folder.`);
    for (const step of todo) {
      log.add('setup', `== ${step.name}`); let far = 0; const say = (f, text) => { far = Math.max(far, f || 0); tell({ step: step.id, at: f, text, all: total ? (before + step.size * far) / total : 1 }); }; // the overall bar never goes back say(null, step.name);
      await step.go({ signal, say }); if (!step.done()) throw new Error(`${step.name} did not install properly. Open the background log to see why.`); before += step.size; tell({ step: step.id, at: 1, text: step.name + ': done', all: before / total, done: true });
    }
  }
  return { status, install, wheel };
};
