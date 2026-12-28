<script lang="ts">
  // The page of modules: examples to add, a way to make one's own, and everything that is there already.
  import { app } from '../lib/app.svelte';
  import { EXAMPLES, type Example } from '../lib/gallery';
  import { clean, previewOf } from '../lib/module';
  import Frame from './Frame.svelte';
  import Icon from './Icon.svelte';
  import Thumb from './Thumb.svelte';

  let { query, brought }: { query: string; brought: [string, string][] } = $props();
  let look = $state.raw<Example | null>(null);
  let sent = $state('');
  const has = (...text: string[]) => text.join(' ').toLowerCase().includes(query.toLowerCase());
  const there = (id: string) => app.panels.some((p) => p.id === id);
  const examples = $derived(EXAMPLES.filter((e) => has(e.name, e.about, ...e.parts)));
  const mine = $derived(app.panels.filter((p) => !p.built_in && has(p.name, p.about)));
  const own = $derived(app.panels.filter((p) => p.built_in && has(p.name, p.about)));
  const libraries = $derived(brought.filter(([name]) => has(name)));
  const asks = (list: string[]) => list.map((x) => ({ send: 'sending to the board', map: 'loading maps' })[x] ?? x).join(' and ');
  $effect(() => { if (query) look = null; });
</script>

{#snippet get(e: Example)}
  {#if there(e.id)}<button class="key" onclick={() => app.show(`ext:${e.id}`)}>Open</button>
  {:else}<button class="key main" onclick={() => app.addExample(e)}>Add</button>{/if}
{/snippet}

{#if look}
  <button class="key back" onclick={() => (look = null)}><Icon name="back" />All modules</button>
  <div class="detail">
    <div class="view" aria-label="Preview of {look.name}"><Frame panel={previewOf(look.pieces, true)} wire={app.wire} sends={(text) => (sent = text.trim())} /></div>
    <div class="words">
      <h3>{look.name}</h3>
      <p>{look.about}</p>
      <h2>You need</h2>
      <ul>{#each look.parts as p (p)}<li>{p}</li>{/each}</ul>
      {#if look.note}<p>{look.note}</p>{/if}
      <div class="act">{@render get(look)}<button class="key" onclick={() => app.openExample(undefined, look!.sketch)}>Open its sketch</button></div>
      <p class="dim">{sent ? `Would send “${sent}”. The preview sends nothing.` : 'The preview uses made-up values. The comments in the sketch have the pins for an ESP32 too.'}</p>
    </div>
  </div>
{:else}
  {#if !query}
    <div class="own">
      <button class="make" onclick={() => app.makeModule()}><Icon name="plus" /><span><b>Make your own</b>Gauges, charts, radars, buttons and sliders, put together without code</span></button>
      <button onclick={() => app.addPanel(false)}><Icon name="packages" /><span><b>Add from a zip</b>One that somebody shared with you</span></button>
      <button onclick={() => app.addPanel(true)}><Icon name="folder" /><span><b>Add from a folder</b>One that you write in JavaScript</span></button>
    </div>
  {/if}

  {#if examples.length}
    <h2>Example modules</h2>
    <div class="cards">
      {#each examples as e (e.id)}
        <article>
          <button class="open" aria-label="Look at {e.name}" onclick={() => { look = e; sent = ''; }}><Thumb pieces={clean(e.pieces)} /><b>{e.name}</b><p>{e.about}</p></button>
          <div class="act">{@render get(e)}{#if there(e.id)}<span class="dim">Added</span>{/if}</div>
        </article>
      {/each}
    </div>
  {/if}

  {#if mine.length || libraries.length}
    <h2>Your modules</h2>
    {#each mine as p (p.id)}
      <div class="row"><div><b>{p.name}</b><p>{p.about}</p>{#if p.permissions.length}<p class="dim">Asks before {asks(p.permissions)}</p>{/if}</div>
        <button class="key" onclick={() => app.show(`ext:${p.id}`)}>Open</button>
        {#if p.pieces?.length}<button class="key" onclick={() => app.makeModule(p)}>Change</button>{/if}
        <button class="key" title="Save it as one file to pass on" onclick={() => app.sharePanel(p)}>Share</button>
        <button class="key" aria-label="Remove {p.name}" onclick={() => app.removePanel(p.id)}>Remove</button></div>
    {/each}
    {#each libraries as [name, folder] (folder)}
      <div class="row"><div><b>{name}</b><p>This library brings a module. It runs only if you add it.</p></div><button class="key" onclick={() => app.addPanelFrom(folder)}>Add</button></div>
    {/each}
  {/if}

  {#if own.length}
    <h2>Part of the app</h2>
    {#each own as p (p.id)}<div class="row"><div><b>{p.name}</b><p>{p.about}</p></div><button class="key" onclick={() => app.show(`ext:${p.id}`)}>Open</button></div>{/each}
  {/if}
  {#if !examples.length && !mine.length && !own.length && !libraries.length}<p class="none">No module matches “{query}”. <button class="link" onclick={() => app.makeModule()}>Make your own</button></p>{/if}
{/if}

<style>
  h2 { padding: 22px 0 8px; font-size: 13.5px; font-weight: 500; color: var(--soft); } h3 { margin: 0 0 4px; font-size: 20px; font-weight: 600; letter-spacing: -.02em; }
  p { color: var(--soft); line-height: 1.45; } b { display: block; font-weight: 600; } .dim { color: var(--dim); }
  .own { display: grid; grid-template-columns: 2fr 1fr 1fr; gap: 8px; } .own button { display: flex; gap: 12px; padding: 14px; border-radius: 12px; background: var(--lift); text-align: left; color: var(--soft); line-height: 1.4; transition: background .15s; } .own button:hover { background: var(--lifted); } .own b { color: var(--ink); }
  .own .make { background: color-mix(in srgb, var(--tint) 16%, transparent); } .own .make:hover { background: color-mix(in srgb, var(--tint) 24%, transparent); } .make :global(svg) { color: var(--tint); }
  .cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: 10px; } article { display: flex; flex-direction: column; border-radius: 14px; background: var(--lift); overflow: hidden; }
  .open { flex: 1; display: flex; flex-direction: column; padding: 16px 16px 0; text-align: left; } .open b { margin-top: 14px; } .open p { margin-top: 2px; } article:has(.open:hover) { background: var(--lifted); } .open:focus-visible { outline-offset: -3px; border-radius: 14px; }
  .act { display: flex; align-items: center; gap: 8px; padding: 12px 16px 14px; }
  .row { display: flex; align-items: center; gap: 6px; padding: 13px 0; border-bottom: 1px solid var(--line); } .row div { flex: 1; overflow-wrap: anywhere; padding-right: 12px; }
  .back { display: inline-flex; align-items: center; gap: 8px; margin-bottom: 14px; }
  .detail { display: grid; grid-template-columns: minmax(300px, 6fr) minmax(260px, 5fr); gap: 28px; } .view { position: relative; height: min(58vh, 480px); border-radius: 14px; box-shadow: 0 0 0 1px var(--line); overflow: hidden; }
  .words .act { padding: 18px 0 14px; } .words h2 { padding-top: 18px; } ul { margin: 0; padding: 0 0 8px 18px; color: var(--soft); line-height: 1.5; }
  .none { padding: 26px 0; } .link { color: var(--ink); text-decoration: underline; text-underline-offset: 3px; }
</style>
