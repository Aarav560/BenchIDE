<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import { app } from '../lib/app.svelte';
  import { MAKERS } from '../lib/makers';
  import { backend, type Change, type Example, type Package } from '../lib/backend';
  import Icon from './Icon.svelte';

  type Kind = 'libraries' | 'boards' | 'examples' | 'panels';
  const KINDS: [Kind, string][] = [['libraries', 'Libraries'], ['boards', 'Boards'], ['examples', 'Examples'], ['panels', 'Modules']];
  let kind = $state<Kind>('libraries');
  let words = $state('');
  let found = $state.raw<Package[]>([]);
  let examples = $state.raw<Example[]>([]);
  let brought = $state.raw<[string, string][]>([]);
  let looking = $state(false);
  let trouble = $state('');
  let more = $state(0);
  let versions = $state<Record<string, string>>({});
  let input: HTMLInputElement;
  $effect(() => input.focus());

  const query = $derived(words.trim());
  /** An address in the search box is not searched for. */
  const link = $derived(/^(https?|git|ssh):\/\/\S+$|^git@\S+$/.test(query) ? query : null);
  const isList = $derived(!!link && /\.json([?#].*)?$/.test(link));
  const here = $derived(app.fqbn ?? '');

  $effect(() => {
    void app.installed;
    const [k, w, board] = [kind, query, here];
    if (link || k === 'panels') return;
    let stale = false;
    looking = true;
    // Two letters would match half of the index.
    const wait = setTimeout(async () => {
      try {
        const [list, all] = k === 'examples' ? [[], await backend.examples(board)] : [await (k === 'boards' ? backend.boardPackages(w) : backend.libraries(w, board)), []];
        if (!stale) [found, examples, trouble, more] = [list, all, '', 0];
      } catch (e) {
        if (!stale) [found, examples, trouble] = [[], [], (e as { message?: string }).message ?? String(e)];
      }
      if (!stale) looking = false;
    }, w ? 220 : 0);
    return () => { stale = true; clearTimeout(wait); };
  });
  $effect(() => {
    void app.installed;
    if (kind === 'panels') void backend.libraryPanels().then((p) => (brought = p), () => (brought = []));
  });

  const has = (...text: string[]) => text.join(' ').toLowerCase().includes(query.toLowerCase());
  const shownExamples = $derived(examples.filter((e) => has(e.library, e.name)));
  const groups = $derived(Object.entries(Object.groupBy(shownExamples, (e) => e.library || 'Built in')));
  const shownPanels = $derived(app.panels.filter((p) => has(p.name, p.about)));
  const size = (n: number) => (n > 1e6 ? `${(n / 1e6).toFixed(0)} MB` : `${Math.max(1, Math.round(n / 1e3))} KB`);

  async function change(what: Change, done: string) {
    if (await app.task('Installing', (on) => backend.change(what, on))) {
      app.installed++;
      app.say(app.space?.pinned && app.lock ? `${done} This project keeps its pinned versions until you pin it again.` : done);
      return true;
    }
    return false;
  }

  async function install(p: Package) {
    const version = versions[p.id] ?? p.versions[0] ?? '';
    if (kind === 'libraries') {
      let needs: Awaited<ReturnType<typeof backend.dependencies>> = [];
      try {
        needs = (await backend.dependencies(p.id, version)).filter((d) => d.name !== p.id && d.installed !== d.needed);
      } catch (e) {
        return app.fail(e);
      }
      const lines = needs.map((d) => `${d.name} ${d.needed}${d.installed ? `, replaces ${d.installed}` : ''}`);
      if (needs.length || !p.fits) {
        const yes = await app.ask({
          title: `Install ${p.name} ${version}?`, choices: ['Install', 'Cancel'], detail: lines.join('\n') || undefined,
          text: [p.fits ? '' : `Its author does not list ${app.board?.name ?? 'your board'} as supported. It may not compile.`, lines.length ? 'These are installed with it:' : ''].filter(Boolean).join('\n'),
        });
        if (yes !== 'Install') return;
      }
    }
    if (!(await change({ do: kind === 'boards' ? 'addBoards' : 'addLibrary', id: p.id, version }, `${p.name} ${version} is installed.`))) return;
    if (kind === 'boards') return app.say(`${p.name} is installed. Its boards can be chosen now, and Pins shows a map of each.`, { label: 'Choose a board', run: () => (app.bar = 'boards') });
    if (kind !== 'libraries') return;
    const panel = (await backend.libraryPanels().catch(() => [])).find(([name]) => name === p.name || name === p.id);
    if (panel) app.say(`${p.name} is installed. It brings a module.`, { label: 'Add the module', run: () => void app.addPanelFrom(panel[1]) });
  }
  async function remove(p: Package) {
    const yes = await app.ask({ title: `Remove ${p.name}?`, text: kind === 'boards' ? 'Sketches for these boards can no longer be compiled.' : 'Sketches that use this library can no longer be compiled.', choices: ['Remove', 'Cancel'] });
    if (yes === 'Remove') await change({ do: kind === 'boards' ? 'removeBoards' : 'removeLibrary', id: p.id }, `${p.name} was removed.`);
  }
  async function from(source: string) {
    const yes = await app.ask({ title: 'Install a library from outside the index?', text: 'It becomes part of your programs. Nobody has checked it.', detail: source, choices: ['Install', 'Cancel'] });
    if (yes === 'Install' && (await change({ do: 'addFrom', source }, 'The library is installed.'))) words = '';
  }
  async function pick(folder: boolean) {
    const path = await open(folder ? { title: 'Add a library from its folder', directory: true } : { title: 'Add a library', filters: [{ name: 'Library', extensions: ['zip'] }] });
    if (path) await from(path);
  }
  async function addList(url: string, find = '') {
    if (!(await app.task('Adding', () => backend.addList(url)))) return;
    app.boardLists = [...app.boardLists, url];
    app.installed++;
    [kind, words] = ['boards', find];
    app.say(find ? 'The list was added. Install the package you need.' : 'The list of boards was added.');
  }
  const refresh = () => change({ do: 'update' }, 'The indexes are up to date.');
  const busy = $derived(!!app.phase);
  const makers = $derived(MAKERS.filter((m) => !app.boardLists.includes(m.url) && has(m.name, m.about)));
</script>

<header><h1>Libraries and boards</h1><button class="ic" aria-label="Close libraries and boards" onclick={() => (app.page = null)}><Icon name="close" /></button></header>

<div class="pins">
  {#if app.lock && app.space?.pinned}
    <p>“{app.space.sketch.name}” is pinned to {app.versions(app.lock)}.</p>
    <button class="key" disabled={busy} onclick={() => app.pin()}>Pin the installed versions</button><button class="key" disabled={busy} onclick={() => app.unpin()}>Unpin</button>
  {:else if app.lock}
    <p>“{app.space?.sketch.name}” asks for {app.versions(app.lock)}. Builds use the installed versions.</p>
    <button class="key main" disabled={busy} onclick={() => app.restore()}>Use the pinned versions</button><button class="key" disabled={busy} onclick={() => app.pin()}>Pin the installed ones</button>
  {:else}
    <p>Pin “{app.space?.sketch.name}” to keep it building the same way, even when libraries change.</p>
    <button class="key" disabled={busy || !app.fqbn} onclick={() => app.pin()}>Pin versions</button>
  {/if}
</div>

<input class="search" bind:this={input} bind:value={words} type="search" placeholder={`Search ${kind === 'panels' ? 'modules' : kind}${kind === 'libraries' ? ', or paste a Git link' : kind === 'boards' ? ', or paste the address of a list' : ''}`} aria-label="Search" autocomplete="off" spellcheck="false" />
<div class="tools">
  <div role="group" aria-label="What to look for">{#each KINDS as [id, name] (id)}<button class="key" aria-pressed={kind === id} onclick={() => (kind = id)}>{name}</button>{/each}</div>
  {#if kind === 'libraries'}<button class="key" disabled={busy} onclick={() => pick(false)}>From a zip</button><button class="key" disabled={busy} onclick={() => pick(true)}>From a folder</button>
  {:else if kind === 'panels'}<button class="key" onclick={() => app.addPanel(false)}>From a zip</button><button class="key" onclick={() => app.addPanel(true)}>From a folder</button><button class="key" onclick={() => app.makeModule()}>New module</button>{/if}
  {#if kind === 'libraries' || kind === 'boards'}<button class="key" disabled={busy} title="Look for new versions" onclick={refresh}>Refresh</button>{/if}
</div>

{#if link}
  <div class="row"><div><b>{link}</b><p>{isList ? 'A list of boards.' : 'A library in a Git repository. Add #name for a branch or a version.'}</p></div>
    <button class="key main" disabled={busy} onclick={() => (isList ? addList(link) : from(link))}>{isList ? 'Add this list' : 'Install'}</button></div>
{:else if kind === 'panels'}
  {#each shownPanels as p (p.id)}
    <div class="row"><div><b>{p.name}</b><p>{p.about}</p>
      {#if !p.built_in}<p class="dim">{p.folder} {p.permissions.length ? `Asks for: ${p.permissions.map((x) => ({ send: 'sending to the board', map: 'loading maps' })[x] ?? x).join(', ')}.` : ''}</p>{/if}</div>
      <button class="key" onclick={() => app.show(`ext:${p.id}`)}>Open</button>{#if !p.built_in}{#if p.pieces?.length}<button class="key" onclick={() => app.makeModule(p)}>Change</button>{/if}<button class="key" onclick={() => app.removePanel(p.id)}>Remove</button>{/if}</div>
  {/each}
  {#each brought.filter(([name]) => has(name)) as [name, folder] (folder)}
    <div class="row"><div><b>{name}</b><p>This library brings a module. It runs only if you add it.</p></div><button class="key" onclick={() => app.addPanelFrom(folder)}>Add</button></div>
  {/each}
{:else if kind === 'examples'}
  {#each groups as [library, list] (library)}
    <h2>{library}</h2>
    <div class="examples">{#each list ?? [] as e (e.path)}<button onclick={() => app.openExample(e.path)}><Icon name="file" />{e.name}</button>{/each}</div>
  {:else}<p class="none">{looking ? 'Looking…' : trouble || (query ? 'No example matches.' : 'No examples. They come with boards and libraries.')}</p>{/each}
{:else}
  {#each found.slice(0, 40 + more) as p (p.id)}
    {const wanted = $derived(versions[p.id] ?? p.versions[0])}
    <div class="row">
      <div><b>{p.name}</b> <span class="dim">{p.author}</span><p>{p.about}</p>
        {#if p.installed}<p class="have">Installed: {p.installed}</p>{/if}
        {#if kind === 'libraries' && !p.fits}<p class="warn">Not made for {app.board?.name ?? 'this board'}</p>{/if}</div>
      {#if p.versions.length}<select value={wanted} aria-label="Version of {p.name}" onchange={(e) => (versions[p.id] = e.currentTarget.value)}>{#each p.versions as v (v)}<option>{v}</option>{/each}</select>{/if}
      {#if wanted && wanted !== p.installed}<button class="key" disabled={busy} title={p.size ? size(p.size) : ''} onclick={() => install(p)}>{p.installed ? 'Change' : 'Install'}</button>{/if}
      {#if p.installed}<button class="key" disabled={busy} onclick={() => remove(p)}>Remove</button>{/if}
    </div>
  {:else}<p class="none">{looking ? 'Looking…' : trouble || (query ? (kind === 'boards' && makers.length ? 'Nothing in your lists matches.' : 'Nothing matches. Refresh gets the newest index.') : 'Nothing is installed yet. Search to find something.')}</p>{/each}
  {#if kind === 'boards' && makers.length}
    <h2>More boards</h2>
    {#each makers as m (m.url)}<div class="row"><div><b>{m.name}</b><p>{m.about}</p></div><button class="key" disabled={busy} title={m.url} onclick={() => addList(m.url, m.find)}>Add</button></div>{/each}
  {/if}
  {#if found.length > 40 + more}<button class="key" onclick={() => (more += 80)}>Show more</button>{/if}
{/if}

<style>
  .pins { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding-bottom: 16px; } .pins p { flex: 1 1 300px; color: var(--soft); }
  .search { width: 100%; height: 46px; padding: 0 14px; border: 0; border-radius: 11px; background: var(--lift); color: var(--ink); font: 400 16px var(--ui); } .search::placeholder { color: var(--dim); }
  .tools { display: flex; flex-wrap: wrap; gap: 6px; padding: 10px 0 12px; } .tools div { display: flex; gap: 6px; margin-right: auto; }
  .row { display: flex; align-items: center; gap: 6px; padding: 13px 0; border-bottom: 1px solid var(--line); } .row div { flex: 1; overflow-wrap: anywhere; user-select: text; padding-right: 12px; }
  b { font-weight: 600; } p { color: var(--soft); margin-top: 2px; line-height: 1.45; } .dim { color: var(--dim); } .have { color: var(--tint); } .warn { color: var(--warn); }
  select { max-width: 110px; } .none { padding: 26px 0; }
  h2 { padding: 16px 0 8px; font-size: 13.5px; font-weight: 500; color: var(--soft); }
  .examples { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: 4px; } .examples button { display: flex; align-items: center; gap: 9px; height: 36px; padding: 0 9px; border-radius: 9px; text-align: left; } .examples button:hover { background: var(--lift); }
  button:disabled { opacity: .45; }
</style>
