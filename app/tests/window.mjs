// Drives the real app, Rust included, through WebKitWebDriver. Linux only:
//   npx tauri build --debug --no-bundle && xvfb-run -s "-screen 0 1280x800x24" node tests/window.mjs [folder for screenshots]
// Needs the package webkit2gtk-driver. Uses a data folder of its own.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const shots = process.argv[2];
if (shots) mkdirSync(shots, { recursive: true });
const data = mkdtempSync(join(tmpdir(), 'bench-window-'));
const env = { ...process.env, XDG_DATA_HOME: data, TAURI_AUTOMATION: 'true', TAURI_WEBVIEW_AUTOMATION: 'true' };
const driver = spawn('WebKitWebDriver', ['--port=4455'], { env, stdio: 'ignore' });
const wait = (ms) => new Promise((done) => setTimeout(done, ms));

async function call(method, path, body) {
  const r = await fetch(`http://127.0.0.1:4455${path}`, { method, body: body && JSON.stringify(body) });
  const { value } = await r.json();
  if (value?.error) throw new Error(`${value.error}: ${value.message}`);
  return value;
}
let session;
async function open() {
  const options = { binary: fileURLToPath(new URL('../../target/debug/bench-app', import.meta.url)) };
  const made = await call('POST', '/session', { capabilities: { alwaysMatch: { 'webkitgtk:browserOptions': options } } });
  session = `/session/${made.sessionId}`;
  await until(() => $text('#status').then((t) => t.length > 3), 'the app to start');
}
const js = (script, ...args) => call('POST', `${session}/execute/sync`, { script, args });
const $text = (s) => js('return document.querySelector(arguments[0])?.innerText ?? ""', s);
const click = (s) => js('const e = document.querySelector(arguments[0]); if (!e) throw Error("no " + arguments[0]); e.click()', s);
const has = (s) => js('return !!document.querySelector(arguments[0])', s);
async function until(test, what, ms = 8000) {
  for (const end = Date.now() + ms; Date.now() < end; await wait(60)) if (await test().catch(() => false)) return;
  await shot('failed');
  throw new Error(`Waited for ${what}. Status: ${await $text('#status')}`);
}
async function shot(name) {
  if (shots) writeFileSync(join(shots, `${name}.png`), Buffer.from(await call('GET', `${session}/screenshot`), 'base64'));
}
async function keys(text, modifier) {
  const press = (value) => [{ type: 'keyDown', value }, { type: 'keyUp', value }];
  const actions = modifier ? [{ type: 'keyDown', value: modifier }, ...press(text), { type: 'keyUp', value: modifier }] : [...text].flatMap(press);
  await call('POST', `${session}/actions`, { actions: [{ type: 'key', id: 'k', actions }] });
}
const CTRL = '\uE009', ENTER = '\uE007';
const sketch = join(data, 'io.github.aarav560.benchide/sketches/radar/radar.ino');

const failed = [];
async function check(name, test) {
  try {
    await test();
    console.log(`ok    ${name}`);
  } catch (e) {
    failed.push(name);
    console.log(`FAIL  ${name}\n      ${e.message}`);
  }
}

try {
  for (let i = 0; i < 50 && !(await call('GET', '/status').catch(() => null)); i++) await wait(200);
  await open();

  await check('first start opens the radar example on the simulator', async () => {
    assert.match(await $text('#addr'), /Simulated Uno/);
    await until(() => $text('.view-lines').then((t) => t.includes('Servo.h')), 'the code');
    await wait(400);
    await shot('1-start');
  });

  await check('Run plays every step, then opens Serial and asks about the radar', async () => {
    await click('#run');
    const phases = new Set();
    await until(async () => { phases.add(await $text('#run')); return has('.offer'); }, 'the offer', 15000);
    for (const p of ['Connecting', 'Writing', 'Verifying']) assert.ok(phases.has(p), `saw ${[...phases]}`);
    assert.match(await $text('#status'), /plays a radar demo/);
    await shot('2-offer');
  });

  await check('the offer opens a live radar', async () => {
    await click('.offer .main');
    await until(() => $text('.read').then((t) => /^\d+\s*cm$/.test(t)), 'a distance');
    await wait(5200);
    await shot('3-radar');
    const distance = parseInt(await $text('.read'), 10);
    assert.ok(distance >= 12 && distance <= 24, `nearest is ${distance}`);
  });

  await check('frames keep coming (60 per second is checked in flows.mjs, on the engine Windows uses)', async () => {
    const times = await call('POST', `${session}/execute/async`, { args: [], script: `
      const done = arguments[0], t = []; requestAnimationFrame(function f(n) { t.push(n); t.length < 150 ? requestAnimationFrame(f) : done(t); });` });
    const gaps = times.slice(1).map((t, i) => t - times[i]).sort((a, b) => a - b);
    console.log(`      frame time: median ${gaps[75].toFixed(1)} ms, 95% ${gaps[141].toFixed(1)} ms, longest ${gaps.at(-1).toFixed(1)} ms`);
    assert.ok(gaps[75] < 60);
  });

  await check('a second Run goes straight to the radar', async () => {
    await click('.stack .close');
    await wait(500);
    await click('#run');
    await until(() => js('return !document.querySelector("#run").disabled'), 'the upload', 15000);
    assert.equal(await has('.offer'), false);
    await until(() => $text('.read').then((t) => /\d/.test(t)), 'the radar');
  });

  await check('typing is saved and Serial, Plot and Pins open', async () => {
    await js('document.querySelector(".monaco-editor textarea, .monaco-editor .native-edit-context").focus()');
    await keys('\uE011', CTRL); // Home: to the top of the file
    await keys('// hello' + ENTER);
    await until(async () => readFileSync(sketch, 'utf8').startsWith('// hello'), 'the file on disk');
    for (const [name, shows] of [['Serial', 'pre'], ['Plot', '.legend b'], ['Pins', 'dt']]) {
      if (!(await has(`section[aria-label=${name}]`))) await click(`#tiles [aria-label=${name}]`);
      await until(() => has(`.view ${shows}`), name);
      await wait(name === 'Plot' ? 2500 : 700);
      await shot(`4-${name.toLowerCase()}`);
    }
    assert.match(await $text('dl'), /trigPin/);
  });

  await check('a panel runs in its frame, draws, and cannot reach the app', async () => {
    await click('#tiles [aria-label=Panels]');
    await until(() => has('#list button'), 'the list');
    await js('[...document.querySelectorAll("#list button")].find((b) => b.innerText.includes("Table")).click()');
    await until(() => has('iframe.ready'), 'the panel');
    const frame = await call('POST', `${session}/element`, { using: 'css selector', value: 'iframe' });
    await call('POST', `${session}/frame`, { id: frame });
    await until(() => js('return document.body.innerText.includes("Average") && /\\d/.test(document.body.innerText)'), 'values in the table');
    const out = await call('POST', `${session}/execute/async`, { args: [], script: `
      const done = arguments[0], out = {};
      const attempt = async (name, f) => { try { out[name] = String(await f()); } catch { out[name] = 'refused'; } };
      (async () => {
        await attempt('tauri', () => window.__TAURI_INTERNALS__ ? 'open' : 'refused');
        await attempt('ipc', () => fetch('ipc://localhost/hello', { method: 'POST' }).then((r) => 'open ' + r.status));
        await attempt('parent', () => parent.document.title);
        await attempt('storage', () => localStorage.length);
        done(out);
      })();` });
    assert.deepEqual(out, { tauri: 'refused', ipc: 'refused', parent: 'refused', storage: 'refused' });
    await call('POST', `${session}/frame`, { id: null });
    await shot('4-panel');
  });

  await check('the command bar finds commands', async () => {
    await keys('k', CTRL);
    await until(() => has('#cmd input'), 'the bar');
    await keys('verify');
    await until(() => js('return document.querySelectorAll("#list button").length === 1'), 'one match');
    await wait(500);
    await shot('5-commands');
    await keys(ENTER);
    await until(() => js('return !document.querySelector("#run").disabled'), 'the compiler to answer', 40000);
    const text = await $text('#status');
    console.log(`      status: ${text.replaceAll('\n', ' ')}`);
    await shot('6-verify');
    assert.match(text, /not installed|not found|Compiled/);
  });

  await check('the language server completes and formats (needs its tools and the Uno compiler)', async () => {
    if (process.env.LANGUAGE !== '1') return console.log('      skipped: set LANGUAGE=1 when the tools are there');
    const before = readFileSync(sketch, 'utf8');
    await js('document.querySelector(".monaco-editor textarea, .monaco-editor .native-edit-context").focus()');
    await keys('\uE010', CTRL);
    await keys(ENTER + 'void more() {' + ENTER);
    // The first answer has to wait until the server has read the board's headers.
    for (let i = 0; i < 25 && !(await has('.suggest-widget.visible .monaco-list-row')); i++) {
      await keys('digitalWr');
      await until(() => has('.suggest-widget.visible .monaco-list-row'), 'a suggestion', 1500).catch(() => {});
      if (!(await has('.suggest-widget.visible .monaco-list-row'))) await keys('\uE003'.repeat(9));
    }
    const row = await $text('.suggest-widget .monaco-list-row');
    await shot('8-suggest');
    assert.match(row, /digitalWrite/);
    await keys(ENTER);
    await until(() => $text('.view-lines').then((t) => /digitalWrite\(/.test(t)), 'the completed name');
    await until(() => has('.parameter-hints-widget.visible'), 'the parameters', 5000);
    await shot('9-parameters');
    // Leave the placeholders, close the line and let clang-format put it right.
    await keys('\uE00C');
    await keys('\uE00C');
    await keys('\uE010');
    await keys(';' + ENTER + 'int   q=1  ;');
    await keys('k', CTRL);
    await until(() => has('#cmd input'), 'the bar');
    await keys('format' + ENTER);
    await until(async () => readFileSync(sketch, 'utf8').includes('  int q = 1;'), 'the formatted line on disk');
    // Back to the text from before, one step at a time.
    for (let i = 0; i < 40 && readFileSync(sketch, 'utf8') !== before; i++) {
      await keys('z', CTRL);
      await wait(1100); // longer than the pause before a save
    }
    assert.equal(readFileSync(sketch, 'utf8'), before);
  });

  await check('a real mistake is shown at its line (needs the Uno compiler)', async () => {
    if (!/Compiled/.test(await $text('#status'))) return console.log('      skipped: no compiler');
    const before = readFileSync(sketch, 'utf8');
    await js('document.querySelector(".monaco-editor textarea, .monaco-editor .native-edit-context").focus()');
    await keys('\uE010', CTRL); // End: to the bottom of the file
    await keys('int x = 1 int y;');
    await click('#run');
    await until(() => has('.errpill'), 'the error', 40000);
    await wait(500);
    await shot('7-error');
    assert.match(await $text('#status'), /Not uploaded\. Line \d+ has an error/);
    await keys('z', CTRL);
    await until(() => js('return !document.querySelector(".errpill")'), 'the error to go');
    await until(async () => !readFileSync(sketch, 'utf8').includes('int y;'), 'the undone text on disk');
  });

  await check('everything is back after a restart', async () => {
    await click('#tiles [aria-label=Radar]');
    await wait(500);
    await call('DELETE', session);
    await wait(700);
    await open();
    await until(() => $text('.read').then((t) => /\d/.test(t)), 'the radar to come back');
    assert.match(await $text('.view-lines'), /hello/);
  });
} finally {
  if (session) await call('DELETE', session).catch(() => {});
  driver.kill();
}
process.exit(failed.length ? 1 : 0);
