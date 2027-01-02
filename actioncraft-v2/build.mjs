// Makes the Joints page of ActionCraft V2 from JointSmith (../jointsmith), and copies the licence in.
// SPDX-License-Identifier: GPL-3.0-or-later
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
const here = import.meta.dirname, out = path.join(here, 'ui', 'joints');
execFileSync(process.execPath, [path.join(here, '..', 'jointsmith', 'build-offline.mjs'), path.join(out, 'index.html'), '--app'], { cwd: here, stdio: 'inherit' });
const file = path.join(out, 'index.html'); let html = fs.readFileSync(file, 'utf8');
const swap = (a, b) => { if (!html.includes(a)) throw new Error('JointSmith changed, so this no longer matches: ' + a); html = html.replace(a, () => b); };
swap('<html lang="en">', '<html lang="en" data-theme="dark">');
swap('<h1>JointSmith</h1>', '<h1>Add joints</h1>');
swap('</head>', `<style>${fs.readFileSync(path.join(here, 'src', 'joints.css'), 'utf8')}</style></head>`);
html = html.replace(/JointSmith(?!App)/g, 'ActionCraft V2'); // the page, the parts list and the build guide all carry the app's name
fs.writeFileSync(file, html);
fs.copyFileSync(path.join(here, '..', 'LICENSE'), path.join(here, 'build', 'license.txt'));
