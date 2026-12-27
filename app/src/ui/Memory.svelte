<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { backend, problem, type Memory } from '../lib/backend';
  import { dither } from '../lib/dither';

  let { controls }: { controls: Snippet } = $props();
  let memory = $state.raw<Memory | null>(null);
  let note = $state('Compile the sketch to see what it is made of.');
  let kind = $state<'flash' | 'ram'>('flash');
  let from = $state<string | null>(null);
  let bar = $state<HTMLCanvasElement>();
  let width = $state(0);

  $effect(() => {
    void app.built;
    const [s, fqbn] = [app.space, app.fqbn];
    if (!s || !fqbn) return;
    let stale = false;
    backend.memory(app.work(s, fqbn)).then((m) => { if (!stale) memory = m; }, (e) => { if (!stale) [memory, note] = [null, problem(e).message]; });
    return () => (stale = true);
  });

  const at = $derived(kind === 'flash' ? 1 : 2);
  const sources = $derived((memory?.sources ?? []).filter((s) => s[at] > 0).sort((a, b) => b[at] - a[at]));
  const total = $derived(sources.reduce((sum, s) => sum + s[at], 0));
  const symbols = $derived((memory?.symbols ?? []).filter((s) => s[kind] > 0 && (from === null || s.from === from)).sort((a, b) => b[kind] - a[kind]).slice(0, 200));
  const bytes = (n: number) => n.toLocaleString('en');

  // One strip, split by where the bytes come from. The denser, the larger.
  $effect(() => {
    if (!bar || !width) return;
    const ends: number[] = [];
    sources.reduce((sum, s) => (ends.push(sum + s[at]), sum + s[at]), 0);
    dither(bar, width, 44, app.tint, (x, _y, _i, w) => {
      const n = ends.findIndex((e) => (x / w) * total < e);
      const start = n > 0 ? (ends[n - 1]! / total) * w : 0;
      return n < 0 || (n && x - start < 1) ? 0 : from === null || sources[n]![0] === from ? Math.max(0.12, 1 - n * 0.17) : 0.06;
    });
  });
</script>

<div class="head">
  <span class="title">Memory</span>
  <button class="key" aria-pressed={kind === 'flash'} onclick={() => (kind = 'flash')}>Flash</button>
  <button class="key" aria-pressed={kind === 'ram'} onclick={() => (kind = 'ram')}>RAM</button>
  {@render controls()}
</div>
<div class="body scroll">
  {#if memory}
    <div bind:clientWidth={width}><canvas class="dots" bind:this={bar} aria-hidden="true"></canvas></div>
    <ul>
      {#each sources as s (s[0])}
        <li><button aria-pressed={from === s[0]} onclick={() => (from = from === s[0] ? null : s[0])}><span>{s[0]}</span><i>{Math.round((100 * s[at]) / total)}%</i><b>{bytes(s[at])}</b></button></li>
      {/each}
    </ul>
    <h3>{from ?? 'Everything'}, largest first</h3>
    <ul class="small">{#each symbols as s, i (i)}<li><span title={s.name}>{s.name}</span><b>{bytes(s[kind])}</b></li>{/each}</ul>
    <p>{kind === 'flash' ? 'Bytes of the program, by the library or file they come from.' : 'Bytes that are taken all the time. What the program asks for while it runs comes on top.'}</p>
  {:else}<p>{note}</p>{/if}
</div>

<style>
  .body { position: absolute; inset: 58px 0 0; padding: 0 18px 18px; }
  canvas { border-radius: 6px; }
  ul { list-style: none; margin: 10px 0 0; padding: 0; }
  li button, .small li { display: flex; gap: 12px; width: 100%; padding: 7px 0; border-bottom: 1px solid var(--line); text-align: left; }
  li button:hover span, [aria-pressed='true'] span { color: var(--tint); }
  li span { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: text; }
  i { font-style: normal; color: var(--soft); } b { min-width: 62px; text-align: right; font-weight: 500; } i, b { font-variant-numeric: tabular-nums; }
  h3 { margin: 20px 0 0; font-size: 13.5px; font-weight: 500; color: var(--soft); }
  .small { font: 12.5px/18px var(--mono); }
  p { padding-top: 14px; color: var(--soft); }
</style>
