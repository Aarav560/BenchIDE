/* Shared simulation for the three Milestone 0 mockups. Throwaway code: nothing here ships.
   A page supplies layout, CSS and a theme with draw(); this file supplies the behaviour. */
'use strict';
const $ = s => document.querySelector(s);
const clamp = (v, a, b) => Math.max(a, Math.min(b, v));

const SKETCH = `#include <Servo.h>

const int trigPin = 10;
const int echoPin = 11;

long duration;
int distance;
Servo myServo;

void setup() {
  pinMode(trigPin, OUTPUT);
  pinMode(echoPin, INPUT);
  Serial.begin(9600);
  myServo.attach(12);
}

void loop() {
  for (int i = 15; i <= 165; i++) {
    myServo.write(i);
    delay(30);
    distance = calculateDistance();
    Serial.print(i);
    Serial.print(",");
    Serial.print(distance);
    Serial.print(".");
  }
  for (int i = 165; i > 15; i--) {
    myServo.write(i);
    delay(30);
    distance = calculateDistance();
    Serial.print(i);
    Serial.print(",");
    Serial.print(distance);
    Serial.print(".");
  }
}

int calculateDistance() {
  digitalWrite(trigPin, LOW);
  delayMicroseconds(2);
  digitalWrite(trigPin, HIGH);
  delayMicroseconds(10);
  digitalWrite(trigPin, LOW);
  duration = pulseIn(echoPin, HIGH);
  distance = duration * 0.034 / 2;
  return distance;
}
`;

const App = {
  theme: null, live: false, busy: false, hold: null, rewind: null, range: 40,
  reduced: matchMedia('(prefers-reduced-motion: reduce)').matches,
  readings: [], events: [], phase: null, progress: 0, bad: 0, built: false, error: null,
};

/* ---------- interruptible spring: retarget it at any moment and it keeps its velocity */
const cssVar = name => v => document.documentElement.style.setProperty(name, v);
class Spring {
  constructor(x, apply, k = 210, c = 24) {
    Object.assign(this, { x, v: 0, target: x, apply, k, c, on: false });
    apply(x);
  }
  to(target) {
    this.target = target;
    if (App.reduced) { this.x = target; this.v = 0; this.apply(target); return; }
    if (this.on) return;
    this.on = true;
    let last = performance.now();
    const step = now => {
      let dt = clamp((now - last) / 1000, 0, .05);
      last = now;
      while (dt > 1e-6) {
        const h = Math.min(dt, 1 / 240);
        this.v += (-this.k * (this.x - this.target) - this.c * this.v) * h;
        this.x += this.v * h;
        dt -= h;
      }
      const near = 1 + Math.abs(this.target);
      if (Math.abs(this.x - this.target) < .0005 * near && Math.abs(this.v) < .01 * near) {
        this.x = this.target; this.v = 0; this.on = false;
      }
      this.apply(this.x);
      if (this.on) requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }
}

/* ---------- editor: a real textarea over coloured text, so typing is native */
const LH = 21;
const esc = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');
const TOKEN = /(\/\/.*)|("[^"]*")|(#\w+|<\w+\.h>)|\b(const|int|long|void|for|return|if|else|float)\b|\b(OUTPUT|INPUT|HIGH|LOW|\d+(?:\.\d+)?)\b|\b(\w+)(?=\()/g;
const NAMES = ['', 'c', 's', 'p', 'k', 'n', 'f'];
function paint(line) {
  let out = '', at = 0;
  for (const m of line.matchAll(TOKEN)) {
    const group = m.slice(1).findIndex(Boolean) + 1;
    out += esc(line.slice(at, m.index)) + `<i class=${NAMES[group]}>${esc(m[0])}</i>`;
    at = m.index + m[0].length;
  }
  return out + esc(line.slice(at));
}
function renderCode() {
  const lines = $('#src').value.split('\n');
  $('#code').innerHTML = lines.map(paint).join('\n') + '\n';
  $('#gut').innerHTML = lines.map((_, i) => `<b>${i + 1}</b>`).join('');
  $('#sheet').style.height = lines.length * LH + 40 + 'px';
  App.theme.onLayout?.();
}
const lineOf = text => $('#src').value.split('\n').findIndex(l => l.includes(text));
function findError() {
  const lines = $('#src').value.split('\n');
  const starts = /^\s*(Serial|delay|delayMicroseconds|digitalWrite|pinMode|const|long|int \w+$|int \w+ =|myServo|Servo|return|distance|duration)\b/;
  const i = lines.findIndex(l => starts.test(l) && !/[;{},]\s*(\/\/.*)?$/.test(l));
  return i < 0 ? null : { line: i + 1, col: lines[i].length, text: "Expected ';' at the end of this line" };
}
function showError(e) {
  App.error = e;
  const el = $('#err');
  el.classList.toggle('in', !!e);
  $('#errband').hidden = !e;
  if (!e) { el.textContent = ''; return; }
  el.textContent = e.text;
  el.style.top = $('#errband').style.top = (e.line - 1) * LH + 'px';
  el.style.left = `calc(${e.col + 3}ch + var(--gut))`;
  $('#ed').scrollTo({ top: Math.max(0, e.line * LH - 180), behavior: App.reduced ? 'auto' : 'smooth' });
}

/* ---------- Run: button, then progress, then panel */
const PHASES = [['Compiling', 1300], ['Connecting', 350], ['Comparing', 450], ['Writing', 950], ['Verifying', 400]];
const SAYS = {
  Connecting: 'Borrowing COM3 from the serial view',
  Comparing: 'Working out which pages changed',
  Writing: 'Writing the 28 pages that changed',
  Verifying: 'Reading back all 41 pages',
};
const wait = ms => new Promise(r => setTimeout(r, ms));
const status = t => { $('#status').textContent = t; };
const mark = name => App.events.push({ name, t: performance.now() });
function setRun(label, p, state) {
  const b = $('#run');
  b.dataset.state = state;
  b.style.setProperty('--p', p);
  $('#runlabel').textContent = label;
  App.progress = p;
}
function settle() {
  App.busy = false; App.phase = null;
  cssVar('--grow')(0);
  setRun('Run', 0, 'idle');
}
async function run(mode = 'run') {
  if (App.busy) return;
  App.busy = true;
  App.rewind = null;
  closeMenu();
  const phases = PHASES.map(p => [...p]).slice(0, mode === 'verify' ? 1 : 5);
  const reused = App.built;
  if (reused) phases[0][1] = 160;
  const total = phases.reduce((s, p) => s + p[1], 0);
  let done = 0;
  status(reused ? 'Code unchanged, using the background build' : 'Compiling for Arduino Uno');
  cssVar('--grow')(1);
  for (const [name, ms] of phases) {
    App.phase = name;
    mark(name);
    if (SAYS[name]) status(SAYS[name]);
    if (name === 'Connecting') App.live = false;   // the port is only taken once there is something to upload
    const began = performance.now();
    for (let f = 0; f < 1;) {
      f = clamp((performance.now() - began) / ms, 0, 1);
      setRun(name, (done + ms * f) / total, 'busy');
      const e = name === 'Compiling' && f > .55 && !reused && findError();
      if (e) {
        showError(e); mark('Failed'); settle();
        status(`Not uploaded. Line ${e.line} has an error.`);
        return;
      }
      await wait(16);
    }
    done += ms;
  }
  App.built = true;
  mark('Done');
  if (mode === 'verify') { settle(); status('Compiled: 5,214 bytes, 16% of flash'); return; }
  App.live = true;
  status('Uploaded and verified. Reading COM3 at 9600 baud.');
  if (mode === 'run') await morph();
  settle();
}

/* The filled button itself travels to the panel's place and becomes it. */
async function morph() {
  if (App.openSpring.target === 1 || App.reduced) { App.openSpring.to(1); return; }
  const root = document.documentElement, ghost = $('#ghost');
  const from = $('#run').getBoundingClientRect();
  cssVar('--open')(1);
  const to = $('#panel').getBoundingClientRect();
  cssVar('--open')(App.openSpring.x);
  root.classList.add('morphing');
  ghost.hidden = false;
  ghost.style.opacity = 1;
  setRun('Run', 0, 'idle');
  cssVar('--grow')(0);
  App.openSpring.to(1);
  await new Promise(ok => {
    let landed = false;
    const place = x => {
      for (const k of ['left', 'top', 'width', 'height']) ghost.style[k] = Math.max(0, from[k] + (to[k] - from[k]) * x) + 'px';
      if (x > .92 && !landed) { landed = true; ghost.style.opacity = 0; root.classList.remove('morphing'); setTimeout(ok, 280); }
    };
    new Spring(0, place, 120, 20).to(1);
  });
  ghost.hidden = true;
}

/* ---------- the simulated board, sending "angle,distance." with no newline */
function room(a, t) {
  const things = [[42, 9, 24], [88 + 14 * Math.sin(t / 7000), 6, 15 + 4 * Math.sin(t / 3100)], [128, 12, 32]];
  for (const [centre, half, d] of things) if (Math.abs(a - centre) < half) return Math.round(d + Math.abs(a - centre) * .18);
  return 62 + Math.round(18 * Math.abs(Math.sin(a * 1.7)));
}
const STEP = 32;
let angle = 15, dir = 1, raw = '', partial = '', nextAt = 0;
function board(now) {
  if (!App.live) { nextAt = now + 250; return; }
  if (now - nextAt > 400) nextAt = now;
  while (nextAt <= now) {
    let msg = `${angle},${room(angle, nextAt)}.`;
    if (Math.random() < .0016) msg = msg.replace(',', '\u00ff');
    raw = (raw + msg).slice(-2600);
    partial += msg;
    for (let dot; (dot = partial.indexOf('.')) >= 0; partial = partial.slice(dot + 1)) {
      const m = /^(\d+),(\d+)$/.exec(partial.slice(0, dot));   // the full stop ends a reading
      if (m) App.readings.push({ a: +m[1], d: +m[2], t: nextAt }); else App.bad++;
    }
    if (angle >= 165) dir = -1;
    if (angle <= 15) dir = 1;
    angle += dir;
    nextAt += STEP;
  }
  if (App.readings.length > 4000) App.readings.splice(0, 1500);
}
/* The latest reading at each angle as of time T: serves now, Hold and rewinding alike. */
function snapshot(T) {
  const seen = new Map(), R = App.readings;
  let head = null, prev = null;
  for (let i = R.length - 1; i >= 0; i--) {
    const r = R[i];
    if (r.t > T) continue;
    if (T - r.t > 9800) break;
    if (!head) head = r; else if (!prev) prev = r;
    if (!seen.has(r.a)) seen.set(r.a, { ...r, age: (T - r.t) / 1000 });
  }
  if (!head) return { hits: [], angle: 90, dir: 1, head: null };
  const way = prev ? Math.sign(head.a - prev.a) || 1 : 1;
  return { hits: [...seen.values()], head, dir: way, angle: clamp(head.a + way * Math.min(1.2, (T - head.t) / STEP), 15, 165) };
}

/* ---------- canvas helpers */
function fit(cv) {
  const r = devicePixelRatio || 1, w = cv.clientWidth, h = cv.clientHeight;
  if (cv.width !== Math.round(w * r) || cv.height !== Math.round(h * r)) { cv.width = Math.round(w * r); cv.height = Math.round(h * r); }
  const g = cv.getContext('2d');
  g.setTransform(r, 0, 0, r, 0, 0);
  g.clearRect(0, 0, w, h);
  return { g, w, h };
}
function polar(w, h, pad = 34) {
  const R = Math.max(10, Math.min(w / 2 - pad, h - pad * 1.9)), cx = w / 2, cy = h - (h - R - pad) / 2 - 10;
  return {
    R, cx, cy,
    at: (deg, r) => [cx + Math.cos(deg * Math.PI / 180) * r, cy - Math.sin(deg * Math.PI / 180) * r],
    arc: (g, r, a = 0, b = 180) => { g.beginPath(); g.arc(cx, cy, r, -b * Math.PI / 180, -a * Math.PI / 180); },
    wedge: (g, r, a, b) => { g.beginPath(); g.moveTo(cx, cy); g.arc(cx, cy, r, -Math.max(a, b) * Math.PI / 180, -Math.min(a, b) * Math.PI / 180); g.closePath(); },
  };
}

/* ---------- pin map: the Uno, in tenths of a millimetre */
const USED = { D12: 'Servo', D11: 'Echo', D10: 'Trigger', D1: 'Serial TX', D0: 'Serial RX' };
function uno() {
  const P = 25.4;
  const top = [['AREF', 262], ['GND', 287], ['D13', 312], ['D12', 338], ['D11', 363], ['D10', 389], ['D9', 414], ['D8', 439],
    ...[7, 6, 5, 4, 3, 2, 1, 0].map((n, i) => ['D' + n, 480 + i * P])];
  const low = [...['', 'IORF', 'RST', '3V3', '5V', 'GND', 'GND', 'VIN'].map((n, i) => [n, 287 + i * P]),
    ...[0, 1, 2, 3, 4, 5].map((n, i) => ['A' + n, 531 + i * P])];
  const pin = (n, x, y) => {
    const up = y < 200;
    return `<g class="pin${USED[n] ? ' used' : ''}" data-pin="${n}"><rect x=${x - 9} y=${y - 9} width=18 height=18></rect>
      <text transform="translate(${x + 5} ${up ? y + 20 : y - 18}) rotate(${up ? 90 : -90})">${n.replace(/^D/, '')}</text></g>`;
  };
  const lead = (x, y, side) => `<path class=lead d="M${x} 14V${y}H${side}"></path>`;
  return `<svg id=uno viewBox="-70 -78 800 640" role=img aria-label="Arduino Uno. Pins in use: 10 trigger, 11 echo, 12 servo, 0 and 1 serial.">
  <path class=pcb d="M12 0H640l25 25v88l21 21v300l-21 21v65l-13 13H12Q0 533 0 521V12Q0 0 12 0Z"></path>
  <rect class=metal x=-62 y=94 width=160 height=120 rx=4></rect><rect class=jack x=-18 y=410 width=140 height=88 rx=5></rect>
  ${[[140, 25], [660, 200], [660, 457], [153, 508]].map(([x, y]) => `<circle class=hole cx=${x} cy=${y} r=15></circle>`).join('')}
  <rect class=hdr x=250 y=11 width=204 height=28></rect><rect class=hdr x=467 y=11 width=204 height=28></rect>
  <rect class=hdr x=274 y=494 width=204 height=28></rect><rect class=hdr x=518 y=494 width=153 height=28></rect>
  <rect class=chip x=290 y=330 width=352 height=72 rx=4></rect><text class=mark x=466 y=374 text-anchor=middle>ATmega328P</text>
  <rect class=chip x=150 y=250 width=54 height=54 transform="rotate(45 177 277)"></rect>
  <circle class=led cx=258 cy=138 r=8></circle><text x=274 y=143>L</text>
  <circle class="led tx" cx=258 cy=172 r=8></circle><text x=274 y=177>TX</text>
  <circle class=led cx=258 cy=202 r=8></circle><text x=274 y=207>RX</text>
  <text class=big x=400 y=250>UNO</text>
  ${lead(338, -56, 300)}${lead(363, -56, 420)}${lead(389, -24, 420)}<path class=lead d="M632 14V-24H658V14"></path>
  ${top.map(([n, x]) => pin(n, x, 25)).join('')}${low.map(([n, x]) => pin(n, x, 508)).join('')}
  <text class=use x=292 y=-49 text-anchor=end>12 Servo</text><text class=use x=428 y=-49>11 Echo</text>
  <text class=use x=428 y=-17>10 Trigger</text><text class=use x=645 y=-34 text-anchor=middle>0, 1 Serial</text></svg>`;
}

/* ---------- page wiring */
function closeMenu() { $('#menu').hidden = true; $('#more').setAttribute('aria-expanded', false); }
function command(c) {
  if (c === 'run') run();
  if (c === 'reset') location.reload();
  if (c === 'error' && !App.busy) {
    const s = $('#src');
    if (!findError()) s.value = s.value.replace('delay(30);', 'delay(30)');
    App.built = false;
    showError(null); renderCode(); run();
  }
  if (typeof c === 'object' && 'reduced' in c) {
    App.reduced = c.reduced;
    document.documentElement.classList.toggle('still', c.reduced);
  }
}
addEventListener('message', e => { if (e.data?.bench) command(e.data.bench); });

function start(theme) {
  App.theme = theme;
  document.documentElement.classList.toggle('still', App.reduced);
  $('#ed').innerHTML = `<div id=sheet><div id=errband hidden></div><div id=gut aria-hidden=true></div><pre id=code aria-hidden=true></pre>
    <textarea id=src spellcheck=false autocapitalize=off autocomplete=off wrap=off aria-label="Sketch, radar.ino"></textarea><div id=err role=alert></div></div>`;
  $('#src').value = SKETCH;
  $('#pins').innerHTML = uno();
  document.body.insertAdjacentHTML('beforeend', '<div id=ghost hidden></div>');
  renderCode();
  App.openSpring = new Spring(0, x => { cssVar('--open')(x); theme.onLayout?.(); }, 130, 19);
  App.splitSpring = new Spring(theme.split, x => { cssVar('--split')(x); theme.onLayout?.(); });

  $('#src').oninput = () => {
    App.built = false;
    renderCode();
    if (App.error && !findError()) { showError(null); status('Fixed. Ready to run.'); }
  };
  $('#src').onkeydown = e => {
    if (e.key === 'Tab' && !e.shiftKey) { e.preventDefault(); document.execCommand('insertText', false, '  '); }
  };
  addEventListener('keydown', e => {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); run(); }
    if (e.key === 'Escape') closeMenu();
  });
  $('#run').onclick = () => run();
  $('#more').onclick = () => {
    const m = $('#menu');
    m.hidden = !m.hidden;
    $('#more').setAttribute('aria-expanded', !m.hidden);
  };
  $('#menu').onclick = e => { const m = e.target.closest('button')?.dataset.mode; if (m) run(m); };
  document.addEventListener('pointerdown', e => { if (!e.target.closest('#runbox')) closeMenu(); });
  $('#hold').onclick = e => {
    App.hold = App.hold ? null : performance.now();
    e.currentTarget.setAttribute('aria-pressed', !!App.hold);
  };
  $('#range').onclick = () => {
    App.range = { 40: 80, 80: 20, 20: 40 }[App.range];
    $('#range span').textContent = App.range + ' cm';
  };
  if ($('#close')) $('#close').onclick = () => App.openSpring.to(0);
  $('#clear').onclick = () => { raw = ''; };

  const split = $('#split');
  for (const [k, v] of Object.entries({ role: 'separator', 'aria-label': 'Resize the editor', 'aria-orientation': 'vertical', tabindex: 0 })) split.setAttribute(k, v);
  split.onpointerdown = e => {
    split.setPointerCapture(e.pointerId);
    split.onpointermove = m => App.splitSpring.to(clamp(m.clientX / innerWidth, .3, .7));
  };
  split.onpointerup = split.onpointercancel = () => {
    split.onpointermove = null;
    if (Math.abs(theme.split - App.splitSpring.target) < .05) App.splitSpring.to(theme.split);
  };
  split.onkeydown = e => {
    const d = { ArrowLeft: -.05, ArrowRight: .05 }[e.key];
    if (d) App.splitSpring.to(clamp(App.splitSpring.target + d, .3, .7));
  };

  let shown = null;
  const tx = $('.tx');
  const frame = now => {
    board(now);
    if (raw !== shown) {
      shown = raw;
      $('#raw').textContent = raw;
      $('#raw').scrollTop = 1e6;
      $('#count').textContent = App.readings.length.toLocaleString('en') + ' readings';
      $('#bad').textContent = App.bad + ' bad';
    }
    tx.classList.toggle('on', App.live && now % 128 < 64);
    theme.draw(App.rewind ?? App.hold ?? now, now);
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  addEventListener('resize', () => theme.onLayout?.());
  status('Ready. Arduino Uno on COM3.');
}
