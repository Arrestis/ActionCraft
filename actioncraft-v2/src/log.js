// Everything the hidden programs print, kept for the "Background log" panel and in a file.
// SPDX-License-Identifier: GPL-3.0-or-later
const fs = require('node:fs'), path = require('node:path');
const lines = []; let file, tell = () => {};
function open(folder, onLine) {
  tell = onLine; fs.mkdirSync(folder, { recursive: true }); file = path.join(folder, 'background.log');
  try { if (fs.statSync(file).size > 2e6) fs.renameSync(file, file + '.old'); } catch { }
}
function add(from, text) {
  for (const t of String(text).split(/\r?\n|\r/)) {
    if (!t.trim()) continue;
    const line = `${new Date().toTimeString().slice(0, 8)}  ${from}  ${t.trimEnd()}`;
    lines.push(line); if (lines.length > 3000) lines.splice(0, 500);
    try { if (file) fs.appendFileSync(file, line + '\n'); } catch { }
    tell(line);
  }
}
module.exports = { open, add, all: () => lines.join('\n'), file: () => file };
