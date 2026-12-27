// Drives the window in Chromium, the engine behind WebView2, with a scripted backend.
// Covers what needs a compiler or a board. Run `npx vite build` first, then:
//   node tests/flows.mjs [folder for screenshots]
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { chromium } from 'playwright';
import { preview } from 'vite';

const shots = process.argv[2];
if (shots) mkdirSync(shots, { recursive: true });

/** Runs in the page before the app: the same commands as app/src-tauri/src/lib.rs, answered from `window.bench`. */
function fake() {
  const callbacks = new Map();
  let ids = 0;
  const sender = (mark) => {
    const id = Number(mark.split(':')[1]);
    let index = 0;
    return (message) => callbacks.get(id)?.({ index: index++, message });
  };
  const wait = (ms) => new Promise((done) => setTimeout(done, ms));
  const quiet = { text: '', readings: [], format: null, unclear: [], bad: 0, lost: 0, state: null };
  const fail = (o) => { throw { message: '', fix: null, diagnostics: [], output: '', missing: null, ...o }; };
  const b = (window.bench = {
    calls: [], disk: {}, answer: true, send: null, broken: false, installed: true, readOnly: false, ports: [
      { port: 'COM3', fqbn: 'arduino:avr:uno', name: 'Arduino Uno', simulated: false },
      { port: 'COM5', fqbn: null, name: 'USB Serial', simulated: false },
    ],
    batch: (part) => b.send?.({ ...quiet, ...part }),
  });
  const folder = 'C:\\Sketches\\radar';
  const code = (n) => `void setup() {\n  Serial.begin(115200);\n}\n${'\n'.repeat(n)}void loop() {\n  delay(30)\n}\n`;
  const sketch = () => ({ folder, name: 'radar', files: [
    { name: 'radar.ino', text: b.disk['radar.ino'] ?? 'void setup() {}\nvoid loop() {}\n' }, { name: 'motor.h', text: b.disk['motor.h'] ?? code(60) }] });
  const steps = async (on, phases) => {
    for (const phase of phases) for (let i = 0; i <= 5; i++) { on({ phase, part: i / 5 }); await wait(16); }
  };
  const commands = {
    hello: () => ({ ui: null, known: [['arduino:avr:uno', 'Arduino Uno'], ['esp32:esp32:esp32', 'ESP32']] }),
    boards: () => [...b.ports, { port: 'Simulator', fqbn: 'arduino:avr:uno', name: 'Simulated Uno', simulated: true }],
    open_example: sketch, open_sketch: sketch,
    remember: () => null, disconnect: () => { b.send = null; }, send: () => null, builds: () => [{ id: 1, time: 1, board: 'arduino:avr:uno@COM3' }],
    pick_board: ({ port, fqbn }) => { b.ports = b.ports.map((p) => (p.port === port ? { ...p, fqbn, name: 'ESP32' } : p)); },
    save_file: ({ name, text }) => { if (b.readOnly) fail({ message: `${name} was not saved: Access is denied.` }); b.disk[name] = text; },
    connect: ({ onBatch }) => { b.send = sender(onBatch); return 115200; },
    compile: async ({ onStep, background }) => {
      if (!background) await steps(sender(onStep), ['Compiling']);
      if (!b.installed) fail({ message: 'Support for arduino:avr is not installed.', missing: 'platform' });
      if (b.broken) fail({ message: 'The sketch has errors.', output: 'motor.h:66: error', diagnostics: [{ error: true, message: "expected ';' before '}' token <img src=x onerror=window.pwned=1>", file: 'C:\\Sketches\\radar\\motor.h', line: 65, column: 12 }] });
      return { sections: [{ name: 'text', size: 5214, max: 32256 }], warnings: [], reused: false };
    },
    upload: async ({ onStep }) => { await steps(sender(onStep), ['Connecting', 'Comparing', 'Writing', 'Verifying']); return { board: 'ATmega328P', size: 5214, written: 256, repaired: 0, seconds: 1.4, simulated: false }; },
    roll_back: async ({ onStep }) => { await steps(sender(onStep), ['Writing']); return { board: 'ATmega328P', size: 5000, written: 512, repaired: 0, seconds: 1, simulated: false }; },
    install: async ({ onStep }) => { const on = sender(onStep); for (let i = 0; i <= 4; i++) { on({ label: 'Downloading arduino:avr', done: i * 1e7, total: 4e7 }); await wait(30); } b.installed = true; },
    'plugin:dialog|message': () => (b.answer ? 'Yes' : 'No'), 'plugin:event|listen': () => 1,
  };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main', windowLabel: 'main' } },
    transformCallback: (f) => { callbacks.set(++ids, f); return ids; },
    unregisterCallback: (id) => callbacks.delete(id),
    invoke: async (name, args = {}) => {
      const plain = JSON.parse(JSON.stringify(args, (_, v) => (typeof v?.id === 'number' && 'onmessage' in v ? `__CHANNEL__:${v.id}` : v)));
      b.calls.push([name, plain]);
      if (!commands[name]) throw `unexpected command ${name}`;
      return commands[name](plain);
    },
  };
}

const server = await preview({ preview: { port: 4181 }, logLevel: 'silent' });
const browser = await chromium.launch();
const failed = [];
async function check(name, test) {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  try {
    await page.addInitScript(fake);
    await page.goto('http://localhost:4181');
    await page.locator('#status', { hasText: 'Ready' }).waitFor({ timeout: 8000 });
    await test(page);
    assert.deepEqual(errors, []);
    console.log(`ok    ${name}`);
  } catch (e) {
    failed.push(name);
    console.log(`FAIL  ${name}\n      ${e.message.slice(0, 600)} ${errors}`);
    if (shots) await page.screenshot({ path: `${shots}/failed-${failed.length}.png` });
  }
  await page.close();
}
const says = (page, text) => page.locator('#status', { hasText: text }).waitFor({ timeout: 6000 });
const shot = (page, name) => shots && page.screenshot({ path: `${shots}/${name}.png` });
const batch = (page, part) => page.evaluate((p) => window.bench.batch(p), part);
const bench = (page, change) => page.evaluate((c) => Object.assign(window.bench, c), change);
const calls = (page, name) => page.evaluate((n) => window.bench.calls.filter((c) => c[0] === n).map((c) => c[1]), name);

await Promise.all([
  check('a compile error opens its file and stands at its line; editing clears it', async (page) => {
    await bench(page, { broken: true });
    await page.click('#run');
    await says(page, 'Not uploaded. Line 65 of motor.h has an error.');
    await page.locator('.errpill', { hasText: "expected ';'" }).waitFor();
    await page.waitForTimeout(500);
    await shot(page, 'error');
    assert.equal(await page.evaluate(() => window.pwned), undefined);
    assert.equal((await calls(page, 'upload')).length, 0);
    await page.locator('.view-line', { hasText: 'delay(30)' }).click();
    await page.keyboard.press('End');
    await page.keyboard.type(';');
    await page.locator('.errpill').waitFor({ state: 'detached' });
    await page.waitForFunction(() => window.bench.disk['motor.h']?.includes('delay(30);'));
  }),
  check('board support is installed only after a yes, then Run goes on', async (page) => {
    await bench(page, { installed: false, answer: false });
    await page.click('#run');
    await page.click('text=Install it');
    await page.waitForTimeout(200);
    assert.equal((await calls(page, 'install')).length, 0);
    await bench(page, { answer: true });
    await page.click('text=Install it');
    await says(page, 'of 40 MB');
    await says(page, 'Uploaded and verified in 1.4 s. Wrote only the 0.3 KB that changed.');
  }),
  check('a board with a shared USB chip is asked about, not guessed', async (page) => {
    await page.click('#addr');
    await page.locator('#list button', { hasText: 'USB Serial' }).click();
    await page.locator('#list button', { hasText: 'ESP32' }).click();
    await page.locator('#addr', { hasText: 'ESP32' }).waitFor();
    assert.deepEqual(await calls(page, 'pick_board'), [{ port: 'COM5', fqbn: 'esp32:esp32:esp32' }]);
  }),
  check('named values offer a plot; the choice is remembered', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await page.waitForFunction(() => window.bench.send);
    await page.evaluate(() => {
      let t = 0;
      setInterval(() => window.bench.batch({ text: `temp:${20 + Math.sin(t / 900)}\n`, readings: [{ t: (t += 50), fields: [{ name: 'temp', value: 20 + Math.sin(t / 900) }] }], format: t === 50 ? ['labels', 'plot'] : null }), 50);
    });
    await page.click('text=Open Plot');
    await page.locator('#legend', { hasText: 'temp' }).waitFor();
    await page.waitForTimeout(3000);
    await shot(page, 'plot');
    const saved = (await calls(page, 'remember')).at(-1).ui.spaces[0];
    assert.equal(saved.live, 'plot');
  }),
  check('unclear data asks which way to read it', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await page.waitForFunction(() => window.bench.send);
    await batch(page, { unclear: ['radar-decimal', 'radar'] });
    await page.click('text=Angle and decimal distance');
    await page.waitForFunction(() => window.bench.calls.filter((c) => c[0] === 'connect').length === 2);
    assert.equal((await calls(page, 'connect')).at(-1).format, 'radar-decimal');
  }),
  check('text from the board is shown as text, and unplugging reconnects', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await page.waitForFunction(() => window.bench.send);
    await batch(page, { text: '<img src=x onerror="window.pwned=1">hello\n' });
    await page.locator('pre', { hasText: '<img' }).waitFor();
    assert.equal(await page.evaluate(() => window.pwned), undefined);
    await page.fill('form input', 'go');
    await page.press('form input', 'Enter');
    assert.deepEqual(await calls(page, 'send'), [{ text: 'go\n' }]);
    const ports = await page.evaluate(() => window.bench.ports);
    await bench(page, { ports: [] });
    await batch(page, { state: { is: 'closed', why: 'COM3 was unplugged.' } });
    await says(page, 'COM3 was unplugged. It reconnects');
    await page.waitForTimeout(1700);
    await bench(page, { ports });
    await page.waitForFunction(() => window.bench.calls.filter((c) => c[0] === 'connect').length === 2);
  }),
  check('a file that cannot be saved stops the upload', async (page) => {
    await bench(page, { readOnly: true });
    await page.locator('.view-line').first().click();
    await page.keyboard.type('x');
    await page.keyboard.press('Control+Enter');
    await says(page, 'Access is denied');
    assert.equal((await calls(page, 'upload')).length, 0);
  }),
  check('an earlier upload can be brought back', async (page) => {
    await page.keyboard.press('Control+k');
    await page.keyboard.type('earlier');
    await page.keyboard.press('Enter');
    await page.locator('#list button', { hasText: 'Latest' }).click();
    await says(page, 'Went back to an earlier upload.');
    assert.equal((await calls(page, 'roll_back'))[0].id, 1);
  }),
  check('files changed by another program are read again', async (page) => {
    await bench(page, { disk: { 'radar.ino': '// from outside\n' } });
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
    await page.locator('.view-line', { hasText: 'from outside' }).waitFor();
    await page.waitForTimeout(900);
    assert.equal((await calls(page, 'save_file')).length, 0);
  }),
  check('the hidden sidebar comes back at the edge', async (page) => {
    const left = () => page.locator('#side').evaluate((e) => Math.round(e.getBoundingClientRect().left));
    await page.keyboard.press('Control+b');
    await page.waitForTimeout(700);
    assert.equal(await left(), -228);
    await page.mouse.move(600, 300);
    await page.mouse.move(2, 300);
    await page.waitForTimeout(700);
    assert.equal(await left(), 0);
    await page.mouse.move(600, 300);
    await page.waitForTimeout(700);
    assert.equal(await left(), -228);
  }),
]);

// Alone, so that the other pages do not disturb the measurement.
await check('typing and the radar stay at 60 frames per second', async (page) => {
  await page.evaluate(() => { window.bench.ports = [{ port: 'COM3', fqbn: 'arduino:avr:uno', name: 'Arduino Uno', simulated: false }]; });
  await page.click('#run');
  await page.waitForFunction(() => window.bench.send && !document.querySelector('#run').disabled);
  await page.evaluate(() => {
    let i = 0;
    setInterval(() => window.bench.batch({ text: 'x', format: i ? null : ['radar', 'radar'], readings: [{ t: i * 30, fields: [{ name: 'angle', value: 15 + Math.abs((i % 300) - 150) }, { name: 'distance', value: 20 + (i++ % 40) }] }] }), 30);
  });
  await page.click('text=Open Radar');
  await page.waitForTimeout(6000);
  await page.locator('.view-line').first().click();
  const measure = page.evaluate(() => new Promise((done) => {
    const t = [];
    requestAnimationFrame(function f(n) { t.push(n); if (t.length < 240) requestAnimationFrame(f); else done(t.slice(1).map((x, i) => x - t[i]).sort((a, b) => a - b)); });
  }));
  await page.keyboard.type('// typing while the radar turns ', { delay: 40 });
  const gaps = await measure;
  console.log(`      frame time: median ${gaps[120].toFixed(1)} ms, 95% ${gaps[227].toFixed(1)} ms, longest ${gaps.at(-1).toFixed(1)} ms`);
  assert.ok(gaps[120] < 18 && gaps[227] < 25);
  await shot(page, 'radar');
});

await browser.close();
await server.close();
process.exit(failed.length ? 1 : 0);
