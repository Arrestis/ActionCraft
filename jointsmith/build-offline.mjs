// Packs JointSmith into one HTML file that opens from disk, with no internet needed.
// npm install three@0.187.0 esbuild, then: node build-offline.mjs
import { build } from 'esbuild';
import fs from 'node:fs';
import path from 'node:path';
const here = import.meta.dirname, pack = async (file, format) => (await build({ entryPoints: [path.join(here, file)], bundle: true, format, define: format === 'iife' ? { 'import.meta.url': '"https://jointsmith.invalid/"' } : {}, minify: true, write: false, external: ['node:*'], legalComments: 'inline', nodePaths: [path.join(here, 'node_modules'), path.join(process.cwd(), 'node_modules')], logLevel: 'error' })).outputFiles[0].text;
const safe = t => t.replace(/<\/(script)/gi, '<\\/$1').replace(/<!--/g, '<\\!--');
const worker = await pack('worker.js', 'iife'), ui = await pack('ui.js', 'esm');
const js = `globalThis.JOINTSMITH_WORKER = ${JSON.stringify(worker)};`;
let html = fs.readFileSync(path.join(here, 'index.html'), 'utf8').replace(/<script type="importmap">.*?<\/script>\n/s, '');
html = html.replace('<script type="module" src="ui.js"></script>', () => `<script>${safe(js)}</script>\n<script type="module">${safe(ui)}</script>`);
const out = path.resolve(process.argv[2] || 'JointSmith.html'); fs.writeFileSync(out, html); console.log(out, (html.length / 1e6).toFixed(1) + ' MB');
