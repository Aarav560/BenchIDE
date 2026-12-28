<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app, kindOf, type View } from '../lib/app.svelte';
  import type { Wire } from '../lib/wire.svelte';
  import Frame from './Frame.svelte';
  import Memory from './Memory.svelte';
  import Pins from './Pins.svelte';
  import Plot from './Plot.svelte';
  import Radar from './Radar.svelte';
  import Serial from './Serial.svelte';

  let { view, wire, controls }: { view: View; wire: Wire; controls: Snippet } = $props();
  const kind = $derived(kindOf(view));
  const panel = $derived(app.panelOf(view));
</script>

<div class="view">
  {#if kind === 'radar'}<Radar {wire} {controls} />
  {:else if kind === 'plot'}<Plot {wire} {controls} />
  {:else if kind === 'serial'}<Serial {wire} {controls} />
  {:else if kind === 'pins'}<Pins {wire} {controls} />
  {:else if kind === 'memory'}<Memory {controls} />
  {:else if panel}{#key panel.id}<Frame {panel} {wire} {controls} />{/key}
  {:else if kind === 'output'}
    <div class="head"><span class="title">Compiler output</span>{@render controls()}</div>
    <pre class="scroll">{app.output || 'The last build had nothing to say.'}</pre>
  {:else}
    <div class="head"><span class="title">{app.title(view)}</span>{@render controls()}</div>
    <p>This module is no longer installed. You can add it again under Libraries and boards.</p>
  {/if}
</div>

<style>
  .view { position: absolute; inset: 0; animation: view .3s var(--ease); }
  @keyframes view { from { opacity: 0; transform: scale(.985); } }
  pre { position: absolute; inset: 58px 0 0; margin: 0; padding: 0 18px 18px; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; color: var(--code); font: 12.5px/19px var(--mono); }
  p { position: absolute; inset: 58px 18px auto; color: var(--soft); }
</style>
