<script lang="ts">
  // Everything by others that is in the app. The list is large, so it is read only when this page opens.
  import { app } from '../lib/app.svelte';
  import Icon from './Icon.svelte';

  let words = $state('');
  const KINDS = [['beside', 'Programs and system parts that come with it'], ['direct', 'Built in'], ['indirect', 'Needed by those']] as const;
  const has = (p: { name: string; licence: string }) => `${p.name} ${p.licence}`.toLowerCase().includes(words.trim().toLowerCase());
</script>

<header><h1>Licences</h1><button class="ic" aria-label="Close licences" onclick={() => (app.page = null)}><Icon name="close" /></button></header>
<p>BenchIDE is free software under the GPL, version 3, and contains the work of others. Compilers and libraries that you install carry their own licences.</p>
{#await import('../licences.json') then { default: all }}
  <input class="search" bind:value={words} type="search" placeholder="Search {all.parts.length} parts" aria-label="Search licences" autocomplete="off" spellcheck="false" />
  {#each KINDS as [kind, title] (kind)}
    {const parts = $derived(all.parts.filter((p) => p.kind === kind && has(p)))}
    {#if parts.length}<h2>{title}</h2>{/if}
    {#each parts as p (`${p.name} ${p.version}`)}
      <details><summary><b>{p.name}</b> <span>{p.version}</span><em>{p.licence}</em></summary><code>{p.source}</code>{#each p.texts as t (t)}<pre>{all.texts[t]}</pre>{/each}</details>
    {/each}
  {/each}
{/await}

<style>
  p { max-width: 70ch; padding-bottom: 14px; color: var(--soft); line-height: 1.5; } h2 { padding: 18px 0 6px; font-size: 13.5px; font-weight: 500; color: var(--soft); }
  .search { width: 100%; height: 40px; padding: 0 14px; border: 0; border-radius: 11px; background: var(--lift); color: var(--ink); font: 400 15px var(--ui); } .search::placeholder { color: var(--dim); }
  details { border-bottom: 1px solid var(--line); } summary { display: flex; gap: 8px; padding: 10px 0; cursor: pointer; } b { font-weight: 600; } summary span { color: var(--dim); } em { margin-left: auto; font-style: normal; color: var(--soft); text-align: right; }
  code { font: 12.5px var(--mono); color: var(--soft); user-select: text; } pre { margin: 10px 0; padding: 12px; max-height: 320px; overflow: auto; border-radius: 9px; background: var(--lift); font: 12px/18px var(--mono); white-space: pre-wrap; user-select: text; }
</style>
