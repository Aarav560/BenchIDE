<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { CELL, dither, sharp } from '../lib/dither';
  import { ink, soft } from '../lib/look';
  import { clamp } from '../lib/spring';
  import { match, nearest, sweep, valueOf, type Echo } from '../lib/stream';
  import type { Wire } from '../lib/wire.svelte';
  import { frames } from './frames';
  import Fields from './Fields.svelte';

  let { wire, controls }: { wire: Wire; controls: Snippet } = $props();
  const RANGES = [20, 40, 80, 200, 400];
  const DEGREES = 181;
  /** Sketches that step by a few degrees still fill the picture. */
  const GAP = 4;
  const SPAN = 12_000;

  let scope: HTMLElement;
  let field: HTMLCanvasElement;
  let lines: HTMLCanvasElement;
  let tape: HTMLElement;
  let wave: HTMLCanvasElement;
  let mark: HTMLCanvasElement;
  let value = $state('');
  let unit = $state(false);
  let where = $state('');
  // svelte-ignore state_referenced_locally
  let held = $state(wire.hold !== null);
  const range = $derived(app.space?.range ?? 40);
  const INPUTS = [{ id: 'angle', name: 'Angle', matches: ['angle', 'deg', 'degrees'], optional: false }, { id: 'distance', name: 'Distance', matches: ['distance', 'dist', 'cm', 'range'], optional: false }];
  const inputs = $derived(match(INPUTS, wire.fields, app.space?.fields.radar));
  const names = $derived<[string?, string?]>([inputs.angle, inputs.distance]);

  // Eased distance and freshness for each degree, so echoes grow and fade instead of jumping.
  const depth = new Float32Array(DEGREES);
  const glow = new Float32Array(DEGREES);
  let near: number | null = null;
  let map: ReturnType<typeof measure> | null = null;

  /** Radius and angle of every dot, worked out once per size. */
  function measure(w: number, h: number) {
    const R = Math.min(w / 2 - 18, h - (h > 300 ? 44 : 36));
    const cx = w / 2;
    const cy = h - 24;
    const [W, H] = [Math.ceil(w / CELL), Math.ceil(h / CELL)];
    const radius = new Float32Array(W * H);
    const angle = new Float32Array(W * H);
    for (let y = 0, i = 0; y < H; y++)
      for (let x = 0; x < W; x++, i++) {
        const dx = (x + 0.5) * CELL - cx;
        const dy = cy - (y + 0.5) * CELL;
        radius[i] = dy < 0 ? 9 : Math.hypot(dx, dy) / R;
        angle[i] = (Math.atan2(dy, dx) * 180) / Math.PI;
      }
    return { w, h, R, cx, cy, radius, angle };
  }

  function ease(echoes: Echo[], dt: number) {
    const at: (Echo | undefined)[] = [];
    for (const e of echoes) at[e.angle] = e;
    const k = app.prefs.reduced ? 1 : 1 - Math.exp(-dt / 70);
    for (let i = 0; i < DEGREES; i++) {
      let e = at[i];
      for (let g = 1; !e && g <= GAP; g++) e = at[i - g] ?? at[i + g];
      const want = !e ? 0 : e.distance > 0 ? e.distance / range : 2; // no echo: clear all the way
      const old = depth[i]!;
      depth[i] = Math.abs(want - old) > 0.5 ? want : old + (want - old) * k;
      glow[i] = e ? Math.exp(-e.age / 0.75) : glow[i]! * (1 - k);
    }
    return k;
  }

  function draw(now: number, dt: number) {
    const [w, h] = [scope.clientWidth, scope.clientHeight];
    if (w < 40 || h < 40 || !app.space?.open) return;
    if (map?.w !== w || map.h !== h) map = measure(w, h);
    const { R, cx, cy, radius, angle } = map;
    const t = wire.rewind ?? wire.hold ?? now;
    const s = sweep(wire.stream.readings, t, names);
    const k = ease(s.echoes, dt);
    const head = s.head ?? -1;

    // What the sensor can see is lit, an echo is solid, and behind it is dark.
    dither(field, w, h, app.tint, (_x, _y, i) => {
      const r = radius[i]!;
      const a = angle[i]!;
      if (r > 1 || a < 0 || a > DEGREES - 1) return 0;
      const j = a | 0;
      const n = Math.min(DEGREES - 1, j + 1);
      const f = a - j;
      const [dj, dn] = [depth[j]!, depth[n]!];
      if (!dj || !dn) return 0;
      const d = Math.abs(dj - dn) > 0.12 ? (f < 0.5 ? dj : dn) : dj + (dn - dj) * f;
      const g = (a - head) * s.way > 0 && glow[j]! > 0.9 ? 0 : glow[j]! + (glow[n]! - glow[j]!) * f;
      if (r < d) return 0.07 + 0.1 * (1 - r) + g * (0.2 + 0.42 * r);
      if (d >= 1) return 0;
      const deep = (r - d) / 0.15;
      return deep > 1 ? 0 : deep < 0.2 ? 1.62 + 0.4 * g : (1.25 + 0.4 * g) * (1 - deep) ** 1.3;
    });

    const { g } = sharp(lines);
    const point = (deg: number, r: number) => [cx + Math.cos((deg * Math.PI) / 180) * r, cy - Math.sin((deg * Math.PI) / 180) * r] as const;
    g.lineWidth = 1;
    g.font = '500 13px "Inter Variable", sans-serif';
    g.textAlign = 'center';
    g.fillStyle = soft();
    for (let i = 1; i <= 4; i++) {
      g.strokeStyle = ink(i === 4 ? 0.3 : 0.14);
      g.beginPath();
      g.arc(cx, cy, (R * i) / 4, -Math.PI, 0);
      g.stroke();
      g.fillText(String((range * i) / 4), cx + (R * i) / 4, cy + 18);
    }
    g.strokeStyle = ink(0.3);
    g.beginPath();
    g.moveTo(cx - R, cy + 0.5);
    g.lineTo(cx + R, cy + 0.5);
    for (let a = 0; a <= 180; a += 5) {
      g.moveTo(...point(a, R));
      g.lineTo(...point(a, R + (a % 45 ? 4 : 9)));
    }
    g.stroke();

    if (s.head === null) {
      [value, unit, where] = ['Waiting', false, wire.connected ? 'No readings yet' : 'Not connected'];
      return;
    }
    const tip = point(s.head, R);
    const beam = g.createLinearGradient(cx, cy, ...tip);
    beam.addColorStop(0, ink(0));
    beam.addColorStop(1, ink(1));
    g.strokeStyle = beam;
    g.lineWidth = 1.5;
    g.beginPath();
    g.moveTo(cx, cy);
    g.lineTo(...tip);
    g.stroke();

    const best = nearest(s.echoes, range);
    near = best ? (near === null ? best.angle : near + (best.angle - near) * k) : null;
    if (best && near !== null) {
      g.fillStyle = ink(1);
      g.beginPath();
      g.arc(...point(near, (best.distance / range) * R - 9), 3.5, 0, 7);
      g.fill();
    }
    value = best ? String(Math.round(best.distance * 10) / 10) : 'Clear';
    unit = !!best;
    where = (best ? `Nearest, at ${Math.round(near!)}°` : `Nothing within ${range} cm`) + (wire.rewind ? `, ${((now - wire.rewind) / 1000).toFixed(1)} s ago` : '');
  }

  /** The last twelve seconds: taller is closer. */
  function timeline(now: number) {
    const [w, h] = [tape.clientWidth, tape.clientHeight];
    if (!app.space?.open || h < 10) return;
    const { readings } = wire.stream;
    const columns = new Float32Array(Math.ceil(w / CELL));
    for (let x = columns.length - 1, j = readings.length - 1; x >= 0; x--) {
      const t = now - (1 - (x + 1) / columns.length) * SPAN;
      while (j >= 0 && readings[j]!.t > t) j--;
      const r = readings[j];
      const d = r ? valueOf(r, names[1], 1) : 0;
      columns[x] = r && t - r.t < 250 ? (d <= 0 || d > range ? 0.025 : 1 - (0.8 * d) / range) : 0;
    }
    dither(wave, w, h, app.tint, (x, y, _, _w, H) => {
      const up = 1 - y / H;
      const v = columns[x]!;
      return up > v || !v ? 0 : v - up < 1.6 / H ? 2 : 0.05 + 0.6 * (up / v) ** 2.5;
    });
    const { g } = sharp(mark);
    if (wire.rewind === null) return;
    const x = clamp((1 - (now - wire.rewind) / SPAN) * w, 1, w - 1);
    g.fillStyle = ink(1);
    g.fillRect(x - 0.75, 0, 1.5, h);
    g.beginPath();
    g.arc(x, 4, 4, 0, 7);
    g.fill();
  }

  function rewind(e: PointerEvent) {
    if (!wire.stream.readings.length) return;
    tape.setPointerCapture(e.pointerId);
    const go = (m: PointerEvent) => {
      const part = clamp((m.clientX - tape.getBoundingClientRect().left) / tape.clientWidth, 0, 1);
      wire.rewind = performance.now() - (1 - part) * SPAN;
    };
    go(e);
    tape.onpointermove = go;
    tape.onpointerup = tape.onpointercancel = () => {
      tape.onpointermove = null;
      wire.rewind = null;
    };
  }

  function hold() {
    wire.hold = wire.hold === null ? performance.now() : null;
    held = wire.hold !== null;
  }

  function widen() {
    if (app.space) app.saveView(app.space.sketch.folder, 'radar', { range: RANGES[(RANGES.indexOf(range) + 1) % RANGES.length]! });
  }

  $effect(() => frames((now, dt) => {
    draw(now, dt);
    timeline(now);
  }));
</script>

<div class="head">
  <div><div class="read">{value}{#if unit}<small>cm</small>{/if}</div><div class="where">{where}</div></div>
  <button class="key" aria-pressed={held} onclick={hold}>Hold</button>
  <button class="key" title="Change the range" onclick={widen}>{range} cm</button>
  <Fields kind="radar" inputs={INPUTS} names={wire.fields} found={inputs} />
  {@render controls()}
</div>
<div class="scope" bind:this={scope} role="img" aria-label="Radar. {value}{unit ? ' centimetres' : ''}. {where}"><canvas class="dots" bind:this={field}></canvas><canvas class="full" bind:this={lines}></canvas></div>
<div class="tape" bind:this={tape} onpointerdown={rewind} role="img" aria-label="Distance over the last 12 seconds. Drag to rewind."><canvas class="dots" bind:this={wave}></canvas><canvas class="full" bind:this={mark}></canvas></div>
<div class="foot"><span>12 s ago</span><span>Taller is closer. Drag to rewind.</span><span>Now</span></div>

<style>
  .read { font-size: 44px; line-height: 46px; font-weight: 600; letter-spacing: -.035em; font-variant-numeric: tabular-nums; }
  small { font-size: 20px; font-weight: 500; letter-spacing: -.01em; color: var(--soft); margin-left: 5px; }
  .where { color: var(--soft); font-size: 14px; margin-top: 3px; font-variant-numeric: tabular-nums; }
  .scope { position: absolute; inset: 84px 8px 34%; }
  canvas { position: absolute; left: 0; top: 0; }
  .full { width: 100%; height: 100%; }
  .tape { position: absolute; left: 18px; right: 18px; bottom: 38px; height: calc(34% - 78px); cursor: ew-resize; touch-action: none; overflow: hidden; }
  @container (max-height: 400px) {
    .scope { inset: 44px 8px 0; } .tape, .foot { display: none; }
    .read { font-size: 26px; line-height: 28px; } small { font-size: 14px; } .where { font-size: 13px; margin: 0; }
  }
</style>
