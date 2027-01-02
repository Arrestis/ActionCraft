// JointSmith desktop app: one window round the offline page. It needs no internet and makes no connections.
const { app, BrowserWindow, Menu, dialog, session, shell } = require('electron');
const path = require('node:path'), fs = require('node:fs');
const HOME = 'https://github.com/Arrestis/ActionCraft', PAGE = path.join(__dirname, 'page', 'JointSmith.html');
const testFile = process.env.JOINTSMITH_SELFTEST; // set by the release build: joint the sample figure, write the result here, then quit

app.commandLine.appendSwitch('enable-unsafe-swiftshader'); // 3D view on computers without a usable graphics card
if (testFile) app.setPath('userData', fs.mkdtempSync(path.join(app.getPath('temp'), 'jointsmith-test-')));
if (!testFile && !app.requestSingleInstanceLock()) app.quit();

let win;
app.on('second-instance', () => { if (win) { if (win.isMinimized()) win.restore(); win.focus(); } });
app.on('window-all-closed', () => app.quit());

app.whenReady().then(() => {
  session.defaultSession.setSpellCheckerEnabled(false); session.defaultSession.setSpellCheckerLanguages([]); // or it downloads a dictionary
  session.defaultSession.webRequest.onBeforeRequest({ urls: ['http://*/*', 'https://*/*', 'ws://*/*', 'wss://*/*'] }, (d, done) => done({ cancel: true }));
  session.defaultSession.setPermissionRequestHandler((w, p, done) => done(false));
  session.defaultSession.on('will-download', (e, item) => { if (testFile) item.setSavePath(testFile + '.zip'); else item.setSaveDialogOptions({ title: 'Save the parts', defaultPath: path.join(app.getPath('downloads'), item.getFilename()), filters: [{ name: 'Zip file', extensions: ['zip'] }] }); });
  win = new BrowserWindow({ width: 1360, height: 880, minWidth: 420, minHeight: 560, title: 'JointSmith', backgroundColor: '#c4523a', icon: process.platform === 'linux' ? path.join(__dirname, 'page', 'icon.png') : undefined, webPreferences: { contextIsolation: true, sandbox: true, nodeIntegration: false, spellcheck: false, backgroundThrottling: !testFile } });
  win.webContents.setUserAgent(win.webContents.getUserAgent() + ' JointSmithApp/' + app.getVersion());
  win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  win.webContents.on('will-navigate', e => e.preventDefault());
  menu(); win.loadFile(PAGE); if (testFile) selfTest();
});

function menu() {
  const press = id => () => win?.webContents.executeJavaScript(`document.getElementById('${id}').click()`, true), mac = process.platform === 'darwin';
  Menu.setApplicationMenu(Menu.buildFromTemplate([
    ...(mac ? [{ role: 'appMenu' }] : []),
    { label: 'File', submenu: [{ label: 'Open a sculpt…', accelerator: 'CmdOrCtrl+O', click: press('file') }, { label: 'Build the figure', accelerator: 'CmdOrCtrl+B', click: press('build') }, { label: 'Save all parts…', accelerator: 'CmdOrCtrl+S', click: press('save') }, { type: 'separator' }, { role: mac ? 'close' : 'quit' }] },
    { role: 'editMenu' },
    { label: 'View', submenu: [{ role: 'resetZoom' }, { role: 'zoomIn' }, { role: 'zoomOut' }, { type: 'separator' }, { role: 'togglefullscreen' }] },
    { label: 'Help', submenu: [{ label: 'JointSmith on GitHub', click: () => shell.openExternal(HOME) }, { label: 'About JointSmith', click: () => dialog.showMessageBox(win, { type: 'info', title: 'About JointSmith', message: 'JointSmith ' + app.getVersion(), detail: 'Turns a static sculpt into a posable figure.\nWorks offline. Your sculpts stay on this computer.\n\nUses Manifold (Apache-2.0), three.js (MIT) and Electron (MIT).' }) }] },
  ]));
}

async function selfTest() {
  const lines = [], end = ok => { fs.writeFileSync(testFile, (ok ? 'PASS' : 'FAIL') + '\n' + lines.join('\n') + '\n'); app.exit(ok ? 0 : 1); };
  setTimeout(() => { lines.push('timed out'); end(false); }, 900000);
  win.webContents.on('console-message', e => { if (e.level === 'error' && !/ERR_BLOCKED_BY_CLIENT/.test(e.message)) lines.push('page error: ' + e.message); });
  try {
    await new Promise(r => win.webContents.once('did-finish-load', r));
    const run = js => win.webContents.executeJavaScript(js, true), until = `(t => new Promise((y, n) => { const i = setInterval(() => { if (t()) { clearInterval(i); y(); } }, 200); setTimeout(() => n(new Error('waited too long')), 500000); }))`;
    const idle = `document.getElementById('busy').hidden`;
    await run(`${until}(() => document.querySelectorAll('.dot').length === 18 && ${idle})`);
    await run(`document.getElementById('build').click(); ${until}(() => !document.getElementById('s4').hidden && ${idle})`);
    lines.push(process.platform + ' ' + process.arch, await run(`document.getElementById('sum').textContent`), await run(`document.getElementById('report').textContent`));
    await run(`new Promise(r => setTimeout(r, 800))`); fs.writeFileSync(testFile + '.png', (await win.webContents.capturePage()).toPNG());
    const saved = new Promise(r => session.defaultSession.on('will-download', (e, item) => item.once('done', (e, state) => r(state)))); await run(`document.getElementById('save').click()`);
    const state = await saved, size = fs.statSync(testFile + '.zip').size; lines.push(`save ${state}, ${size} bytes`);
    end(state === 'completed' && size > 1e6 && lines[1].startsWith('20 points') && !lines.some(l => l.startsWith('page error')));
  } catch (e) { lines.push(String(e.stack || e)); end(false); }
}
