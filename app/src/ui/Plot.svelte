<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { CELL, dither, sharp } from '../lib/dither';
  import { ink, look, soft } from '../lib/look';
  import type { Wire } from '../lib/wire.svelte';
  import { frames } from './frames';

  let { wire, controls }: { wire: Wire; controls: Snippet } = $props();
  const SPAN = 12_000;
  const LEFT = 52;
  // The first line takes the space's tint. The rest are told apart by hue and by their names above.

  let box: HTMLElement;
  let fill: HTMLCanvasElement;
  let lines: HTMLCanvasElement;
  // svelte-ignore state_referenced_locally
  let held = $state(wire.hold !== null);
  let hidden = $state<string[]>([]);
  let legend = $state.raw<{ name: string; value: string }[]>([]);
  let low = 0;
  let high = 1;
  const colour = (i: number) => (i ? `rgb(${[look.ink, ...look.tints.filter((t) => t !== app.tint)][(i - 1) % 5]})` : `rgb(${app.tint})`);

  /** Round steps, so that the scale reads 0, 5, 10 and not 0, 4.7, 9.4. */
  function step(span: number): number {
    const raw = span / 4;
    const power = 10 ** Math.floor(Math.log10(raw));
    return power * ([1, 2, 2.5, 5, 10].find((m) => m * power >= raw) ?? 10);
  }
  const short = (v: number) => String(Number(v.toPrecision(4)));

  function draw(now: number, dt: number) {
    const [w, h] = [box.clientWidth, box.clientHeight];
    if (!app.space?.open || w < 80 || h < 40) return;
    const t = wire.hold ?? now;
    const from = t - SPAN;
    const seen = wire.stream.readings.filter((r) => r.t > from - 500 && r.t <= t);
    const latest = seen.at(-1);
    const names = latest?.fields.map((f) => f.name) ?? [];
    const next = names.map((name, i) => ({ name, value: short(latest!.fields[i]!.value) }));
    if (JSON.stringify(next) !== JSON.stringify(legend)) legend = next;

    const series = names.map((name) => (hidden.includes(name) ? [] : seen.flatMap((r) => {
      const f = r.fields.find((o) => o.name === name);
      return f ? [{ t: r.t, v: f.value }] : [];
    })));
    let [min, max] = [Infinity, -Infinity];
    for (const s of series) for (const p of s) [min, max] = [Math.min(min, p.v), Math.max(max, p.v)];
    if (min > max) [min, max] = [0, 1];
    if (max - min < 1e-9) [min, max] = [min - 1, max + 1];
    const every = step(max - min);
    const k = app.prefs.reduced ? 1 : 1 - Math.exp(-dt / 120);
    low += (Math.floor(min / every) * every - low) * k;
    high += (Math.ceil(max / every) * every - high) * k;
    if (!Number.isFinite(low + high) || high <= low) [low, high] = [min, max];

    const right = w - LEFT;
    const X = (at: number) => LEFT + ((at - from) / SPAN) * right;
    const Y = (v: number) => 8 + (1 - (v - low) / (high - low)) * (h - 16);

    const { g } = sharp(lines);
    g.font = '13px "Inter Variable", sans-serif';
    g.textAlign = 'right';
    g.textBaseline = 'middle';
    g.lineWidth = 1;
    for (let v = Math.ceil(low / every) * every; v <= high + every * 1e-6; v += every) {
      const y = Math.round(Y(v)) + 0.5;
      g.strokeStyle = ink(0.09);
      g.beginPath();
      g.moveTo(LEFT, y);
      g.lineTo(w, y);
      g.stroke();
      g.fillStyle = soft();
      g.fillText(short(Math.abs(v) < every * 1e-6 ? 0 : v), LEFT - 9, y);
    }
    g.save();
    g.beginPath();
    g.rect(LEFT, 0, right, h);
    g.clip();
    g.lineWidth = 2;
    g.lineJoin = 'round';
    for (let i = series.length - 1; i >= 0; i--) {
      g.strokeStyle = colour(i);
      g.beginPath();
      series[i]!.forEach((p, j, all) => (j && p.t - all[j - 1]!.t < 2000 ? g.lineTo(X(p.t), Y(p.v)) : g.moveTo(X(p.t), Y(p.v))));
      g.stroke();
    }
    g.restore();

    // One line gets dots beneath it. Under several, they would only be noise.
    const only = series.length === 1 ? series[0]! : [];
    const tops = new Float32Array(Math.ceil(w / CELL)).fill(Infinity);
    for (let x = Math.ceil(LEFT / CELL), j = 0; x < tops.length && only.length; x++) {
      const at = from + ((x * CELL - LEFT) / right) * SPAN;
      while (j < only.length - 1 && only[j + 1]!.t <= at) j++;
      const [a, b] = [only[j]!, only[j + 1]];
      if (a.t > at || at - a.t > 2000) continue;
      tops[x] = Y(b ? a.v + ((b.v - a.v) * (at - a.t)) / (b.t - a.t || 1) : a.v) / CELL;
    }
    dither(fill, w, h, app.tint, (x, y, _i, _w, H) => (y <= tops[x]! ? 0 : 0.42 * (1 - (y - tops[x]!) / (H - tops[x]! + 1)) ** 1.6));
  }

  $effect(() => frames(draw));
</script>

<div class="head">
  <span class="title">Plot</span>
  <button class="key" aria-pressed={held} onclick={() => { wire.hold = wire.hold === null ? performance.now() : null; held = wire.hold !== null; }}>Hold</button>
  {@render controls()}
</div>
<div class="legend scroll">
  {#each legend as { name, value }, i (name)}
    <button class={{ off: hidden.includes(name) }} title={hidden.includes(name) ? 'Show' : 'Hide'} onclick={() => (hidden = hidden.includes(name) ? hidden.filter((n) => n !== name) : [...hidden, name])}><i style:background={colour(i)}></i>{name}<b>{value}</b></button>
  {:else}<span>{wire.connected ? 'Waiting for numbers. Print them as “name:value” or separated by commas.' : 'Not connected'}</span>{/each}
</div>
<div class="box" bind:this={box} role="img" aria-label="Values over the last 12 seconds"><canvas class="dots" bind:this={fill}></canvas><canvas class="full" bind:this={lines}></canvas></div>
<div class="foot"><span style:margin-left="34px">12 s ago</span><span>Now</span></div>

<style>
  .legend { position: absolute; left: 18px; right: 18px; top: 52px; display: flex; flex-wrap: wrap; gap: 2px 16px; color: var(--soft); }
  .legend button { display: flex; align-items: center; gap: 7px; height: 26px; }
  .legend i { width: 10px; height: 3px; border-radius: 2px; }
  .legend b { color: var(--ink); font-weight: 500; font-variant-numeric: tabular-nums; }
  .legend .off { opacity: .45; }
  .box { position: absolute; inset: 92px 18px 38px; }
  canvas { position: absolute; left: 0; top: 0; }
  .full { width: 100%; height: 100%; }
  @container (max-height: 300px) { .legend { top: 46px; height: 26px; flex-wrap: nowrap; overflow: auto hidden; scrollbar-width: none; } .legend button { white-space: nowrap; } .box { inset: 76px 18px 10px; } .foot { display: none; } }
</style>
