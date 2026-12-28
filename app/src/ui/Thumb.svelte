<script lang="ts">
  import { app } from '../lib/app.svelte';
  import type { Piece } from '../lib/module';
  import { thumb } from '../lib/thumb';

  let { pieces }: { pieces: Piece[] } = $props();
  let width = $state(0);
  let canvas: HTMLCanvasElement;
  $effect(() => {
    void app.worn;
    if (width) thumb(canvas, width, 84, app.tint, pieces);
  });
</script>

<div bind:clientWidth={width} aria-hidden="true"><canvas class="dots" bind:this={canvas}></canvas></div>

<style>div { height: 84px; overflow: hidden; }</style>
