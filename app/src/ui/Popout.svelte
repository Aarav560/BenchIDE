<script lang="ts">
  import { app, portOf } from '../lib/app.svelte';
  import { join } from '../lib/pops.svelte';
  import View from './View.svelte';

  const view = join();
  const wire = app.wireOf(portOf(view) ?? '');
  $effect(() => document.documentElement.style.setProperty('--tint', `rgb(${app.tint})`));
</script>

<main>{#if app.space}<View {view} {wire}>{#snippet controls()}{/snippet}</View>{/if}</main>

<style>
  main { position: fixed; inset: 0; background: var(--card); container-type: size; }
</style>
