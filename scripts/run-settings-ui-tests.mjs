#!/usr/bin/env node
// Runs scripts/test-settings-ui.mjs end to end in headless Chrome/Edge without extra packages.
// Usage: node scripts/run-settings-ui-tests.mjs
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, rmSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const port = Number(process.env.PECOFENCE_UI_TEST_PORT || 43200 + (process.pid % 800));
const profile = path.join(root, '.cache', 'ui-test-profile');

function findBrowser() {
  if (process.env.CHROME_PATH && existsSync(process.env.CHROME_PATH)) return process.env.CHROME_PATH;
  const bases = [process.env.PROGRAMFILES, process.env['PROGRAMFILES(X86)'], process.env.LOCALAPPDATA].filter(Boolean);
  const relatives = [
    'Google/Chrome/Application/chrome.exe',
    'Microsoft/Edge/Application/msedge.exe',
  ];
  for (const base of bases) {
    for (const rel of relatives) {
      const candidate = path.join(base, rel);
      if (existsSync(candidate)) return candidate;
    }
  }
  throw new Error('No Chrome or Edge found; set CHROME_PATH to a Chromium browser executable.');
}

const server = spawn(process.execPath, [path.join(root, 'scripts/test-settings-ui.mjs')], {
  cwd: root,
  env: { ...process.env, PECOFENCE_UI_TEST_PORT: String(port) },
  stdio: ['ignore', 'pipe', 'pipe'],
});

let serverLog = '';
const url = await new Promise((resolve, reject) => {
  const timer = setTimeout(() => reject(new Error('test server did not start: ' + serverLog)), 10000);
  server.stdout.on('data', (chunk) => {
    serverLog += chunk.toString();
    const match = serverLog.match(/http:\/\/127\.0\.0\.1:\d+/);
    if (match) {
      clearTimeout(timer);
      resolve(match[0]);
    }
  });
  server.stderr.on('data', (chunk) => {
    serverLog += chunk.toString();
  });
  server.on('exit', (code) => {
    clearTimeout(timer);
    reject(new Error(`test server exited early (${code}): ${serverLog}`));
  });
}).catch((error) => {
  server.kill();
  throw error;
});

try {
  mkdirSync(profile, { recursive: true });
  const browser = findBrowser();
  const run = spawnSync(
    browser,
    [
      '--headless=new',
      '--disable-gpu',
      '--no-first-run',
      '--disable-extensions',
      `--user-data-dir=${profile}`,
      '--virtual-time-budget=30000',
      '--dump-dom',
      url,
    ],
    { encoding: 'utf8', timeout: 90000, maxBuffer: 16 * 1024 * 1024 },
  );
  const dom = run.stdout || '';
  const title = (dom.match(/<title>([^<]*)<\/title>/) || [])[1] || 'no title';
  const summary = (dom.match(/<p id="summary">([^<]*)<\/p>/) || [])[1] || 'no summary';
  const strip = (s) =>
    s
      .replace(/<[^>]+>/g, '')
      .replace(/&lt;/g, '<')
      .replace(/&gt;/g, '>')
      .replace(/&amp;/g, '&')
      .replace(/&#39;/g, "'")
      .replace(/&quot;/g, '"');
  const failed = [...dom.matchAll(/<li class="fail">([\s\S]*?)<\/li>/g)].map((m) => strip(m[1]));
  console.log(`${title} — ${summary}`);
  for (const failure of failed) console.log('  ' + failure);
  if (run.error) console.error(run.error);
  if (!/PASS —/.test(title)) process.exitCode = 1;
} finally {
  server.kill();
  // Best-effort cleanup of the temporary browser profile.
  try {
    rmSync(profile, { recursive: true, force: true });
  } catch {
    /* ignore locked profile files */
  }
}
