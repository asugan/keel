#!/usr/bin/env node
// Hidden acceptance for Phaser tasks: runs a `keel-scenario 1` file against a
// built Phaser game in headless Chrome, with the same meaning as Keel's
// `--scenario`, so both engines are held to the same input timeline and
// expectations.
//
//   node accept/scenario.mjs SCENARIO [--dist DIR] [--screenshot PATH]
//
// The game is opened with `?test`, where the starter's `window.harness` hooks
// stop the browser's loop: `step(n)` runs n steps of exactly 1/60 s and
// `state()` returns the scene's `inspect()` fields. Tick T is the state after
// T steps. An expectation at tick T is read before that tick's input; input
// at tick T is held during step T+1. Actions are pressed as trusted key
// events through the DevTools protocol. Numbers compare at f32 precision,
// like Keel's f32 fields; `within` allows an absolute difference.
//
// Depends only on Node (22+, for WebSocket) and Chrome, never on the
// project's own packages. One JSON line on stdout; failures on stderr as
// `error: FILE:LINE: message`, exit status 1 (2 for a bad scenario or
// environment).

import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, extname, join, normalize, resolve } from 'node:path';

const KEYS = {
  left: ['ArrowLeft', 'ArrowLeft', 37],
  right: ['ArrowRight', 'ArrowRight', 39],
  up: ['ArrowUp', 'ArrowUp', 38],
  down: ['ArrowDown', 'ArrowDown', 40],
  dash: [' ', 'Space', 32],
};
const CHROME = process.env.CHROME || '/usr/bin/google-chrome';
const SIZE = { width: 960, height: 540 };

// Run on any exit, so a failure never leaves Chrome running.
const cleanup = [];
process.on('exit', () => cleanup.forEach((f) => f()));

function fail(status, message) {
  process.stderr.write(`error: ${message}\n`);
  process.exit(status);
}

// --- scenario ---------------------------------------------------------------

function parseScenario(path) {
  let text;
  try {
    text = readFileSync(path, 'utf8');
  } catch (err) {
    fail(2, `${path}: ${err.message}`);
  }
  const lines = text.split('\n');
  if (lines[0].trim() !== 'keel-scenario 1') {
    fail(2, `${path}:1: expected "keel-scenario 1"`);
  }
  const input = new Map(); // tick -> [[action, down]]
  const expects = [];
  let ticks;
  let last = 0;
  lines.forEach((raw, i) => {
    const n = i + 1;
    const line = raw.replace(/#.*/, '').trim();
    if (n === 1 || line === '') return;
    const words = line.split(/\s+/);
    const bad = (m) => fail(2, `${path}:${n}: ${m}`);
    if (words[0] === 'seed' || words[0] === 'tick_hz' || words[0] === 'setting') {
      if (words[0] === 'tick_hz' && words[1] !== '60') bad('only 60 ticks per second');
      return; // the starter seeds its own generator
    }
    if (words[0] === 'ticks') {
      ticks = Number(words[1]);
      if (!Number.isInteger(ticks) || ticks < 0) bad(`bad tick count ${words[1]}`);
      return;
    }
    if (words[0] === 'expect') {
      const [, range, field, op, value, within, tolerance, ...rest] = words;
      if (!range || !field || !op || value === undefined || rest.length) bad('expected: expect TICKS FIELD OP VALUE [within T]');
      if (!['=', '==', '!=', '<', '<=', '>', '>='].includes(op)) bad(`unknown operator ${op}`);
      if (within !== undefined && within !== 'within') bad(`unexpected ${within}`);
      const m = /^(\d+|end)(?:\.\.(=?)(\d+|end))?$/.exec(range);
      if (!m) bad(`bad ticks ${range}`);
      expects.push({
        line: n,
        from: m[1],
        to: m[2] === undefined ? m[1] : m[3],
        inclusive: m[2] === undefined || m[2] === '=',
        field,
        op: op === '==' ? '=' : op,
        value: value === 'true' ? true : value === 'false' ? false : Number(value),
        text: `${field} ${op} ${value}${within ? ` within ${tolerance}` : ''}`,
        within: within ? Number(tolerance) : undefined,
      });
      for (const t of [m[1], m[3]]) if (t && t !== 'end') last = Math.max(last, Number(t));
      return;
    }
    const tick = Number(words[0]);
    if (!Number.isInteger(tick) || tick < 0) bad(`expected a tick, "expect" or a header, got ${words[0]}`);
    last = Math.max(last, tick);
    for (const word of words.slice(1)) {
      const down = word[0] === '+';
      if ((word[0] !== '+' && word[0] !== '-') || !KEYS[word.slice(1)]) bad(`unknown input ${word}`);
      if (!input.has(tick)) input.set(tick, []);
      input.get(tick).push([word.slice(1), down]);
    }
  });
  ticks ??= last;
  for (const e of expects) {
    e.from = e.from === 'end' ? ticks : Number(e.from);
    e.to = e.to === 'end' ? ticks : Number(e.to);
    if (!e.inclusive) e.to -= 1;
    if (e.to > ticks) fail(2, `${path}:${e.line}: tick ${e.to} is after the end (${ticks})`);
  }
  return { input, expects, ticks };
}

function holds(e, actual) {
  if (typeof e.value === 'boolean' || typeof actual === 'boolean') {
    if (typeof e.value !== typeof actual || !['=', '!='].includes(e.op)) return false;
    return (actual === e.value) === (e.op === '=');
  }
  if (typeof actual !== 'number') return false;
  let a = Math.fround(actual);
  const b = Math.fround(e.value);
  if (e.within !== undefined && Math.abs(actual - e.value) <= e.within) a = b;
  switch (e.op) {
    case '=': return a === b;
    case '!=': return a !== b;
    case '<': return a < b;
    case '<=': return a <= b;
    case '>': return a > b;
    case '>=': return a >= b;
  }
  return false;
}

// --- static server ------------------------------------------------------------

const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.json': 'application/json', '.png': 'image/png', '.css': 'text/css', '.wav': 'audio/wav', '.mp3': 'audio/mpeg', '.ogg': 'audio/ogg' };

function serve(root) {
  const server = createServer((req, res) => {
    const path = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname)).replace(/^([/\\])+/, '');
    let file = join(root, path || 'index.html');
    try {
      if (statSync(file).isDirectory()) file = join(file, 'index.html');
      const body = readFileSync(file);
      res.writeHead(200, { 'content-type': TYPES[extname(file)] || 'application/octet-stream' });
      res.end(body);
    } catch {
      res.writeHead(404);
      res.end();
    }
  });
  return new Promise((ok) => server.listen(0, '127.0.0.1', () => ok(server)));
}

// --- Chrome ---------------------------------------------------------------------

async function launch() {
  const profile = mkdtempSync(join(tmpdir(), 'phaser-accept-'));
  const chrome = spawn(CHROME, [
    '--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
    '--no-first-run', '--no-default-browser-check', '--mute-audio', '--hide-scrollbars',
    '--use-angle=swiftshader', '--enable-unsafe-swiftshader',
    `--window-size=${SIZE.width},${SIZE.height}`, 'about:blank',
  ], { stdio: ['ignore', 'ignore', 'pipe'] });
  const url = await new Promise((ok, err) => {
    let text = '';
    const timer = setTimeout(() => err(new Error(`Chrome did not start: ${text.slice(-500)}`)), 20000);
    chrome.stderr.on('data', (d) => {
      text += d;
      const m = /DevTools listening on (ws:\/\/\S+)/.exec(text);
      if (m) { clearTimeout(timer); ok(m[1]); }
    });
    chrome.on('exit', (c) => err(new Error(`Chrome exited (${c}): ${text.slice(-500)}`)));
  });
  const ws = new WebSocket(url);
  await new Promise((ok, err) => { ws.onopen = ok; ws.onerror = () => err(new Error('DevTools connection failed')); });
  let id = 0;
  const pending = new Map();
  const listeners = [];
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    if (msg.id && pending.has(msg.id)) {
      const { ok, err } = pending.get(msg.id);
      pending.delete(msg.id);
      msg.error ? err(new Error(`${msg.error.message}`)) : ok(msg.result);
    } else if (msg.method) {
      for (const l of listeners) l(msg);
    }
  };
  const send = (method, params = {}, sessionId) => new Promise((ok, err) => {
    id += 1;
    pending.set(id, { ok, err });
    ws.send(JSON.stringify({ id, method, params, sessionId }));
  });
  const close = () => {
    try { ws.close(); } catch {}
    chrome.kill('SIGKILL');
    try { rmSync(profile, { recursive: true, force: true }); } catch {}
  };
  cleanup.push(close);
  return { send, listeners, close };
}

// --- run --------------------------------------------------------------------------

async function main() {
  const args = process.argv.slice(2);
  let scenarioPath, dist = 'accept/dist', shot;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--dist') dist = args[++i];
    else if (args[i] === '--screenshot') shot = args[++i];
    else if (!scenarioPath) scenarioPath = args[i];
    else fail(2, `unexpected ${args[i]}`);
  }
  if (!scenarioPath) fail(2, 'usage: scenario.mjs SCENARIO [--dist DIR] [--screenshot PATH]');
  const scenario = parseScenario(scenarioPath);
  try {
    statSync(join(dist, 'index.html'));
  } catch {
    fail(2, `${dist}/index.html not found; build the game first (npx vite build --outDir ${dist})`);
  }

  const server = await serve(resolve(dist));
  const browser = await launch();
  const errors = [];
  let status = 0;
  try {
    const { targetId } = await browser.send('Target.createTarget', { url: 'about:blank' });
    const { sessionId } = await browser.send('Target.attachToTarget', { targetId, flatten: true });
    const send = (m, p) => browser.send(m, p, sessionId);
    browser.listeners.push((msg) => {
      if (msg.sessionId !== sessionId) return;
      if (msg.method === 'Runtime.exceptionThrown') errors.push(msg.params.exceptionDetails.exception?.description || msg.params.exceptionDetails.text);
    });
    await send('Runtime.enable');
    await send('Page.enable');
    // A background tab losing focus releases held keys in Phaser mid-scenario.
    await send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await send('Emulation.setDeviceMetricsOverride', { ...SIZE, deviceScaleFactor: 1, mobile: false });
    await send('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/?test` });
    const evaluate = async (expression) => {
      const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
      return r.result.value;
    };
    await evaluate(`new Promise((ok, err) => {
      const t0 = Date.now();
      setTimeout(() => err(new Error('scene did not become ready')), 25000);
      const poll = () => window.harness ? window.harness.ready.then(() => ok(true)) :
        Date.now() - t0 > 20000 ? err(new Error('window.harness never appeared: is the page opened with ?test supported?')) : setTimeout(poll, 10);
      poll();
    })`);
    await send('Page.bringToFront');

    const failures = new Map(); // expectation -> first failing tick and value
    for (let tick = 0; ; tick++) {
      const due = scenario.expects.filter((e) => e.from <= tick && tick <= e.to && !failures.has(e));
      if (due.length) {
        const state = await evaluate('window.harness.state()');
        for (const e of due) {
          if (!(e.field in state)) {
            fail(1, `${scenarioPath}:${e.line}: no field ${e.field} (fields: ${Object.keys(state).join(', ')})`);
          }
          if (!holds(e, state[e.field])) failures.set(e, { tick, actual: state[e.field] });
        }
      }
      if (tick === scenario.ticks) break;
      for (const [action, down] of scenario.input.get(tick) || []) {
        const [key, code, keyCode] = KEYS[action];
        await send('Input.dispatchKeyEvent', {
          type: down ? 'keyDown' : 'keyUp', key, code,
          windowsVirtualKeyCode: keyCode, nativeVirtualKeyCode: keyCode,
          ...(down && key.length === 1 ? { text: key } : {}),
        });
      }
      await evaluate('window.harness.step(1)');
    }
    if (shot) {
      const { data } = await send('Page.captureScreenshot', { format: 'png', clip: { x: 0, y: 0, ...SIZE, scale: 1 } });
      mkdirSync(dirname(shot), { recursive: true });
      writeFileSync(shot, Buffer.from(data, 'base64'));
    }
    if (errors.length) {
      fail(1, `${scenarioPath}: the page threw: ${errors[0]}`);
    }
    const sorted = [...failures.entries()].sort((a, b) => a[0].line - b[0].line);
    for (const [e, f] of sorted) {
      process.stderr.write(`error: ${scenarioPath}:${e.line}: expected ${e.text} at tick ${f.tick}, got ${f.actual}\n`);
    }
    status = sorted.length ? 1 : 0;
    process.stdout.write(JSON.stringify({ scenario: scenarioPath, passed: !sorted.length, ticks: scenario.ticks, failed: sorted.map(([e, f]) => ({ line: e.line, tick: f.tick, actual: f.actual })), screenshot: shot ?? null }) + '\n');
  } catch (err) {
    process.stderr.write(`error: ${scenarioPath}: ${err.message}\n`);
    status = 1;
  } finally {
    browser.close();
    server.close();
  }
  process.exit(status);
}

main();
