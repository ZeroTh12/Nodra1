#!/usr/bin/env node
// Builds the single self-contained settings document embedded into the app.
//
//   ui/index.html + ui/src/styles/*.css + ui/src/**/*.ts  ->  ui/settings.html
//
// The output has no external assets: CSS and the bundled TypeScript app are inlined, while the
// two host-injected markers stay intact (`<!-- PECOFENCE_LOCALE -->` and `i18n.js`).
import { build, transform } from 'esbuild';
import { readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const ui = path.join(root, 'ui');
const styles = ['brand.css', 'tokens.css', 'legacy.css', 'seasonal.css'];

const lf = (text) => text.replace(/\r\n/g, '\n');
const template = lf(await readFile(path.join(ui, 'index.html'), 'utf8'));
const rawCss = (
  await Promise.all(styles.map(async (name) => lf(await readFile(path.join(ui, 'src/styles', name), 'utf8'))))
).join('\n');
const css = (
  await transform(rawCss, { loader: 'css', minify: true, target: ['chrome100'], logLevel: 'silent' })
).code;

const bundle = await build({
  entryPoints: [path.join(ui, 'src/main.ts')],
  bundle: true,
  format: 'iife',
  platform: 'browser',
  target: ['chrome100'],
  minify: true,
  write: false,
  legalComments: 'none',
  charset: 'utf8',
  logLevel: 'silent',
});
const js = lf(bundle.outputFiles[0].text);

if (!template.includes('<!-- PECOFENCE_LOCALE -->') || !template.includes('<script src="i18n.js"></script>')) {
  throw new Error('ui/index.html lost a host-injected marker');
}

const html = lf(template
  .replace('/*__PECOFENCE_CSS__*/', () => '\n' + css + '\n')
  .replace('<script>/*__PECOFENCE_APP__*/</script>', () => '<script>\n' + js + '</script>'));
if (html.includes('\r')) throw new Error('generated ui/settings.html must use LF line endings only');

for (const marker of ['<!-- PECOFENCE_LOCALE -->', '<script src="i18n.js"></script>', '<html lang="zh-CN">']) {
  if (!html.includes(marker)) throw new Error('generated ui/settings.html lost marker: ' + marker);
}

const out = path.join(ui, 'settings.html');
const before = await readFile(out, 'utf8').catch(() => '');
await writeFile(out, html, 'utf8');
console.log(
  `ui/settings.html: ${Buffer.byteLength(html, 'utf8')} bytes (was ${Buffer.byteLength(before, 'utf8')}), ` +
    `css ${Buffer.byteLength(css, 'utf8')} B, js ${Buffer.byteLength(js, 'utf8')} B`,
);
