<script lang="ts">
  // The views beside the editor: one card each, one above the other.
  import { app, kindOf, portOf, type View as Id } from '../lib/app.svelte';
  import Icon from './Icon.svelte';
  import View from './View.svelte';

  let box: HTMLElement;
  // The last view stays while the panel slides away.
  const views = $derived(app.space?.views ?? []);
  const wire = (v: Id) => app.wireOf(portOf(v) ?? app.space?.port ?? '');
  const size = (v: Id) => app.space?.sizes[v] ?? (kindOf(v) === 'serial' && views.length > 1 ? 0.6 : 1);
  const offer = $derived(app.space?.open ? app.wire.offer : null);

  /** Moves height between two neighbours. */
  function share(i: number, part: number) {
    const s = app.space!;
    const [a, b] = [views[i]!, views[i + 1]!];
    const both = size(a) + size(b);
    const least = both * 0.15;
    const next = Math.min(both - least, Math.max(least, part * both));
    s.sizes = { ...s.sizes, [a]: next, [b]: both - next };
  }
  function drag(e: PointerEvent, i: number) {
    const el = e.currentTarget as HTMLElement;
    const [top, low] = [el.previousElementSibling!.getBoundingClientRect(), el.nextElementSibling!.getBoundingClientRect()];
    el.setPointerCapture(e.pointerId);
    el.onpointermove = (m) => share(i, (m.clientY - top.top) / (low.bottom - top.top));
    el.onpointerup = el.onpointercancel = () => { el.onpointermove = null; app.remember(); };
  }
  function nudge(e: KeyboardEvent, i: number) {
    const step = { ArrowUp: -0.05, ArrowDown: 0.05 }[e.key];
    if (!step) return;
    const [a, b] = [size(views[i]!), size(views[i + 1]!)];
    share(i, a / (a + b) + step);
    app.remember();
  }
</script>

<div class="stack" bind:this={box}>
  {#each views as v, i (v)}
    {#if i}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
      <div class="grip" role="separator" aria-label="Resize {app.title(views[i - 1]!)}" aria-orientation="horizontal" tabindex="0" onpointerdown={(e) => drag(e, i - 1)} onkeydown={(e) => nudge(e, i - 1)}></div>
    {/if}
    <section class="card" style:flex={`${size(v)} 1 0`} aria-label={app.title(v)}>
      {#snippet controls()}
        {#if !['output', 'memory'].includes(kindOf(v))}<button class="ic out" aria-label="Open {app.title(v)} in a window of its own" title="Open in a window of its own" onclick={() => app.popOut(v)}><Icon name="out" /></button>{/if}
        <button class="ic close" aria-label="Close {app.title(v)}" onclick={() => app.close(v)}><Icon name="close" /></button>
      {/snippet}
      <View view={v} wire={wire(v)} {controls} />
      {#if portOf(v)}<span class="port">{portOf(v)}</span>{/if}
    </section>
  {/each}
</div>

{#if offer}
  <div class="offer pop" role="status">
    <span>{offer.text}</span>
    {#each offer.choices as c, i (c.label)}<button class={['key', { main: i === 0 }]} onclick={c.run}>{c.label}</button>{/each}
  </div>
{/if}

<style>
  .stack { height: 100%; display: flex; flex-direction: column; }
  .card { position: relative; min-height: 0; border-radius: 11px; background: var(--card); box-shadow: 0 0 0 1px var(--line); overflow: hidden; container-type: size; }
  .grip { flex: none; height: 8px; cursor: row-resize; touch-action: none; position: relative; }
  .grip::after { content: ''; position: absolute; left: calc(50% - 18px); top: 2px; width: 36px; height: 4px; border-radius: 4px; transition: background .2s; }
  .grip:hover::after, .grip:focus-visible::after { background: rgb(var(--a) / .4); }
  .port { position: absolute; z-index: 3; left: 18px; top: 42px; color: var(--soft); font-size: 12px; pointer-events: none; }
  .offer { position: absolute; z-index: 5; left: 12px; right: 12px; top: 56px; display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 9px 9px 9px 14px; }
  .offer span { margin-right: auto; }
</style>
