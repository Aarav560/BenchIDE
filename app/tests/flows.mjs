// Drives the window in Chromium, the engine behind WebView2, with a scripted backend.
// Covers what needs a compiler or a board. Run `npx vite build` first, then:
//   node tests/flows.mjs [folder for screenshots]
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { preview } from 'vite';

// Set another port to run several parts of this file at once.
const PORT = Number(process.env.PORT ?? 4181);
const shots = process.argv[2];
if (shots) mkdirSync(shots, { recursive: true });

// Panels are served as app/src-tauri/src/panels.rs does it, with the same policy.
const root = (path) => fileURLToPath(new URL(`../${path}`, import.meta.url));
const POLICY = readFileSync(root('src-tauri/src/panels.rs'), 'utf8').match(/const POLICY: &str = "([^"]+)"/)[1].replace(/\\\s*\n\s*/g, '');
const own = ['gauges', 'orientation', 'map', 'matrix', 'heatmap', 'table', 'controls'].map((id) => [id, root(`panels/${id}`), true]);
const added = [['radar-example', root('../examples/panels/radar'), false], ['plot-example', root('../examples/panels/plot'), false]];
const panels = [...own, ...added].map(([id, folder, built_in]) => {
  const m = JSON.parse(readFileSync(`${folder}/panel.json`, 'utf8'));
  return { inputs: [], settings: [], permissions: [], ...m, inputs: (m.inputs ?? []).map((i) => ({ optional: false, ...i })), id, built_in, allowed: built_in ? (m.permissions ?? []) : [], folder: built_in ? null : folder };
});
// Real pins, read from the boards' packages.
const maps = JSON.parse(readFileSync(root('tests/boards.json'), 'utf8'));
const strange = (id, permissions = []) => ({ id, name: id, version: '1.0.0', about: '', inputs: [], settings: [], permissions, built_in: false, allowed: [], folder: '/x' });
panels.push(strange('escape', ['send']), strange('loop'));
const PAGES = {
  // Tries everything that a panel must not be able to do.
  escape: `export default async function (panel) {
    const out = {};
    const attempt = async (name, f) => { try { out[name] = String(await f()); } catch (e) { out[name] = 'refused'; } };
    await attempt('tauri', () => window.__TAURI_INTERNALS__ ? 'open' : 'refused');
    await attempt('ipc', () => fetch('http://ipc.localhost/hello', { method: 'POST' }).then(() => 'open'));
    await attempt('net', () => fetch('http://localhost:${PORT}/').then(() => 'open'));
    await attempt('image', () => new Promise((yes, no) => { const i = new Image(); i.onload = () => yes('open'); i.onerror = no; i.src = 'http://localhost:${PORT}/pixel.png'; }));
    await attempt('parent', () => parent.document.title);
    await attempt('storage', () => localStorage.length);
    await attempt('window', () => window.open('about:blank') ? 'open' : 'refused');
    await attempt('leave', () => { top.location.href = 'about:blank'; return 'open'; });
    await attempt('eval', () => (0, eval)('"open"'));
    panel.root.append(panel.el('pre', { id: 'out' }, JSON.stringify(out)), panel.el('button', { id: 'send', onclick: () => { for (let i = 0; i < 100; i++) panel.send('n' + i + '\\n'); } }, 'Send'));
  }`,
  loop: `export default function (panel) { setTimeout(() => { for (;;); }, 300); }`,
};
async function servePanel(route) {
  const [id, ...rest] = new URL(route.request().url()).pathname.slice(1).split('/');
  const file = rest.join('/');
  const from = ['shared', 'maker'].includes(id) ? root(`panels/${id}`) : [...own, ...added].find((p) => p[0] === id)?.[1];
  const path = file ? from && `${from}/${file}` : root('panels/shared/page.html');
  const made = file === 'panel.js' && (await route.request().frame().page().evaluate((id) => window.bench.made[id], id).catch(() => null));
  const body = made || (PAGES[id] && file === 'panel.js') ? made || PAGES[id] : path && existsSync(path) ? readFileSync(path) : null;
  const type = { js: 'text/javascript', css: 'text/css', woff2: 'font/woff2' }[file.split('.').pop()] ?? 'text/html';
  await route.fulfill({ status: body === null ? 404 : 200, body: body ?? '', headers: { 'content-type': type, 'content-security-policy': POLICY, 'access-control-allow-origin': '*' } });
}

/** Runs in the page before the app: the same commands as app/src-tauri/src/lib.rs, answered from `window.bench`. */
function fake([panels, maps]) {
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
    calls: [], made: {}, claude: 'off', byHand: false, disk: {}, answer: true, send: null, broken: false, installed: true, lock: null, ui: null, panels, maps, crash: null, readOnly: false, ports: [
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
    hello: () => ({ ui: JSON.parse(sessionStorage.ui ?? 'null'), known: [['arduino:avr:uno', 'Arduino Uno'], ['esp32:esp32:esp32', 'ESP32']], warnings: '', board_lists: [] }),
    remember: ({ ui }) => { sessionStorage.ui = JSON.stringify(ui); },
    panels: () => b.panels, panel_stamp: () => b.stamp ?? 1, library_panels: () => (b.brings ? [['RadarKit', '/lib/RadarKit']] : []), add_panel: () => 'plot-example',
    allow_panel: ({ id, permission }) => { b.panels = b.panels.map((p) => (p.id === id ? { ...p, allowed: [permission] } : p)); },
    save_module: ({ manifest, code, before }) => {
      if (b.byHand && before !== null) return false;
      b.made[manifest.id] = code;
      const old = b.panels.find((p) => p.id === manifest.id);
      b.panels = [...b.panels.filter((p) => p !== old), { ...manifest, built_in: false, allowed: old?.allowed ?? [], folder: '/x' }];
      return true;
    },
    installation: () => [!b.portable, 'C:\\Data\\benchide'], uninstall: () => null, claude_desktop: () => b.claude, connect_claude: ({ on }) => { b.claude = on ? 'on' : 'off'; },
    remove_panel: ({ id }) => { b.panels = b.panels.filter((p) => p.id !== id); },
    all_boards: () => [['esp32:esp32:esp32c6', 'ESP32C6 Dev Module'], ['arduino:avr:mega', 'Arduino Mega'], ['rp2040:rp2040:rpipico', 'Raspberry Pi Pico'], ['esp8266:esp8266:nodemcuv2', 'NodeMCU 1.0'],
      ['teensy:avr:teensy41', 'Teensy 4.1'], ['STMicroelectronics:stm32:Nucleo_64', 'Nucleo-64'], ['arduino:avr:nano', 'Arduino Nano'], ['a:b:unheard', 'Unheard Of']], pinned: () => b.lock, pop_out: ({ query }) => { b.popped = query; },
    pin: () => (b.lock = { profile: 'pinned', fqbn: 'arduino:avr:uno', platforms: [{ name: 'arduino:avr', version: '1.8.8', from: '' }], libraries: [{ name: 'Servo', version: '1.3.0', from: '' }] }),
    unpin: () => { b.lock = null; }, restore: () => null, set_warnings: () => null, program_path: () => 'C:\\Apps\\BenchIDE.exe',
    board_details: ({ fqbn }) => { const map = b.maps[fqbn.split(':').slice(0, 3).join(':')]; if (!map) fail({ message: 'Not installed.' }); return { name: 'Arduino Uno', options: [{ id: 'cpu', label: 'Processor', values: [['a', 'New Bootloader', true], ['b', 'Old Bootloader', false]] }], programmers: [['usbasp', 'USBasp'], ['isp', 'Arduino as ISP']], map }; },
    find_headers: ({ headers }) => headers.map((header) => ({ header, sure: header !== 'odd.h', clear: header === 'DHT.h', boards: header === 'esp_now.h' ? ['ESP32'] : [], libraries: header === 'esp_now.h' ? [] : ['Best', 'Other'].map((n, i) => ({ id: `${n} ${header}`, name: `${n} ${header}`, author: 'Ann <a@b.c>', about: 'Reads <b>things</b>.', website: '', installed: '', versions: ['2.0.0', '1.0.0'], fits: true, size: 20000 })) })),
    libraries: ({ words }) => [{ id: 'Servo', name: 'Servo', author: 'Arduino', about: 'Controls <b>servo</b> motors.', website: '', installed: '1.2.2', versions: ['1.3.0', '1.2.2'], fits: true, size: 60000 },
      { id: 'RadarKit', name: 'RadarKit', author: 'Somebody', about: 'Draws radars.', website: '', installed: '', versions: ['2.0.0'], fits: false, size: 9000 }].filter((p) => p.name.toLowerCase().includes(words.toLowerCase())),
    board_packages: () => [{ id: 'esp32:esp32', name: 'esp32', author: 'Espressif', about: 'ESP32 boards', website: '', installed: '', versions: ['3.3.4'], fits: true, size: 0 }],
    dependencies: () => [{ name: 'RadarKit', needed: '2.0.0', installed: '' }, { name: 'Servo', needed: '1.3.0', installed: '1.2.2' }],
    change: async ({ change, onStep }) => { const on = sender(onStep); on({ label: 'Downloading', done: 1, total: 2 }); await wait(30); if (change.id === 'RadarKit') b.brings = true; },
    examples: () => [{ library: 'Servo', name: 'Sweep', path: '/lib/Servo/examples/Sweep' }, { library: '', name: 'Blink', path: '/ex/Blink' }], copy_example: () => ({ folder: 'C:\\Sketches\\Sweep', name: 'Sweep', files: [{ name: 'Sweep.ino', text: '// sweep\n' }] }),
    add_list: () => null, export: () => 'C:\\Sketches\\radar\\build', program: () => null, burn_bootloader: () => null, start_language: () => false,
    memory: () => ({ symbols: [{ name: 'loop', from: 'radar.ino', flash: 900, ram: 0 }, { name: 'servos', from: 'Servo', flash: 0, ram: 36 }], sources: [['radar.ino', 2100, 9], ['Servo', 1400, 36], ['Arduino core', 1700, 180]] }),
    decode_crash: () => b.crash, read_source: ({ path }) => `// ${path}\n`, add_file: ({ name }) => { b.disk[name] = ''; const s = sketch(); s.files.push({ name, text: '' }); return s; },
    open_assistant: ({ onCall }) => { b.call = sender(onCall); }, close_assistant: () => { b.call = null; }, answer_assistant: (a) => { (b.answers ??= {})[a.id] = a; },
    record: () => null, stop_recording: () => null, save_text: ({ text }) => { b.saved = text; }, tile: async () => new Promise((done) => { const c = document.createElement('canvas'); c.width = c.height = 256; c.getContext('2d').fillRect(0, 0, 128, 128); c.toBlob(async (b) => done(await b.arrayBuffer())); }),
    boards: () => [...b.ports, { port: 'Simulator', fqbn: 'arduino:avr:uno', name: 'Simulated Uno', simulated: true }],
    new_sketch: ({ path }) => { const name = path.split('\\').pop(); return { folder: path, name, files: [{ name: `${name}.ino`, text: 'void setup() {}\nvoid loop() {}\n' }] }; },
    split_sketch: ({ name }) => { const own = name.slice(0, -4); const text = b.disk[name]; delete b.disk[name]; return { folder: `C:\\Sketches\\${own}`, name: own, files: [{ name, text }] }; },
    copy_sketch: ({ path }) => { const name = path.split('\\').pop(); return { folder: path, name, files: [{ name: `${name}.ino`, text: sketch().files[0].text }] }; },
    adopt_sketch: () => ({ folder: 'C:\\Downloads\\servo', name: 'servo', files: [{ name: 'servo.ino', text: '' }] }),
    open_example: ({ name }) => (name ? { folder: `C:\\Sketches\\${name}`, name, files: [{ name: `${name}.ino`, text: '// example\n' }] } : sketch()), share_module: () => null, open_sketch: ({ path }) => { if (path === b.openFrom) fail({ message: 'Arduino needs a folder.' }); return sketch(); },
    disconnect: () => { b.send = null; }, send: () => null, builds: () => [{ id: 1, time: 1, board: 'arduino:avr:uno@COM3' }],
    pick_board: ({ port, fqbn }) => { b.ports = b.ports.map((p) => (p.port === port ? { ...p, fqbn, name: 'ESP32' } : p)); },
    save_file: ({ name, text }) => { if (b.readOnly) fail({ message: `${name} was not saved: Access is denied.` }); b.disk[name] = text; },
    connect: ({ onBatch, port, speed }) => { const to = sender(onBatch); (b.sends ??= {})[port] = to; b.send = to; return speed ?? 115200; },
    compile: async ({ onStep, background }) => {
      if (!background) await steps(sender(onStep), ['Compiling']);
      if (!b.installed) fail({ message: 'Support for arduino:avr is not installed.', missing: 'platform' });
      if (b.broken) fail({ message: 'The sketch has errors.', output: 'motor.h:66: error', headers: b.headers ?? [], diagnostics: Array.isArray(b.broken) ? b.broken : [{ error: true, message: "expected ';' before '}' token <img src=x onerror=window.pwned=1>", file: 'C:\\Sketches\\radar\\motor.h', line: 65, column: 12 }] });
      return { sections: [{ name: 'text', size: 5214, max: 32256 }], warnings: [], reused: false };
    },
    upload: async ({ onStep }) => { if (b.uploadFails) fail(b.uploadFails); await steps(sender(onStep), ['Connecting', 'Comparing', 'Writing', 'Verifying']); return { board: 'ATmega328P', size: 5214, written: 256, repaired: 0, seconds: 1.4, baud: 57600, simulated: false }; },
    roll_back: async ({ onStep }) => { await steps(sender(onStep), ['Writing']); return { board: 'ATmega328P', size: 5000, written: 512, repaired: 0, seconds: 1, baud: 57600, simulated: false }; },
    install: async ({ onStep }) => { const on = sender(onStep); for (let i = 0; i <= 4; i++) { on({ label: 'Downloading arduino:avr', done: i * 1e7, total: 4e7 }); await wait(30); } b.installed = true; },
    'plugin:event|listen': () => 1, 'plugin:window|close': () => null, 'plugin:dialog|open': () => b.openFrom, 'plugin:dialog|save': () => b.saveTo ?? 'C:\\out.txt',
  };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main', windowLabel: 'main' } },
    transformCallback: (f) => { callbacks.set(++ids, f); return ids; },
    convertFileSrc: (path, protocol) => `http://${protocol}.localhost/${path}`,
    unregisterCallback: (id) => callbacks.delete(id),
    invoke: async (name, args = {}) => {
      const plain = JSON.parse(JSON.stringify(args, (_, v) => (typeof v?.id === 'number' && 'onmessage' in v ? `__CHANNEL__:${v.id}` : v)));
      b.calls.push([name, plain]);
      if (!commands[name]) throw `unexpected command ${name}`;
      return commands[name](plain);
    },
  };
}

const server = await preview({ preview: { port: PORT }, logLevel: 'silent' });
// The app asks its browser for the same: a panel of another site gets a process of its own.
const browser = await chromium.launch({ args: ['--site-per-process'] });
const failed = [];
const wanted = process.argv[3];
const free = Array.from({ length: 4 }, () => Promise.resolve());
/** Four pages at a time: more would only slow each other down. */
async function check(name, test) {
  if (wanted && !name.includes(wanted)) return;
  const slot = free.shift();
  let done;
  free.push(new Promise((f) => (done = f)));
  await slot;
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const page = await context.newPage();
  page.setDefaultTimeout(8000);
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  try {
    await page.route('http://panel.localhost/**', servePanel);
    await page.addInitScript(fake, [panels, maps]);
    await page.goto(`http://localhost:${PORT}`);
    await page.locator('#status', { hasText: 'Ready' }).waitFor({ timeout: 8000 });
    await test(page);
    assert.deepEqual(errors, []);
    console.log(`ok    ${name}`);
  } catch (e) {
    failed.push(name);
    console.log(`FAIL  ${name}\n      ${e.message.slice(0, 900)} ${errors}`);
    if (shots) await page.screenshot({ path: `${shots}/failed-${failed.length}.png` }).catch(() => {});
  }
  await context.close();
  done();
}
const says = (page, text) => page.locator('#status', { hasText: text }).waitFor({ timeout: 6000 });
const shot = (page, name) => shots && page.screenshot({ path: `${shots}/${name}.png` });
const batch = (page, part) => page.evaluate((p) => window.bench.batch(p), part);
const bench = (page, change) => page.evaluate((c) => Object.assign(window.bench, c), change);
const answer = (page, choice) => page.locator('.ask button', { hasText: choice }).first().click();
/** Sends one kind of data again and again, like a board. `value` is code for the fields at `t`. */
const stream = (page, fields, port = 'COM3') => page.evaluate(([code, port]) => {
  const make = new Function('t', `return ${code}`);
  let t = 0;
  setInterval(() => { const f = make((t += 40)); window.bench.sends[port]({ text: `${Object.entries(f).map(([k, v]) => `${k}:${v}`).join(',')}\n`, readings: [{ t, fields: Object.entries(f).map(([name, value]) => ({ name, value })) }], format: null, unclear: [], bad: 0, lost: 0, state: null }); }, 40);
}, [fields, port]);
const connected = (page) => page.waitForFunction(() => window.bench.send);
/** What is inside a panel's frame. */
const inside = (page, id) => page.frameLocator(`iframe[src*="/${id}/"]`);
async function openPanel(page, name) {
  await page.click('#tiles [aria-label=Modules]');
  await page.locator('#list button', { hasText: name }).first().click();
}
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
  check('a second program gets its own sketch, by its name or after the build fails', async (page) => {
    await bench(page);
    await page.locator('.note', { hasText: 'These 2 files are one program' }).waitFor();
    await shot(page, 'sketch-files');
    const add = async (name) => {
      await page.locator('#space .tab', { hasText: 'New file' }).click();
      await page.keyboard.type(name);
      await page.keyboard.press('Enter');
    };
    await add('blink.ino');
    await shot(page, 'own-program');
    await page.getByRole('button', { name: 'Its own sketch' }).click();
    await page.locator('#sketch', { hasText: 'blink' }).waitFor();
    assert.deepEqual((await calls(page, 'new_sketch')).map((c) => c.path), ['C:\\Sketches\\blink']);
    assert.equal(await page.locator('.note').count(), 0);
    await page.click('#run');
    await says(page, 'Uploaded and verified');
    assert.equal((await calls(page, 'upload')).at(-1).work.sketch, 'C:\\Sketches\\blink');

    await page.click('#sketch');
    await page.locator('#cmd').waitFor();
    await shot(page, 'sketches');
    await page.getByRole('option', { name: /^radar C:/ }).click();
    await page.locator('#sketch', { hasText: 'radar' }).waitFor();
    await add('sonar.ino');
    await page.getByRole('button', { name: 'Part of radar' }).click();
    await page.locator('#space .tab', { hasText: 'sonar.ino' }).waitFor();
    await page.locator('#ed .view-lines').click();
    await page.keyboard.type('void setup() {');
    await page.waitForFunction(() => window.bench.disk['sonar.ino']?.includes('setup'));
    await page.evaluate(() => { window.bench.broken = [{ error: true, message: "redefinition of 'void setup()'", file: 'C:\\Sketches\\radar\\sonar.ino', line: 1, column: 6 }]; });
    await page.click('#run');
    await says(page, 'radar.ino and sonar.ino each have their own setup()');
    await page.locator('#status button', { hasText: 'Make sonar its own sketch' }).click();
    await page.locator('#sketch', { hasText: 'sonar' }).waitFor();
    await page.locator('.view-line', { hasText: 'void setup' }).waitFor();
  }),
  check('a sketch moves to another folder, and a failed upload shows what happened', async (page) => {
    await bench(page);
    await page.evaluate(() => { window.bench.saveTo = 'D:\\Work\\sweeper'; });
    await page.click('#sketch');
    await page.getByRole('option', { name: /^Copy radar to another folder/ }).click();
    await says(page, 'You now work in D:\\Work\\sweeper.');
    await page.locator('#space .tab', { hasText: 'sweeper.ino' }).waitFor();
    await page.locator('.view-line', { hasText: 'void loop' }).click();
    await page.keyboard.type(' // here');
    await page.waitForFunction(() => window.bench.disk['sweeper.ino']?.includes('here'));
    assert.equal((await calls(page, 'save_file')).at(-1).folder, 'D:\\Work\\sweeper');
    // A downloaded file that lies in no folder of its name.
    await page.evaluate(() => { window.bench.openFrom = 'C:\\Downloads\\servo.ino'; });
    await page.click('#dock [aria-label="Open a sketch"]');
    await answer(page, 'Make it');
    await page.locator('#sketch', { hasText: 'servo' }).waitFor();
    await page.evaluate(() => { window.bench.uploadFails = { message: 'The board stopped answering during the upload.', fix: 'Press reset.', output: 'Try 1: reset' }; });
    await page.click('#run');
    await says(page, 'The board stopped answering during the upload. Press reset.');
    await page.locator('#status button', { hasText: 'Show details' }).click();
    await page.locator('pre', { hasText: 'Try 1: reset' }).waitFor();
  }),
  check('the line at fault is red, its number too, and marks move along with the text', async (page) => {
    const file = 'C:\\Sketches\\radar\\motor.h';
    // The first is how the Uno's compiler puts it: it names the line after the one without a semicolon.
    await bench(page, { broken: [{ error: true, message: "expected ';' before '}' token", file, line: 66, column: 1 }, { error: true, message: "'x' was not declared in this scope", file, line: 2, column: 3 }, { error: false, message: 'unused', file, line: 64, column: 3 }] });
    await page.click('#run');
    await says(page, 'Not uploaded. Line 65 of motor.h has an error. 1 more follows; F8 goes to the next.');
    await page.locator('.errpill', { hasText: 'A ; is missing at the end of this line' }).waitFor();
    const band = page.locator('.view-overlays .errband').first();
    await band.waitFor();
    const seen = await band.evaluate((e) => ({ colour: getComputedStyle(e).backgroundColor, wide: e.getBoundingClientRect().width / document.querySelector('#ed').clientWidth }));
    const [r, g, b, a] = seen.colour.match(/[\d.]+/g).map(Number);
    assert.ok(r > g * 1.5 && r > b * 1.5 && a > 0.2, `not red: ${seen.colour}`);
    assert.ok(seen.wide > 0.8, 'the whole line');
    assert.equal(await page.locator('.line-numbers.errline').innerText(), '65');
    assert.equal(await page.locator('.line-numbers.warnline').innerText(), '64');
    await page.locator('.tab', { hasText: 'motor.h' }).locator('.bad').waitFor();
    await page.waitForTimeout(500);
    await shot(page, 'red-line');
    // A new line above moves the mark down with its text.
    await page.locator('.view-line', { hasText: 'void loop' }).click();
    await page.keyboard.press('Home');
    await page.keyboard.press('ArrowUp');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => document.querySelector('.line-numbers.errline')?.innerText === '66');
    await page.locator('.view-line', { hasText: 'delay(30)' }).click();
    await page.keyboard.press('End');
    await page.keyboard.type(';');
    await page.locator('.errpill', { hasText: 'is missing' }).waitFor({ state: 'detached' });
    assert.equal(await page.locator('.errpill').count(), 1, 'the other error is still there');
  }),
  check('example modules: looked at, added with one click, opened, shared and removed', async (page) => {
    await page.click('#tiles [aria-label="Libraries and boards"]');
    await page.click('.tools >> text=Modules');
    assert.equal(await page.locator('article').count(), 8);
    await page.waitForTimeout(500);
    await shot(page, 'modules');
    await page.click('[aria-label="Look at Plant watering"]');
    await inside(page, 'maker').locator('button', { hasText: 'Water now' }).click();
    await page.locator('text=Would send “water”').waitFor();
    assert.equal((await calls(page, 'send')).length, 0);
    await page.waitForTimeout(2500);
    await shot(page, 'module-detail');
    assert.equal((await calls(page, 'save_module')).length, 0, 'looking adds nothing');
    await page.click('.words >> text=Add');
    await says(page, '“Plant watering” is added.');
    const [saved] = await calls(page, 'save_module');
    assert.deepEqual([saved.example, saved.fresh, saved.manifest.id, saved.manifest.permissions], [true, true, 'plant-watering', ['send']]);
    await page.click('text=All modules');
    const row = page.locator('.row', { hasText: 'Plant watering' });
    await row.locator('text=Share').click();
    assert.equal((await calls(page, 'share_module'))[0].id, 'plant-watering');
    await row.locator('text=Remove').click();
    await row.waitFor({ state: 'detached' });
    await page.fill('[aria-label=Search]', 'joystick');
    assert.equal(await page.locator('article').count(), 1);
    await page.locator('article .act button').click();
    await page.locator('article .act >> text=Open').click();
    await page.locator('section[aria-label=Joystick] iframe.ready').waitFor();
    await page.click('#tiles [aria-label="Libraries and boards"]');
    await page.fill('[aria-label=Search]', '');
    await page.click('[aria-label="Look at Knob"]');
    await page.click('text=Open its sketch');
    await page.locator('#space h2', { hasText: 'knob' }).waitFor();
  }),
  check('colours and fonts are one’s own, seen at once, kept, and undone', async (page) => {
    const style = (name) => page.evaluate((n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim(), name);
    const token = (word) => page.locator('.view-line span span', { hasText: word }).first().evaluate((e) => getComputedStyle(e).color);
    const paint = (name, hex) => page.locator('.colours label', { hasText: name }).locator('input').evaluate((e, v) => { e.value = v; e.dispatchEvent(new Event('input', { bubbles: true })); }, hex);
    await page.click('#tiles [aria-label=Settings]');
    await page.locator('.themes button', { hasText: 'Violet' }).click();
    await page.waitForTimeout(700);
    await shot(page, 'look-violet');
    await page.locator('.themes button', { hasText: 'Paper' }).click();
    await page.waitForTimeout(700);
    await shot(page, 'look-paper');
    await page.locator('.themes button', { hasText: 'Black' }).click();
    await paint('Keywords', '#ff0080');
    await paint('Types', '#00c0ff');
    await paint('Functions', '#40e060');
    await paint('Highlight', '#ffee00');
    await paint('Errors', '#ff00ff');
    await page.locator('label', { hasText: 'Space between lines' }).locator('select').selectOption('1.8');
    await page.locator('label', { hasText: 'Text size in the editor' }).locator('input').fill('18');
    await page.keyboard.press('Tab');
    await page.locator('label', { hasText: 'Wrap long lines' }).locator('input').check();
    await page.locator('label', { hasText: 'Overview of the file' }).locator('input').check();
    await paint('Comments', '#111111');
    await page.locator('text=Hard to read on this background: comments.').waitFor();
    // A font that is not there is refused.
    await page.locator('label', { hasText: 'Font of the code' }).locator('select').selectOption('…');
    await page.fill('[aria-label="Name of the font"]', 'No Such Font');
    await page.click('text=Use it');
    await page.locator('text=no font with that name').waitFor();
    await page.fill('[aria-label="Name of the font"]', 'DejaVu Sans Mono');
    await page.click('text=Use it');
    await page.waitForTimeout(400);
    await page.reload();
    await page.click('#space >> text=motor.h');
    await page.locator('.view-line', { hasText: 'Serial' }).waitFor();
    await page.waitForTimeout(500);
    assert.equal(await token('void'), 'rgb(0, 192, 255)');
    assert.equal(await token('begin'), 'rgb(64, 224, 96)');
    assert.equal(await style('--err'), 'rgb(255 0 255)');
    const lines = await page.locator('.view-lines').evaluate((e) => [getComputedStyle(e).fontFamily, getComputedStyle(e).fontSize]);
    assert.match(lines[0], /DejaVu Sans Mono/);
    assert.equal(lines[1], '18px');
    await shot(page, 'look-own');
    await page.click('.view-lines');
    await page.keyboard.press('Control+Minus');
    await page.waitForFunction(() => getComputedStyle(document.querySelector('.view-lines')).fontSize === '17px');
    await page.click('#tiles [aria-label=Settings]');
    await page.click('text=Undo all changes');
    assert.equal(await page.locator('text=Undo all changes').count(), 0);
    assert.equal(await style('--a'), '242 242 243');
  }),
  check('uninstalling asks first, and a copy from the zip says what to delete', async (page) => {
    await page.click('#tiles [aria-label=Settings]');
    await page.click('text="Uninstall" >> nth=-1');
    await answer(page, 'Keep it');
    assert.equal((await calls(page, 'uninstall')).length, 0);
    await page.click('text="Uninstall" >> nth=-1');
    await answer(page, 'Uninstall');
    await page.waitForFunction(() => window.bench.calls.some((c) => c[0] === 'uninstall'));
    await page.click('#tiles [aria-label=Settings]');
    await bench(page, { portable: true });
    await page.click('#tiles [aria-label=Settings]');
    await page.locator('code', { hasText: 'C:\\Data\\benchide' }).waitFor();
  }),
  check('board support is installed only after a yes, then Run goes on', async (page) => {
    await bench(page, { installed: false });
    await page.click('#run');
    await page.click('text=Install it');
    await page.keyboard.press('Enter'); // the refusal has the focus
    await page.locator('.ask').waitFor({ state: 'detached' });
    assert.equal((await calls(page, 'install')).length, 0);
    await page.click('text=Install it');
    await answer(page, 'Install');
    await says(page, 'of 40 MB');
    await says(page, 'Uploaded and verified in 1.4 s. Wrote only the 0.3 KB that changed. Reading COM3 at 57600 baud.');
  }),
  check('missing libraries are found, and installed only when chosen', async (page) => {
    const lost = (h, line) => ({ error: true, message: `${h}: No such file or directory`, file: 'C:\\Sketches\\radar\\radar.ino', line, column: 10 });
    await bench(page, { broken: [lost('DHT.h', 1), lost('odd.h', 2), lost('esp_now.h', 3)], headers: ['DHT.h', 'odd.h', 'esp_now.h'] });
    await page.click('#run');
    await says(page, 'Not uploaded. DHT.h, odd.h and esp_now.h were not found.');
    await page.locator('.errpill', { hasText: 'DHT.h was not found' }).waitFor();
    await page.getByRole('button', { name: 'Find the libraries' }).click();
    // A sure match is chosen already, one that only sounds alike is not.
    await page.locator('input[value="Best DHT.h"]:checked').waitFor();
    assert.equal(await page.locator('#page input:checked').count(), 1);
    await page.locator('#page', { hasText: 'This comes with support for ESP32, and you chose Arduino Uno' }).waitFor();
    assert.equal((await calls(page, 'change')).length, 0);
    await page.waitForTimeout(400);
    await shot(page, 'missing-libraries');
    await page.click('text=Other odd.h');
    await bench(page, { broken: false, headers: [] });
    await page.getByRole('button', { name: 'Install 2 libraries and run' }).click();
    await says(page, 'Uploaded and verified');
    assert.deepEqual((await calls(page, 'change')).map((c) => c.change), ['Best DHT.h', 'Other odd.h'].map((id) => ({ do: 'addLibrary', id, version: '2.0.0' })));
  }),
  check('a sketch can be scanned for missing libraries, and the red line leads to them too', async (page) => {
    await page.keyboard.press('Control+k');
    await page.keyboard.type('missing');
    await page.keyboard.press('Enter');
    await says(page, 'No library is missing');
    await bench(page, { broken: [{ error: true, message: 'DHT.h: No such file or directory', file: 'C:\\Sketches\\radar\\radar.ino', line: 1, column: 10 }], headers: ['DHT.h'] });
    await page.keyboard.press('Control+k');
    await page.keyboard.type('missing');
    await page.keyboard.press('Enter');
    await page.locator('h1', { hasText: 'Missing libraries' }).waitFor();
    await page.keyboard.press('Escape');
    await page.waitForTimeout(400);
    await shot(page, 'missing-line');
    const [text, button] = await page.locator('.errpill').evaluate((e) => [...e.children].map((c) => c.getBoundingClientRect().top));
    assert.equal(button, text, 'the button stands beside the message');
    await page.locator('.errpill button').click();
    await page.getByRole('button', { name: 'Install Best DHT.h and check again' }).waitFor();
    await page.getByRole('button', { name: 'Search all libraries' }).click();
    assert.equal(await page.locator('#page .search').inputValue(), 'DHT');
  }),
  check('licences of all parts can be read', async (page) => {
    await page.keyboard.press('Control+,');
    await page.locator('section', { hasText: 'Licences' }).getByRole('button', { name: 'Show' }).click();
    await page.locator('summary', { hasText: 'espflash' }).click();
    await page.locator('details[open] pre').first().waitFor();
    await shot(page, 'licences');
  }),
  check('a board with a shared USB chip is asked about, not guessed', async (page) => {
    await page.click('#addr');
    await page.locator('#list button', { hasText: 'USB Serial' }).click();
    await page.locator('#list button', { hasText: /^ESP32$/ }).click();
    await page.locator('#addr', { hasText: 'ESP32' }).waitFor();
    assert.deepEqual(await calls(page, 'pick_board'), [{ port: 'COM5', fqbn: 'esp32:esp32:esp32' }]);
  }),
  check('a board can be chosen before it is plugged in, and is used once it is', async (page) => {
    await page.evaluate(() => { bench.ports = []; });
    await page.locator('#addr', { hasText: 'COM3' }).waitFor();
    await page.click('#addr');
    await page.locator('#list button', { hasText: 'My board is plugged in' }).click();
    await page.locator('.ask', { hasText: 'CH340' }).waitFor();
    await answer(page, 'Close');
    await page.click('#addr');
    await page.locator('#list button', { hasText: 'ESP32C6' }).waitFor();
    await shot(page, 'boards');
    await page.locator('#list button', { hasText: 'Arduino Uno' }).filter({ hasText: 'Not connected' }).click();
    await page.locator('#addr', { hasText: 'Not connected' }).waitFor();
    await page.click('#run');
    await says(page, 'Compiled for Arduino Uno');
    assert.equal((await calls(page, 'upload')).length, 0);
    assert.equal((await calls(page, 'compile')).filter((c) => !c.background).at(-1).work.port, '');
    await page.evaluate(() => { bench.ports = [{ port: 'COM9', fqbn: 'arduino:avr:uno', name: 'Arduino Uno', simulated: false }]; });
    await page.locator('#addr', { hasText: 'COM9' }).waitFor();
    await page.click('#run');
    await says(page, 'Uploaded and verified');
  }),
  check('every installed board has a map of its pins', async (page) => {
    const code = 'const int relay = 26;\nvoid setup() { pinMode(relay, OUTPUT); pinMode(LED_BUILTIN, OUTPUT); pinMode(12, INPUT); pinMode(SDA, INPUT); }\nvoid loop() {\n}\n';
    await bench(page, { disk: { 'radar.ino': code } });
    await page.evaluate(() => { bench.ports = []; window.dispatchEvent(new Event('focus')); });
    const use = async (name, title) => {
      await page.click('#addr');
      await page.locator('#list button', { hasText: name }).filter({ hasText: 'Not connected' }).first().click();
      await page.locator('.board', { hasText: title }).waitFor();
    };
    await page.click('#tiles [aria-label=Pins]');
    await use('ESP32', 'ESP32-DevKitC V4');
    await page.locator('.pin.used', { hasText: 'relay' }).click();
    await page.locator('.chosen', { hasText: 'Your sketch: relay' }).waitFor();
    await page.locator('.pin.avoid', { hasText: 'CLK' }).waitFor();
    await shot(page, 'pins-esp32');
    for (const [name, title] of [['Mega', 'Mega 2560'], ['Pico', 'Pico'], ['NodeMCU', 'NodeMCU 1.0'], ['Teensy', 'Teensy 4.1'], ['Nucleo', 'Nucleo-64'], ['Nano', 'Nano']]) {
      await use(name, title);
      await page.locator('.pin.used').first().waitFor();
      await shot(page, `pins-${name.toLowerCase()}`);
    }
    // A board whose support is not installed offers it, and then shows the map.
    await page.click('#addr');
    await page.locator('#list button', { hasText: 'Unheard' }).click();
    await page.locator('.get', { hasText: 'comes with its board support' }).waitFor();
    await page.evaluate(() => { bench.maps['a:b:unheard'] = bench.maps['arduino:avr:nano']; });
    await page.click('.get button');
    await answer(page, 'Install');
    await page.locator('.board', { hasText: 'Unheard' }).waitFor();
  }),
  check('named values offer a plot; the choice is remembered', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await page.waitForFunction(() => window.bench.send);
    await page.evaluate(() => {
      let t = 0;
      setInterval(() => window.bench.batch({ text: `temp:${20 + Math.sin(t / 900)}\n`, readings: [{ t: (t += 50), fields: [{ name: 'temp', value: 20 + Math.sin(t / 900) }] }], format: t === 50 ? ['labels', 'plot'] : null }), 50);
    });
    await page.click('.offer >> text=Open Plot');
    await page.locator('.legend', { hasText: 'temp' }).waitFor();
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
    assert.deepEqual(await calls(page, 'send'), [{ port: 'COM3', text: 'go\n' }]);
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
  check('every built-in panel draws, and a mapping by hand reaches it', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await connected(page);
    await stream(page, '({ lat: 52.5 + t / 1e6, lon: 13.4 + t / 1e6, roll: 20 * Math.sin(t / 900), pitch: 10 * Math.cos(t / 700), yaw: t / 50 % 360, ...Object.fromEntries(Array.from({ length: 16 }, (_, i) => ["c" + i, 20 + 5 * Math.sin(t / 500 + i)])) })');
    await page.waitForTimeout(1500);
    for (const [name, id, shows] of [['Gauges', 'gauges', /roll/], ['Table', 'table', /pitch/], ['3D', 'orientation', null], ['Heatmap', 'heatmap', null], ['LED matrix', 'matrix', null], ['Controls', 'controls', /Speed/]]) {
      await openPanel(page, name);
      await page.locator(`iframe.ready[src*="/${id}/"]`).waitFor();
      if (shows) await inside(page, id).locator('body', { hasText: shows }).waitFor();
      await page.waitForTimeout(700);
      await shot(page, `panel-${id}`);
      assert.equal(await page.locator('button.trouble').count(), 0, `${id}: ${await page.locator('button.trouble').allInnerTexts()}`);
      await page.click(`section:has(iframe[src*="/${id}/"]) .close`);
    }
    await openPanel(page, 'Radar example');
    await page.locator('.trouble', { hasText: 'Which value is angle and distance?' }).waitFor();
    await page.click('section:has(iframe) [aria-label="Values and settings"]');
    await page.locator('.fields label', { hasText: 'Angle' }).locator('select').selectOption('yaw');
    await page.locator('.fields label', { hasText: 'Distance' }).locator('select').selectOption('c1');
    await inside(page, 'radar-example').locator('text=/\\d cm/').waitFor();
    const saved = (await calls(page, 'remember')).at(-1).ui.spaces[0];
    assert.deepEqual(saved.fields['ext:radar-example'], { angle: 'yaw', distance: 'c1' });
  }),
  check('data with known names offers its panel; a map is loaded only after a yes', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await connected(page);
    await stream(page, '({ lat: 52.5 + t / 1e6, lon: 13.4 })');
    await batch(page, { format: ['labels', 'plot'] });
    await page.click('.offer >> text=Open GPS map');
    await page.locator('.ask', { hasText: 'openstreetmap.org' }).waitFor();
    assert.equal((await calls(page, 'tile')).length, 0);
    await answer(page, 'Allow');
    await page.waitForFunction(() => window.bench.calls.some((c) => c[0] === 'tile'));
    await page.waitForTimeout(300);
    assert.equal(await page.locator('.ask').count(), 0);
  }),
  check('a module is made without code, drawn, changed and kept', async (page) => {
    const chars = [];
    page.on('dialog', () => chars.push('dialog'));
    await page.click('#tiles [aria-label=Modules]');
    await page.locator('#list button', { hasText: 'Create a new module' }).click();
    await page.locator('.kinds').waitFor();
    assert.ok(await page.locator('.name .key').isDisabled(), 'nothing to save yet');
    await page.click('.chips >> text=Radar');
    await inside(page, 'maker').locator('[role=status]', { hasText: 'Something is close' }).waitFor();
    await page.waitForTimeout(2600);
    await shot(page, 'creator');
    // A sending piece is tried out in the preview without sending anything.
    await page.locator('.kinds button', { hasText: 'Button' }).click();
    await page.locator('.set label', { hasText: 'Label' }).locator('input').fill('<img src=x onerror=alert(1)>');
    await page.locator('.set label', { hasText: 'Sends' }).locator('input').fill('beep');
    await inside(page, 'maker').locator('button', { hasText: 'onerror' }).click();
    await page.locator('.see', { hasText: 'Would send “beep”' }).waitFor();
    assert.equal((await calls(page, 'send_serial')).length, 0);
    await page.click('text=Save module');
    await page.locator('section[aria-label=Radar] iframe.ready').waitFor();
    const [saved] = await calls(page, 'save_module');
    assert.equal(saved.manifest.id, 'radar-2', 'the built-in radar keeps its name');
    assert.deepEqual([saved.fresh, saved.manifest.permissions], [true, ['send']]);
    await page.click('#tiles [aria-label=Serial]');
    await connected(page);
    await stream(page, '({ angle: 90 + 80 * Math.sin(t / 900), distance: 15 })');
    await inside(page, 'radar-2').locator('b', { hasText: '15 cm' }).waitFor();
    // The finished module has to ask before it sends. The views are still sliding, which a click into a frame misses.
    await page.waitForTimeout(900);
    await inside(page, 'radar-2').locator('button', { hasText: 'onerror' }).click();
    await page.locator('.ask', { hasText: 'send to your board' }).waitFor();
    await page.locator('.ask button').last().click();
    await page.click('#tiles [aria-label="Libraries and boards"]');
    await page.click('.tools >> text=Modules');
    await page.locator('.row', { hasText: 'Made with the module creator' }).locator('text=Change').click();
    await page.evaluate(() => { bench.byHand = true; });
    await page.fill('[aria-label="Name of the module"]', 'Sonar view');
    await page.click('text=Save changes');
    await answer(page, 'Replace it');
    await page.locator('section[aria-label="Sonar view"]').waitFor();
    assert.equal((await calls(page, 'save_module')).at(-1).manifest.version, '1.0.1');
    assert.deepEqual(chars, []);
  }),
  check('Claude Desktop is connected with one click, and disconnected again', async (page) => {
    await page.click('#tiles [aria-label=Settings]');
    const line = page.locator('.line', { hasText: 'Claude Desktop' });
    assert.equal((await calls(page, 'connect_claude')).length, 0, 'never by itself');
    await line.locator('text=Connect').click();
    await line.locator('text=Connected').waitFor();
    await says(page, 'start it again');
    await page.waitForFunction(() => window.bench.calls.some((c) => c[0] === 'open_assistant'));
    await line.scrollIntoViewIfNeeded();
    await shot(page, 'claude');
    await line.locator('text=Disconnect').click();
    await line.locator('button', { hasText: /^Connect$/ }).waitFor();
  }),
  check('a panel cannot reach the app, the network or the page around it', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await openPanel(page, 'escape');
    const out = JSON.parse(await inside(page, 'escape').locator('#out').innerText());
    assert.deepEqual(out, { tauri: 'refused', ipc: 'refused', net: 'refused', image: 'refused', parent: 'refused', storage: 'refused', window: 'refused', leave: out.leave, eval: 'refused' });
    assert.ok(page.url().includes(PORT));
    // Sending needs a yes, once, and is limited.
    await page.waitForTimeout(900); // a click into a frame misses while the view slides in
    await inside(page, 'escape').locator('#send').click();
    await answer(page, 'Refuse');
    await page.waitForTimeout(200);
    assert.equal((await calls(page, 'send')).length, 0);
    await page.click('section:has(iframe) .close');
    await openPanel(page, 'escape');
    await page.waitForTimeout(900); // a click into a frame misses while the view slides in
    await inside(page, 'escape').locator('#send').click();
    await answer(page, 'Allow');
    await page.waitForFunction(() => window.bench.calls.some((c) => c[0] === 'send'));
    await page.waitForTimeout(300);
    const sent = await calls(page, 'send');
    assert.equal(sent.length, 25);
    assert.equal(sent[0].port, 'COM3');
    assert.equal(await page.evaluate(() => window.bench.calls.filter((c) => c[0] === 'allow_panel').length), 1);
  }),
  check('an endless loop in a panel is stopped and the window goes on', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await openPanel(page, 'loop');
    await page.locator('iframe.ready').waitFor();
    await page.waitForTimeout(800);
    const answered = Date.now();
    await page.evaluate(() => 1);
    assert.ok(Date.now() - answered < 500, 'the window hangs with the panel');
    await page.locator('.note', { hasText: 'stopped answering' }).waitFor({ timeout: 9000 });
  }),
  check('several views share the window, keep their sizes and come back', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await connected(page);
    await stream(page, '({ angle: 15 + Math.abs((t / 40) % 300 - 150), distance: 20 + 10 * Math.sin(t / 800) })');
    await page.click('#tiles [aria-label=Radar]');
    await page.click('#tiles [aria-label=Plot]');
    const order = () => page.locator('.stack section').evaluateAll((e) => e.map((x) => x.getAttribute('aria-label')));
    assert.deepEqual(await order(), ['Radar', 'Plot', 'Serial']);
    // The views slide in first.
    await page.waitForFunction(() => { const x = document.querySelector('.grip').getBoundingClientRect().x; const still = x === window.was; window.was = x; return still; }, null, { polling: 120 });
    const grip = await page.locator('.grip').first().boundingBox();
    const tall = () => page.locator('section[aria-label=Radar]').evaluate((e) => e.clientHeight);
    const before = await tall();
    await page.mouse.move(grip.x + 100, grip.y + 4);
    await page.mouse.down();
    await page.mouse.move(grip.x + 100, grip.y + 94, { steps: 4 });
    await page.mouse.up();
    assert.ok(Math.abs((await tall()) - before - 90) < 4);
    await page.waitForTimeout(2500);
    await shot(page, 'three-views');
    const after = await tall();
    await page.reload();
    await page.locator('section[aria-label=Radar]').waitFor();
    assert.deepEqual(await order(), ['Radar', 'Plot', 'Serial']);
    assert.ok(Math.abs((await tall()) - after) < 2);
  }),
  check('a list of more boards is added with one click', async (page) => {
    await bench(page, { boards: [] });
    await page.click('#tiles [aria-label="Libraries and boards"]');
    await page.click('.tools >> text=Boards');
    await page.locator('.row', { hasText: 'Raspberry Pi Pico' }).waitFor();
    await shot(page, 'more-boards');
    await page.locator('.row', { hasText: 'Teensy' }).locator('button').click();
    await says(page, 'The list was added');
    assert.match((await calls(page, 'add_list'))[0].url, /pjrc\.com/);
    assert.equal(await page.inputValue('[aria-label=Search]'), 'teensy');
    await page.fill('[aria-label=Search]', '');
    assert.equal(await page.locator('.row', { hasText: 'PJRC' }).count(), 0);
    await page.locator('.row', { hasText: 'ESP32 boards' }).locator('button', { hasText: 'Install' }).click();
    await says(page, 'Pins shows a map of each');
  }),
  check('another board is read beside the first', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await connected(page);
    await page.keyboard.press('Control+k');
    await page.keyboard.type('serial of com5');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => window.bench.sends?.COM5);
    await page.evaluate(() => { const o = { readings: [], format: null, unclear: [], bad: 0, lost: 0, state: null }; window.bench.sends.COM5({ ...o, text: 'five\n' }); window.bench.sends.COM3({ ...o, text: 'three\n' }); });
    await page.locator('section[aria-label="Serial, COM5"] pre', { hasText: 'five' }).waitFor();
    assert.equal((await page.locator('section[aria-label=Serial] pre').innerText()).trim(), 'three');
    await page.click('section[aria-label="Serial, COM5"] .close');
    await page.waitForFunction(() => window.bench.calls.some((c) => c[0] === 'disconnect'));
    assert.deepEqual(await calls(page, 'disconnect'), [{ port: 'COM5' }]);
  }),
  check('a view in its own window gets the data, and its text goes through the main window', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await connected(page);
    await batch(page, { text: 'before\n' });
    await page.click('section[aria-label=Serial] .out');
    await page.waitForFunction(() => window.bench.popped);
    const query = await page.evaluate(() => window.bench.popped);
    const other = await page.context().newPage();
    await other.addInitScript(fake, [panels, maps]);
    await other.goto(`http://localhost:${PORT}/?${query}`);
    await other.locator('pre', { hasText: 'before' }).waitFor();
    await batch(page, { text: 'after\n' });
    await other.locator('pre', { hasText: 'after' }).waitFor();
    await other.fill('form input', 'hi');
    await other.press('form input', 'Enter');
    await page.waitForFunction(() => window.bench.calls.some((c) => c[0] === 'send'));
    assert.deepEqual(await calls(page, 'send'), [{ port: 'COM3', text: 'hi\n' }]);
    assert.equal((await calls(other, 'connect')).length, 0);
    assert.equal((await calls(page, 'disconnect')).length, 0);
    await other.close({ runBeforeUnload: false });
  }),
  check('Serial can be searched, filtered, paused and given times; the speed can be set by hand', async (page) => {
    await page.click('#tiles [aria-label=Serial]');
    await connected(page);
    await batch(page, { text: 'alpha 1\nbeta 2\nalpha 3\n~pins 13=1 \n' });
    const text = () => page.locator('section pre').innerText();
    await page.locator('section pre', { hasText: 'alpha 3' }).waitFor();
    assert.doesNotMatch(await text(), /~pins/);
    await page.fill('.find', 'ALPHA');
    await page.locator('.hits', { hasText: '2' }).waitFor();
    assert.equal((await text()).trim(), 'alpha 1\nalpha 3');
    await page.click('text=Filter');
    await page.waitForFunction(() => document.querySelector('section pre').textContent.includes('beta'));
    await page.fill('.find', '');
    await page.click('text=Pause');
    await batch(page, { text: 'gamma\n' });
    await page.waitForTimeout(200);
    assert.doesNotMatch(await text(), /gamma/);
    await page.click('text=Latest');
    await page.click('[aria-label="More for Serial"]');
    await page.click('text=Show times');
    await page.waitForFunction(() => /^\d\d:\d\d:\d\d\.\d{3} {2}alpha 1/.test(document.querySelector('section pre').textContent) && document.querySelector('section pre').textContent.includes('gamma'));
    await shot(page, 'serial');
    await page.click('[aria-label="More for Serial"]');
    await page.click('text=Save as a file');
    await page.waitForFunction(() => window.bench.saved?.includes('beta 2'));
    await page.locator('[aria-label=Speed]').selectOption('9600');
    await page.waitForFunction(() => window.bench.calls.filter((c) => c[0] === 'connect').length === 2);
    assert.equal((await calls(page, 'connect')).at(-1).speed, 9600);
  }),
  check('a crash is explained and leads to its line', async (page) => {
    await bench(page, { crash: { reason: 'StoreProhibited', meaning: 'The program wrote to memory it does not own.', frames: [{ address: 1, function: 'move()', file: 'C:\\Sketches\\radar\\motor.h', line: 65 }], same_program: false, partial: false } });
    await page.click('#tiles [aria-label=Serial]');
    await connected(page);
    await batch(page, { text: "Guru Meditation Error: Core  1 panic'ed\n\nBacktrace: 0x400d1234:0x3ffb0000\n" });
    await page.locator('.crash', { hasText: 'memory it does not own' }).waitFor();
    await shot(page, 'crash');
    await page.locator('.crash button', { hasText: 'motor.h:65' }).click();
    await page.locator('.tab.on', { hasText: 'motor.h' }).waitFor();
  }),
  check('board menus and the programmer are kept and used', async (page) => {
    await page.keyboard.press('Control+,');
    await page.locator('label', { hasText: 'Processor' }).locator('select').selectOption('b');
    await page.locator('label', { hasText: 'Programmer' }).locator('select').selectOption('usbasp');
    await page.locator('label', { hasText: 'Warnings' }).locator('select').selectOption('all');
    assert.deepEqual(await calls(page, 'set_warnings'), [{ level: 'all' }]);
    await shot(page, 'settings');
    await page.click('text=Light');
    await page.waitForTimeout(300);
    await shot(page, 'settings-light');
    await page.keyboard.press('Escape');
    await page.click('#run');
    await says(page, 'Uploaded and verified');
    await shot(page, 'light');
    assert.equal((await calls(page, 'compile'))[0].work.fqbn, 'arduino:avr:uno:cpu=b');
    // The bootloader is burned only after a yes that says what happens.
    await page.keyboard.press('Control+k');
    await page.keyboard.type('bootloader');
    await page.keyboard.press('Enter');
    await page.locator('.ask', { hasText: 'erases the whole chip, sets its fuses' }).waitFor();
    await page.keyboard.press('Enter');
    await page.locator('.ask').waitFor({ state: 'detached' });
    assert.equal((await calls(page, 'burn_bootloader')).length, 0);
  }),
  check('a library shows what it brings before it is installed', async (page) => {
    await page.click('#tiles [aria-label="Libraries and boards"]');
    await page.locator('.row', { hasText: 'Servo' }).waitFor();
    await shot(page, 'packages');
    assert.equal(await page.locator('.row b b').count(), 0);
    await page.fill('.search', 'radar');
    await page.locator('.row', { hasText: 'RadarKit' }).locator('text=Install').click();
    await page.locator('.ask', { hasText: 'does not list Arduino Uno' }).locator('text=Servo 1.3.0, replaces 1.2.2').waitFor();
    await answer(page, 'Install');
    await says(page, 'It brings a module.');
    assert.equal((await calls(page, 'add_panel')).length, 0);
    await page.fill('.search', 'https://github.com/someone/lib.git');
    await page.locator('.row', { hasText: 'A library in a Git repository' }).locator('button').click();
    await answer(page, 'Install');
    await page.waitForFunction(() => window.bench.calls.some((c) => c[0] === 'change' && c[1].change.do === 'addFrom'));
    await page.click('.tools >> text=Examples');
    await page.click('text=Sweep');
    await page.locator('.view-line', { hasText: 'sweep' }).waitFor();
  }),
  check('a project can be pinned, and an old one offers its versions', async (page) => {
    await page.click('#tiles [aria-label="Libraries and boards"]');
    await page.click('text=Pin versions');
    await says(page, 'Pinned arduino:avr 1.8.8, Servo 1.3.0');
    await page.click('#run');
    await says(page, 'Uploaded and verified');
    assert.equal((await calls(page, 'compile')).at(-1).work.profile, 'pinned');
  }),
  check('an assistant gets errors and data, but needs a yes to upload', async (page) => {
    await page.keyboard.press('Control+,');
    await page.locator('label', { hasText: 'Let an assistant' }).locator('input').check();
    await page.waitForFunction(() => window.bench.call);
    await page.locator('code', { hasText: 'claude mcp add --scope user benchide' }).waitFor();
    const ask = (id, tool, args = {}) => page.evaluate(([id, tool, args]) => window.bench.call({ id, tool, arguments: args }), [id, tool, args]);
    const said = async (id) => { await page.waitForFunction((i) => window.bench.answers?.[i], id); return page.evaluate((i) => window.bench.answers[i], id); };
    await ask(1, 'read_project');
    assert.match((await said(1)).text, /motor\.h/);
    await bench(page, { broken: true });
    await ask(2, 'compile');
    assert.match((await said(2)).text, /motor\.h:65:12: error: expected ';'/);
    await bench(page, { broken: false });
    await ask(3, 'upload');
    await page.locator('.ask', { hasText: 'Upload “radar” to Arduino Uno?' }).waitFor();
    await shot(page, 'approval');
    assert.equal((await calls(page, 'upload')).length, 0);
    await answer(page, 'Refuse');
    assert.deepEqual(await said(3), { id: 3, ok: false, text: 'The user refused.' });
    await ask(4, 'upload');
    await answer(page, 'Allow until');
    assert.equal((await said(4)).ok, true);
    await ask(5, 'upload');
    assert.equal((await said(5)).ok, true);
    await ask(6, 'send_serial', { text: 'x\n' });
    await answer(page, 'Allow once');
    assert.equal((await said(6)).ok, true);
    await batch(page, { text: Array.from({ length: 900 }, (_, i) => `line ${i}\n`).join('') });
    await ask(7, 'read_serial', { lines: 100000 });
    assert.equal((await said(7)).text.split('\n').length, 500);
  }),
  check('pins show conflicts and live levels; memory shows where it goes', async (page) => {
    await bench(page, { disk: { 'radar.ino': '#define LED 13\n#define RELAY 13\nvoid setup() { pinMode(LED, OUTPUT); pinMode(RELAY, OUTPUT); analogWrite(4, 9); }\nvoid loop() {\n}\n' } });
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
    await page.click('#tiles [aria-label=Pins]');
    await page.locator('dd', { hasText: 'LED and RELAY share this pin' }).waitFor();
    await page.locator('dd', { hasText: 'analogWrite only switches' }).waitFor();
    await page.click('text=Live levels');
    await answer(page, 'Add the helper');
    await page.waitForFunction(() => window.bench.disk['radar.ino'].includes('benchPins();') && window.bench.disk['bench_pins.h'].includes('{4, 13}'));
    await page.click('#tiles [aria-label=Serial]');
    await connected(page);
    await batch(page, { text: '~pins 4=0 13=1 \n' });
    await page.locator('dl div', { hasText: 'LED' }).locator('b', { hasText: 'High' }).waitFor();
    await shot(page, 'pins');
    await page.click('#tiles [aria-label=Memory]');
    await page.locator('li', { hasText: 'Arduino core' }).waitFor();
    await shot(page, 'memory');
  }),
]);

// Alone, so that the other pages do not disturb the measurement.
await check('typing and three live views stay at 60 frames per second', async (page) => {
  await page.evaluate(() => { window.bench.ports = [{ port: 'COM3', fqbn: 'arduino:avr:uno', name: 'Arduino Uno', simulated: false }]; });
  await page.click('#run');
  await page.waitForFunction(() => window.bench.send && !document.querySelector('#run').disabled);
  await page.evaluate(() => {
    let i = 0;
    setInterval(() => window.bench.batch({ text: 'x', format: i ? null : ['radar', 'radar'], readings: [{ t: i * 30, fields: [{ name: 'angle', value: 15 + Math.abs((i % 300) - 150) }, { name: 'distance', value: 20 + (i++ % 40) }] }] }), 30);
  });
  await page.click('.offer >> text=Open Radar');
  await page.click('#tiles [aria-label=Plot]');
  assert.equal(await page.locator('.stack section').count(), 3);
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
