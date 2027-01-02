// Runs the sculpting engine (photo/app/server.py) with no window of its own, and starts it again when it asks.
// SPDX-License-Identifier: GPL-3.0-or-later
const { spawn, execFile } = require('node:child_process'), net = require('node:net'), path = require('node:path'), fs = require('node:fs');
const log = require('./log');
const win = process.platform === 'win32', RESTART = 3;
const python = data => path.join(data, 'python-env', ...(win ? ['Scripts', 'python.exe'] : ['bin', 'python']));
const env = data => ({ ...process.env, ACTIONCRAFT_DATA: data, PYTHONUNBUFFERED: '1', PYTHONIOENCODING: 'utf-8', PYTHONDONTWRITEBYTECODE: '1', PYTHONPATH: '', PYTHONHOME: undefined, TQDM_DISABLE: '1' });
const freePort = () => new Promise((yes, no) => { const s = net.createServer(); s.once('error', no); s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => yes(port)); }); });
let child = null, state = { on: false, url: '', why: 'Not started' }, changed = () => {}, wanted = false, quick = 0, run = 0;
const set = s => { state = { ...state, ...s }; changed(state); };

async function start(code, data) {
  await stop(); wanted = true;
  if (!fs.existsSync(python(data))) return set({ on: false, url: '', why: 'The sculpting parts are not installed yet.' });
  const mine = ++run, port = await freePort(), began = Date.now(), url = `http://127.0.0.1:${port}`;
  set({ on: false, url: '', why: 'Starting the sculpting engine' });
  child = spawn(python(data), [path.join(code, 'app', 'server.py'), '--worker', '--no-browser'], { cwd: data, windowsHide: true, env: { ...env(data), PHOTO3D_PORT: String(port) } });
  const me = child; let last = '';
  for (const s of [me.stdout, me.stderr]) { s.setEncoding('utf8'); s.on('data', t => { last = t.trim().split('\n').pop() || last; log.add('engine', t); }); }
  me.on('error', e => log.add('engine', e.message));
  me.on('exit', c => {
    if (mine !== run) return; child = null; log.add('engine', `Stopped (code ${c})`);
    quick = Date.now() - began < 15000 ? quick + 1 : 0;
    if (wanted && (c === RESTART || quick < 3)) { set({ on: false, url: '', why: 'Starting the sculpting engine again' }); setTimeout(() => wanted && mine === run && start(code, data), 600); }
    else set({ on: false, url: '', why: `The sculpting engine stopped: ${last || 'no reason given'}` });
  });
  for (let i = 0; i < 240 && mine === run && child === me; i++) {
    try { const r = await fetch(url + '/api/job', { signal: AbortSignal.timeout(2000) }); if (r.ok) return set({ on: true, url, why: '' }); } catch { }
    await new Promise(r => setTimeout(r, 500));
  }
}
function stop() {
  wanted = false; run++; const c = child; child = null; if (!c) return Promise.resolve();
  return new Promise(yes => { c.once('exit', yes); setTimeout(yes, 4000); if (win) execFile('taskkill', ['/PID', String(c.pid), '/T', '/F'], { windowsHide: true }, () => {}); else c.kill(); set({ on: false, url: '', why: 'Stopped' }); });
}
module.exports = { start, stop, python, env, state: () => state, onChange: f => { changed = f; }, working: async () => { if (!state.on) return false; try { return (await (await fetch(state.url + '/api/job', { signal: AbortSignal.timeout(1500) })).json()).state === 'working'; } catch { return false; } } };
