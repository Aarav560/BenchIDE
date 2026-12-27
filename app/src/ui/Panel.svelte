<script lang="ts">
  import { app, TOOLS } from '../lib/app.svelte';
  import Icon from './Icon.svelte';
  import Pins from './Pins.svelte';
  import Plot from './Plot.svelte';
  import Radar from './Radar.svelte';
  import Serial from './Serial.svelte';

  // The view stays while the panel slides away.
  const tool = $derived(app.space?.tool ?? 'serial');
</script>

{#snippet close()}
  <button class="ic" aria-label="Close {TOOLS[tool]}" onclick={() => app.close()}><Icon name="close" /></button>
{/snippet}

{#key tool}
  <div class="view">
    {#if tool === 'radar'}<Radar {close} />
    {:else if tool === 'plot'}<Plot {close} />
    {:else if tool === 'serial'}<Serial {close} />
    {:else if tool === 'pins'}<Pins {close} />
    {:else}
      <div class="head"><span class="title">Compiler output</span>{@render close()}</div>
      <pre>{app.output || 'The last build had nothing to say.'}</pre>
    {/if}
  </div>
{/key}

{#if app.offer && app.space?.open}
  <div class="offer pop" role="status">
    <span>{app.offer.text}</span>
    {#each app.offer.choices as c, i (c.label)}<button class={["key", { main: i === 0 }]} onclick={c.run}>{c.label}</button>{/each}
  </div>
{/if}

<style>
  .view { position: absolute; inset: 0; animation: view .3s var(--ease); }
  @keyframes view { from { opacity: 0; transform: scale(.985); } }
  pre { position: absolute; inset: 58px 0 0; margin: 0; padding: 0 18px 18px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; color: #d5d5d9; font: 12.5px/19px var(--mono); scrollbar-width: thin; scrollbar-color: #ffffff2b transparent; }
  .offer { position: absolute; z-index: 5; left: 12px; right: 12px; top: 56px; display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 9px 9px 9px 14px; }
  .offer span { margin-right: auto; }
</style>
