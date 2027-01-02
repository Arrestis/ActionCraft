// SPDX-License-Identifier: GPL-3.0-or-later
const { contextBridge, ipcRenderer: ipc } = require('electron');
contextBridge.exposeInMainWorld('ac', {
  ask: (what, arg) => ipc.invoke('ac', what, arg),
  on: f => ipc.on('ac', (e, what, arg) => f(what, arg)),
});
