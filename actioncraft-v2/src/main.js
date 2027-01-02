// ActionCraft V2. One window: Sculpt (pictures to 3D), Joints (JointSmith) and Setup (downloads).
// Copyright (C) 2026-2027 Arrestis and contributors. SPDX-License-Identifier: GPL-3.0-or-later
const { app, BrowserWindow, Menu, clipboard, dialog, ipcMain, net, protocol, session, shell, nativeTheme } = require('electron');
const path = require('node:path'), fs = require('node:fs'), os = require('node:os'), { pathToFileURL } = require('node:url');
const log = require('./log'), engine = require('./engine'), makeSetup = require('./setup');
const HOME = 'https://github.com/Arrestis/ActionCraft', UI = path.join(__dirname, '..', 'ui'), SHELL = 'app://actioncraft/';
const RES = app.isPackaged ? process.resourcesPath : path.join(__dirname, '..'), CODE = path.join(RES, 'photo');
const testFile = process.env.ACTIONCRAFT_SELFTEST; // set by the release build: see selftest.js
const win32 = process.platform === 'win32', build = +os.release().split('.')[2] || 0, GLASS = win32 && build >= 22621; // Windows 11 22H2 can blur what is behind a window

app.commandLine.appendSwitch('enable-unsafe-swiftshader');
app.commandLine.appendSwitch('disable-component-update'); // the app makes no connections of its own
protocol.registerSchemesAsPrivileged([{ scheme: 'app', privileges: { standard: true, secure: true, supportFetchAPI: true } }]);
if (win32) app.setAppUserModelId('io.github.arrestis.actioncraft.v2');
if (testFile) app.setPath('userData', fs.mkdtempSync(path.join(app.getPath('temp'), 'actioncraft-test-')));
if (!testFile && !app.requestSingleInstanceLock()) app.exit(0);

// ------------------------------------------------------------------ settings
const settingsFile = () => path.join(app.getPath('userData'), 'settings.json'); let settings = {};
const save = s => { Object.assign(settings, s); fs.writeFileSync(settingsFile(), JSON.stringify(settings, null, 1)); };
const looksInstalled = d => fs.existsSync(engine.python(d));
function firstFolder() { // someone who already used Photo to 3D has all the downloads, so use them where they are
  const old = path.join(app.getPath('desktop'), 'Photo to 3D'); if (!testFile && looksInstalled(old)) return old;
  return testFile ? path.join(app.getPath('userData'), 'data') : path.join(win32 ? process.env.LOCALAPPDATA || app.getPath('userData') : app.getPath('userData'), 'ActionCraft V2 data');
}

// ------------------------------------------------------------------ window
let win, setup, busy = null, leaving = false; const tell = (what, arg) => { if (win && !win.isDestroyed()) win.webContents.send('ac', what, arg); };
app.on('second-instance', () => { if (win) { if (win.isMinimized()) win.restore(); win.focus(); } });
app.on('window-all-closed', () => app.quit());

app.whenReady().then(() => {
  nativeTheme.themeSource = 'dark'; // also makes the glass behind the window the dark kind, so white text stays readable
  try { settings = JSON.parse(fs.readFileSync(settingsFile(), 'utf8')); } catch { } if (!settings.data) settings.data = firstFolder();
  log.open(path.join(app.getPath('userData'), 'logs'), l => tell('log', l)); log.add('app', `ActionCraft V2 ${app.getVersion()} on ${os.version()} ${os.release()}`);
  const types = { '.html': 'text/html; charset=utf-8', '.css': 'text/css; charset=utf-8', '.js': 'text/javascript', '.png': 'image/png' };
  protocol.handle('app', async r => {
    const u = new URL(r.url), base = u.host === 'joints' ? path.join(UI, 'joints') : u.host === 'actioncraft' ? UI : null, file = base && path.join(base, decodeURIComponent(u.pathname) === '/' ? 'index.html' : decodeURIComponent(u.pathname));
    if (!file || !file.startsWith(base + path.sep) || !fs.existsSync(file)) return new Response('Not found', { status: 404 });
    return new Response(fs.readFileSync(file), { headers: { 'Content-Type': types[path.extname(file)] || 'application/octet-stream' } });
  });
  const s = session.defaultSession; s.setSpellCheckerEnabled(false); s.setSpellCheckerLanguages([]);
  s.webRequest.onBeforeRequest({ urls: ['http://*/*', 'https://*/*', 'ws://*/*', 'wss://*/*'] }, (d, done) => done({ cancel: !(engine.state().url && d.url.startsWith(engine.state().url + '/')) })); // the pages reach only the engine on this computer
  s.setPermissionRequestHandler((w, p, done) => done(p === 'clipboard-sanitized-write'));
  s.on('will-download', (e, item) => { if (testFile) item.setSavePath(testFile + '.zip'); else item.setSaveDialogOptions({ title: 'Save the parts', defaultPath: path.join(app.getPath('downloads'), item.getFilename()), filters: [{ name: 'Zip file', extensions: ['zip'] }] }); });

  const web = session.fromPartition('downloads'); web.setSpellCheckerEnabled(false); web.setSpellCheckerLanguages([]); // Setup's downloads follow the computer's proxy settings
  setup = makeSetup({ code: CODE, data: () => settings.data, fetch: (u, o) => web.fetch(u, o) });
  engine.onChange(x => tell('engine', x));

  win = new BrowserWindow({ width: 1440, height: 920, minWidth: 900, minHeight: 600, title: 'ActionCraft V2', show: false, backgroundColor: GLASS ? '#00000000' : '#0a4377', ...(GLASS ? { backgroundMaterial: 'acrylic' } : {}),
    icon: process.platform === 'linux' ? path.join(UI, 'icon.png') : undefined, titleBarStyle: 'hidden', titleBarOverlay: { color: '#00000000', symbolColor: '#ffffff', height: 47 },
    webPreferences: { preload: path.join(__dirname, 'preload.js'), contextIsolation: true, sandbox: true, nodeIntegration: false, spellcheck: false, backgroundThrottling: false } });
  win.webContents.setUserAgent(win.webContents.getUserAgent() + ' JointSmithApp/' + app.getVersion()); // JointSmith's page words its save message for the app
  win.webContents.setWindowOpenHandler(({ url }) => { if (/^https:\/\//.test(url)) shell.openExternal(url); return { action: 'deny' }; });
  win.webContents.on('will-navigate', e => e.preventDefault()); win.once('ready-to-show', () => win.show());
  win.on('close', async e => { if (leaving || testFile) return; e.preventDefault(); const making = await engine.working(); if (making || busy) { const { response } = await dialog.showMessageBox(win, { type: 'question', title: 'ActionCraft V2', message: making ? 'A model is still being made.' : 'Setup is still downloading.', detail: 'If you close now, finished sections and downloads are kept, and you can carry on next time.', buttons: ['Keep going', 'Close anyway'], defaultId: 0, cancelId: 0 }); if (response !== 1) return; } leaving = true; busy?.abort(); await engine.stop(); win.destroy(); });
  menu(); win.loadURL(SHELL); if (testFile) require('./selftest')({ app, win, engine, setup, testFile, settings }); else engine.start(CODE, settings.data);
});
app.on('before-quit', () => { engine.stop(); });

function menu() { // the title bar is ours, so these are the keyboard shortcuts only
  Menu.setApplicationMenu(Menu.buildFromTemplate([{ role: 'editMenu' }, { label: 'View', submenu: [{ role: 'resetZoom' }, { role: 'zoomIn' }, { role: 'zoomOut' }, { role: 'togglefullscreen' }] }])); win.setMenuBarVisibility(false);
}

// ------------------------------------------------------------------ what the window may ask for
const ACTS = {
  state: async () => ({ version: app.getVersion(), glass: GLASS, tint: settings.tint ?? 68, data: settings.data, engine: engine.state(), log: log.all(), installing: !!busy, agreed: !!settings.agreed }),
  setup: () => setup.status(),
  tint: v => save({ tint: Math.min(100, Math.max(15, +v || 68)) }),
  async install({ ai, agreed }) {
    if (busy) return; if (ai && !agreed && !settings.agreed) throw new Error('Please read and accept the Hunyuan3D licence first.'); if (agreed) save({ agreed: true });
    if (await engine.working()) throw new Error('Wait for the current model to finish first.');
    busy = new AbortController(); await engine.stop();
    try { await setup.install({ ai, signal: busy.signal, tell: p => { tell('progress', p); win.setProgressBar(Math.max(.01, p.all)); } }); return { ok: true }; }
    catch (e) { log.add('setup', e.stack || e.message); return { error: e.message }; }
    finally { busy = null; win.setProgressBar(-1); engine.start(CODE, settings.data); }
  },
  pause: () => busy?.abort(),
  async folder() {
    if (busy || await engine.working()) return { error: 'Wait for the current job to finish first.' };
    const r = await dialog.showOpenDialog(win, { title: 'Where should the downloads and models go?', properties: ['openDirectory', 'createDirectory'], defaultPath: settings.data }); if (r.canceled) return {};
    let d = r.filePaths[0]; if (!looksInstalled(d) && path.basename(d) !== 'ActionCraft V2 data') d = path.join(d, 'ActionCraft V2 data');
    await engine.stop(); save({ data: d }); engine.start(CODE, d); return { data: d };
  },
  restart: () => { engine.start(CODE, settings.data); },
  async sculpt(name) { // the finished model, for the Joints page
    const base = path.join(settings.data, 'My models'), folder = path.resolve(base, String(name)); if (path.dirname(folder) !== base) throw new Error('No such model');
    const file = ['model for joints.stl', 'model for JointSmith.stl', 'model.stl'].map(f => path.join(folder, f)).find(f => fs.existsSync(f)); if (!file) throw new Error('That model has no STL file'); return fs.readFileSync(file);
  },
  bar: f => { if (!busy) win.setProgressBar(f === null ? 2 : typeof f === 'number' ? Math.min(1, Math.max(.01, f)) : -1); },
  copyLog: () => clipboard.writeText(log.all()),
  open: what => { const to = { models: path.join(settings.data, 'My models'), data: settings.data, log: log.file(), licence: path.join(RES, app.isPackaged ? 'LICENSE.txt' : '../LICENSE'), parts: path.join(RES, 'THIRD-PARTY.md') }[what]; if (to) { if (what === 'parts') return shell.showItemInFolder(to); if (what === 'models') fs.mkdirSync(to, { recursive: true }); return shell.openPath(to); } const url = { home: HOME, driver: 'https://www.nvidia.com/en-us/drivers/', hunyuan: 'https://github.com/Tencent-Hunyuan/Hunyuan3D-2/blob/main/LICENSE' }[what]; if (url) return shell.openExternal(url); },
};
ipcMain.handle('ac', (e, what, arg) => { if (!e.senderFrame?.url.startsWith(SHELL) || !Object.hasOwn(ACTS, what)) throw new Error('Not allowed'); return ACTS[what](arg); });
