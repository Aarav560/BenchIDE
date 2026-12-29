<script lang="ts">
  // Libraries for the headers that the last build did not find. Nothing is installed before the button is pressed.
  import { app } from '../lib/app.svelte';
  import { backend, problem, type Dependency, type Sought } from '../lib/backend';
  import Icon from './Icon.svelte';

  const { headers, mode } = app.absent;
  let found = $state.raw<Sought[] | null>(null);
  let trouble = $state('');
  /** The chosen library for each header. Empty: none. */
  let picks = $state<Record<string, string>>({});
  let extra = $state.raw<Dependency[]>([]);
  const board = $derived(app.board?.name ?? 'your board');
  const busy = $derived(!!app.phase);

  async function look() {
    [found, trouble] = [null, ''];
    try {
      const all = await backend.findHeaders(headers, app.fqbn ?? '');
      // Only a safe choice is made for the user.
      picks = Object.fromEntries(all.map((s) => [s.header, s.clear && !s.libraries[0]!.installed ? s.libraries[0]!.id : '']));
      found = all;
    } catch (e) {
      [found, trouble] = [[], problem(e).message];
    }
  }
  void look();

  const every = $derived((found ?? []).flatMap((s) => s.libraries));
  const chosen = $derived([...new Set(Object.values(picks).filter(Boolean))].map((id) => every.find((p) => p.id === id)!));
  $effect(() => {
    const wanted = chosen;
    let stale = false;
    void Promise.all(wanted.map((p) => backend.dependencies(p.id, p.versions[0]!))).then((all) => {
      if (stale) return;
      const more = all.flat().filter((d) => d.installed !== d.needed && !wanted.some((p) => p.id === d.name));
      extra = more.filter((d, i) => more.findIndex((o) => o.name === d.name) === i);
    }, () => { if (!stale) extra = []; });
    return () => (stale = true);
  });

  async function install() {
    const all = chosen;
    const pinned = !!(app.space?.pinned && app.lock);
    const done = await app.task('Installing', async (on) => { for (const p of all) await backend.change({ do: 'addLibrary', id: p.id, version: p.versions[0]! }, on); });
    app.installed++; // also after a failure: the first ones may be there
    if (!done) return;
    if (pinned) return app.say('Installed. This project keeps its pinned versions until you pin it again.', { label: 'Pin the installed versions', run: () => app.pin() });
    await app.run(mode);
  }
  async function refresh() {
    if (await app.task('Refreshing', (on) => backend.change({ do: 'update' }, on))) await look();
  }
  function search(header: string) {
    app.lookup = header.replace(/^.*\//, '').replace(/\.\w+$/, '').replaceAll('_', ' ');
    [app.shelf, app.page] = ['libraries', 'packages'];
  }
  const kb = (n: number) => (n > 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1e3))} KB`);
</script>

<header><h1>Missing libraries</h1><button class="ic" aria-label="Close missing libraries" onclick={() => (app.page = null)}><Icon name="close" /></button></header>

{#if !found}<p>Looking for {headers.join(', ')}…</p>
{:else if trouble}<p>{trouble}</p><button class="key" disabled={busy} onclick={refresh}>Try again</button>
{:else if !headers.length}<p>The last build missed no library.</p><button class="key" disabled={busy} onclick={() => app.scan()}>Scan this sketch</button>
{:else}
  <p class="lead">“{app.space?.sketch.name}” includes {headers.length > 1 ? `${headers.length} files` : 'a file'} that you do not have. Choose what to install.</p>
  {#each found as s (s.header)}
    <fieldset>
      <legend>{s.header}</legend>
      {#if s.boards.length}<p class="warn">This comes with support for {s.boards.join(', ')}, and you chose {board}. The sketch may be written for another board. <button class="key" onclick={() => (app.bar = 'boards')}>Choose a board</button></p>{/if}
      {#if !s.libraries.length}<p>No library in the list has this file. Its author may offer it as a zip or on GitHub.</p>
      {:else if !s.sure}<p>No library is known to have this file. These have a similar name:</p>{/if}
      {#if !s.clear && !s.boards.length}<p>If {s.header} is a file of your own, add it to the sketch instead.</p>{/if}
      {#each s.libraries as p, i (p.id)}
        <label class={{ on: picks[s.header] === p.id }}>
          <input type="radio" name={s.header} value={p.id} bind:group={picks[s.header]} disabled={!!p.installed} />
          <span><b>{p.name}</b> <span class="dim">{p.versions[0]} by {p.author.replace(/<[^>]*>/g, '').trim()}, {kb(p.size)}</span>
            {#if i === 0 && s.clear && s.libraries.length > 1}<em>Best match</em>{/if}
            <span class="about">{p.about}</span>
            {#if p.installed}<span class="have">Installed: {p.installed}. {app.space?.pinned && app.lock ? 'This project is pinned to versions without it.' : ''}</span>{/if}
            {#if !p.fits}<span class="warn">Its author names only other boards, not {board}. It may still work.</span>{/if}</span>
        </label>
      {/each}
      <div class="tools">{#if picks[s.header]}<button class="key" onclick={() => (picks[s.header] = '')}>None of these</button>{/if}<button class="key" onclick={() => search(s.header)}>Search all libraries</button></div>
    </fieldset>
  {/each}
  {#if extra.length}<p>Installed with {chosen.length > 1 ? 'them' : 'it'}: {extra.map((d) => `${d.name} ${d.needed}${d.installed ? `, replaces ${d.installed}` : ''}`).join('; ')}</p>{/if}
  <div class="tools end">
    <button class="key main" disabled={busy || !chosen.length} onclick={install}>Install {chosen.length > 1 ? `${chosen.length} libraries` : (chosen[0]?.name ?? '')} and {mode === 'verify' ? 'check again' : mode === 'run' ? 'run' : 'upload'}</button>
    <button class="key" disabled={busy} title="Gets the newest list of libraries" onclick={refresh}>Refresh the list</button>
  </div>
{/if}

<style>
  p { max-width: 70ch; padding-bottom: 12px; color: var(--soft); line-height: 1.5; } .lead { padding-bottom: 18px; }
  fieldset { margin: 0 0 24px; padding: 0; border: 0; min-width: 0; } legend { padding: 0 0 8px; font: 600 15px var(--mono); }
  label { display: flex; gap: 12px; padding: 11px 12px; border-radius: 10px; line-height: 1.45; } label:hover { background: var(--lift); } label.on { background: var(--lift); }
  input { width: 16px; height: 16px; margin: 2px 0 0; flex: none; accent-color: var(--tint); }
  b { font-weight: 600; } label > span { min-width: 0; overflow-wrap: anywhere; } .dim { color: var(--dim); } em { margin-left: 6px; font-style: normal; color: var(--tint); }
  .about, .have, label .warn { display: block; } .about { color: var(--soft); } .have { color: var(--tint); } .warn { color: var(--warn); }
  .tools { display: flex; flex-wrap: wrap; gap: 6px; padding: 8px 0 0 12px; } .end { position: sticky; bottom: -30px; margin: 0 -26px -30px; padding: 12px 26px 24px; background: var(--card); } .end .key { height: 34px; padding: 0 14px; }
  button:disabled { opacity: .45; }
</style>
