<script lang="ts">
  import { app, portOf, VIEWS, type Bar } from '../lib/app.svelte';
  import { backend, type Build } from '../lib/backend';
  import Icon, { type IconName } from './Icon.svelte';

  interface Item { label: string; icon: IconName; hint?: string; run: () => unknown; next?: Bar }

  let query = $state('');
  let pick = $state(0);
  let builds = $state.raw<Build[] | null>(null);
  let all = $state.raw<[string, string][]>([]);
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLElement>();

  const ASK: Record<Bar, string> = {
    commands: 'Run, open a tool or a sketch', boards: 'Choose a board', kinds: `What kind of board is this?`, builds: 'Go back to an earlier upload', panels: 'Open a module', sketches: 'Go to a sketch, or make one',
  };

  const items = $derived.by((): Item[] => {
    switch (app.bar) {
      case 'boards':
        return [
          ...app.boards.map((b): Item => ({ label: b.name, icon: 'board', hint: b.simulated ? 'No hardware needed' : b.port, run: () => app.useBoard(b) })),
          { label: 'My board is plugged in but not listed', icon: 'board', run: () => app.helpFind() },
          ...(all.length ? all : app.known).map(([fqbn, name]): Item => ({ label: name, icon: 'board', hint: 'Not connected', run: () => app.useAway(fqbn, name) })),
        ];
      case 'kinds':
        return (all.length ? all : app.known).map(([fqbn, name]) => ({ label: name, icon: 'board', hint: fqbn === app.board?.fqbn ? 'Current' : '', run: () => app.setKind(fqbn) }));
      case 'builds':
        return (builds ?? []).filter((b) => b.board === `${app.board?.fqbn}@${app.board?.port}`).reverse().map((b, i) => ({
          label: new Date(b.time * 1000).toLocaleString(), icon: 'back', hint: i ? '' : 'Latest', run: () => app.rollBack(b.id),
        }));
      case 'sketches': {
        const s = app.space;
        return [
          ...app.spaces.map((o, i): Item => ({ label: o.sketch.name, icon: 'folder', hint: i === app.at ? 'Current' : o.sketch.folder, run: () => app.go(i) })),
          { label: 'New sketch', icon: 'plus', hint: 'You choose the folder', run: () => app.newSketch() },
          { label: 'Open a sketch from another folder', icon: 'folder', hint: 'Ctrl+O', run: () => app.openSketch() },
          ...(s?.sketch.files ?? []).slice(1).filter((f) => /^[^/]+\.ino$/i.test(f.name)).map((f): Item => ({ label: `Make ${f.name} its own sketch`, icon: 'file', hint: 'Takes it out of this one', run: () => app.splitFile(f.name) })),
          { label: `Copy ${s?.sketch.name} to another folder`, icon: 'folder', hint: 'And work there', run: () => app.copyElsewhere() },
          { label: `Remove ${s?.sketch.name} from the sidebar`, icon: 'close', hint: 'Keeps its files', run: () => app.forget() },
        ];
      }
      case 'panels':
        return [
          ...app.panels.map((p): Item => ({ label: p.name, icon: 'panels', hint: app.isShown(`ext:${p.id}`) ? 'Open' : '', run: () => app.show(`ext:${p.id}`) })),
          { label: 'Browse example modules', icon: 'packages', run: () => app.browseModules() },
          { label: 'Add a module from a zip', icon: 'plus', run: () => app.addPanel(false) },
          { label: 'Add a module from a folder', icon: 'folder', run: () => app.addPanel(true) },
          { label: 'Create a new module', icon: 'plus', run: () => app.makeModule() },
        ];
      default: {
        const views = Object.keys(VIEWS).filter((t) => t !== 'output' || app.output) as IconName[];
        const board = app.board && !app.board.simulated && !app.board.away ? app.board : null;
        // Other boards can be watched beside the one of this sketch.
        const others = app.boards.filter((o) => o.port !== app.space?.port);
        return [
          { label: 'Run', icon: 'run', hint: 'Ctrl+Enter', run: () => app.run() },
          { label: 'Verify only', icon: 'check', run: () => app.run('verify') },
          { label: 'Upload only', icon: 'run', run: () => app.run('upload') },
          ...views.map((t): Item => ({ label: `Open ${VIEWS[t]}`, icon: t, run: () => app.show(t) })),
          { label: 'Open a module', icon: 'panels', run: () => {}, next: 'panels' },
          { label: 'Create a new module', icon: 'panels', run: () => app.makeModule() },
          ...others.map((o): Item => ({ label: `Open Serial of ${o.port} as well`, icon: 'serial', hint: o.name, run: () => app.show(`serial@${o.port}`) })),
          { label: 'Sketches and their folders', icon: 'folder', run: () => {}, next: 'sketches' },
          { label: 'Open a sketch', icon: 'folder', hint: 'Ctrl+O', run: () => app.openSketch() },
          { label: 'New sketch', icon: 'plus', hint: 'Ctrl+N', run: () => app.newSketch() },
          { label: 'Open the radar example', icon: 'radar', run: () => app.openExample() },
          { label: 'Libraries and boards', icon: 'packages', run: () => (app.page = 'packages') },
          { label: 'Find missing libraries', icon: 'packages', hint: 'Scans this sketch', run: () => app.scan() },
          { label: 'Settings', icon: 'settings', hint: 'Ctrl+,', run: () => (app.page = 'settings') },
          { label: 'Colours and fonts', icon: 'settings', run: () => (app.page = 'settings') },
          { label: 'Format the code', icon: 'output', hint: 'Ctrl+T', run: () => app.format() },
          ...app.spaces.map((s, i): Item => ({ label: `Go to ${s.sketch.name}`, icon: 'file', hint: i === app.at ? 'Current' : '', run: () => app.go(i) })).filter((_, i) => i !== app.at),
          { label: 'Choose a board', icon: 'board', run: () => {}, next: 'boards' },
          ...(board ? [
            { label: 'Change the board type', icon: 'board', run: () => {}, next: 'kinds' }, { label: 'Go back to an earlier upload', icon: 'back', run: () => {}, next: 'builds' },
            { label: 'Upload with a programmer', icon: 'run', hint: app.space?.programmer, run: () => app.uploadWithProgrammer() },
            { label: 'Burn the bootloader', icon: 'board', hint: 'Asks first', run: () => app.burnBootloader() },
          ] satisfies Item[] : []),
          { label: 'Export the compiled program', icon: 'folder', run: () => app.exportProgram() },
          { label: 'Play a recording', icon: 'plot', run: () => app.replay() },
          ...(app.wire.connected ? [{ label: 'Disconnect', icon: 'close', hint: 'Frees the port', run: disconnect } satisfies Item] : []),
          { label: 'Toggle sidebar', icon: 'side', hint: 'Ctrl+B', run: () => app.side.to(1 - app.side.target) },
          { label: app.prefs.reduced ? 'Turn animation on' : 'Reduce animation', icon: 'plot', run: () => app.setPreferences({ reduced: !app.prefs.reduced }) },
          { label: 'Licences', icon: 'file', run: () => (app.page = 'licences') },
          { label: 'Uninstall BenchIDE', icon: 'close', hint: 'Asks first', run: () => (app.page = 'settings') },
          { label: 'Remove this sketch from the sidebar', icon: 'close', hint: 'Keeps its files', run: () => app.forget() },
        ];
      }
    }
  });
  const hits = $derived(items.filter((i) => i.label.toLowerCase().includes(query.toLowerCase())));

  $effect(() => {
    if (!app.bar) return;
    query = '';
    pick = 0;
    input?.focus();
    if (app.bar === 'kinds' || app.bar === 'boards') void app.allBoards().then((b) => (all = b));
    if (app.bar === 'builds' && app.space) {
      builds = null;
      backend.builds(app.space.sketch.folder).then((b) => (builds = b)).catch((e) => { app.fail(e); app.bar = null; });
    }
  });
  $effect(() => {
    list?.querySelector(`[data-i="${pick}"]`)?.scrollIntoView({ block: 'nearest' });
  });

  function disconnect() {
    const s = app.space;
    if (!s?.port) return;
    app.release(s.port);
    for (const v of s.views.slice()) if (!portOf(v) && !['pins', 'memory', 'output'].includes(v)) app.close(v);
    app.say('Disconnected. Other programs can use the port.');
  }

  function choose(item: Item | undefined) {
    if (!item) return;
    app.bar = item.next ?? null;
    void item.run();
  }

  function keys(e: KeyboardEvent) {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) {
      e.preventDefault();
      pick = (pick + step + hits.length) % (hits.length || 1);
    } else if (e.key === 'Enter' && !e.ctrlKey) {
      // Or the same key press would also answer a question that opens now.
      e.preventDefault();
      choose(hits[pick]);
    }
    else if (e.key === 'Escape') app.bar = null;
  }

  const empty = $derived(app.bar === 'builds' ? (builds ? 'Nothing has been uploaded to this board from this sketch yet.' : 'Looking…') : 'Nothing matches. Try “run” or “open”.');
</script>

<svelte:window onpointerdown={(e) => { if (app.bar && !(e.target as Element).closest('#cmd, #addr, #sketch')) app.bar = null; }} />

{#if app.bar}
  <div id="cmd" class="pop" role="dialog" aria-label={ASK[app.bar]}>
    <input bind:this={input} bind:value={query} oninput={() => (pick = 0)} onkeydown={keys} placeholder={ASK[app.bar]} autocomplete="off" spellcheck="false" aria-label={ASK[app.bar]} />
    <div id="list" role="listbox" bind:this={list}>
      {#each hits as item, i (item.label + i)}
        <button role="option" data-i={i} aria-selected={i === pick} onpointermove={() => (pick = i)} onclick={() => choose(item)}><Icon name={item.icon} />{item.label}{#if item.hint}<span>{item.hint}</span>{/if}</button>
      {:else}<p>{empty}</p>{/each}
    </div>
  </div>
{/if}

<style>
  #cmd { position: fixed; z-index: 40; left: 50%; top: 18%; width: min(560px, calc(100vw - 32px)); margin-left: calc(min(560px, 100vw - 32px) / -2); padding: 7px; border-radius: 15px; }
  input { width: 100%; height: 46px; border: 0; outline: 0; background: none; color: var(--ink); font: 400 18px var(--ui); padding: 0 12px; }
  input::placeholder { color: var(--dim); }
  #list { border-top: 1px solid var(--line); padding-top: 6px; max-height: 44vh; overflow: auto; scrollbar-width: thin; scrollbar-color: rgb(var(--a) / .17) transparent; }
  button { display: flex; align-items: center; gap: 12px; width: 100%; height: 42px; padding: 0 12px; border-radius: 9px; font-size: 14.5px; text-align: left; }
  [aria-selected='true'] { background: rgb(var(--a) / .1); }
  button { white-space: nowrap; }
  span { margin-left: auto; color: var(--soft); font-size: 13px; overflow: hidden; text-overflow: ellipsis; }
  p { padding: 12px; color: var(--soft); }
</style>
