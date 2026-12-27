<script lang="ts">
  import { app, TOOLS, type Bar, type Tool } from '../lib/app.svelte';
  import { backend, type Build } from '../lib/backend';
  import Icon, { type IconName } from './Icon.svelte';

  interface Item { label: string; icon: IconName; hint?: string; run: () => unknown; next?: Bar }

  let query = $state('');
  let pick = $state(0);
  let builds = $state.raw<Build[] | null>(null);
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLElement>();

  const ASK: Record<Bar, string> = {
    commands: 'Run, open a tool or a sketch', boards: 'Choose a board', kinds: `What kind of board is this?`, builds: 'Go back to an earlier upload',
  };

  const items = $derived.by((): Item[] => {
    switch (app.bar) {
      case 'boards':
        return app.boards.map((b) => ({ label: b.name, icon: 'board', hint: b.simulated ? 'No hardware needed' : b.port, run: () => app.useBoard(b) }));
      case 'kinds':
        return app.known.map(([fqbn, name]) => ({ label: name, icon: 'board', hint: fqbn === app.board?.fqbn ? 'Current' : '', run: () => app.setKind(fqbn) }));
      case 'builds':
        return (builds ?? []).filter((b) => b.board === `${app.board?.fqbn}@${app.board?.port}`).reverse().map((b, i) => ({
          label: new Date(b.time * 1000).toLocaleString(), icon: 'back', hint: i ? '' : 'Latest', run: () => app.rollBack(b.id),
        }));
      default: {
        const tools = (Object.keys(TOOLS) as Tool[]).filter((t) => t !== 'output' || app.output);
        return [
          { label: 'Run', icon: 'run', hint: 'Ctrl+Enter', run: () => app.run() },
          { label: 'Verify only', icon: 'check', run: () => app.run('verify') },
          { label: 'Upload only', icon: 'run', run: () => app.run('upload') },
          ...tools.map((t): Item => ({ label: `Open ${TOOLS[t]}`, icon: t, run: () => app.show(t) })),
          { label: 'Open a sketch', icon: 'folder', hint: 'Ctrl+O', run: () => app.openSketch() },
          { label: 'New sketch', icon: 'plus', hint: 'Ctrl+N', run: () => app.newSketch() },
          { label: 'Open the radar example', icon: 'radar', run: () => app.openExample() },
          ...app.spaces.map((s, i): Item => ({ label: `Go to ${s.sketch.name}`, icon: 'file', hint: i === app.at ? 'Current' : '', run: () => app.go(i) })).filter((_, i) => i !== app.at),
          { label: 'Choose a board', icon: 'board', run: () => {}, next: 'boards' },
          ...(app.board && !app.board.simulated ? [{ label: 'Change the board type', icon: 'board', run: () => {}, next: 'kinds' } satisfies Item] : []),
          ...(app.board && !app.board.simulated ? [{ label: 'Go back to an earlier upload', icon: 'back', run: () => {}, next: 'builds' } satisfies Item] : []),
          ...(app.connected ? [{ label: 'Disconnect', icon: 'close', hint: 'Frees the port', run: () => { app.release(); app.close(); app.say('Disconnected. Other programs can use the port.'); } } satisfies Item] : []),
          { label: 'Toggle sidebar', icon: 'side', hint: 'Ctrl+B', run: () => app.side.to(1 - app.side.target) },
          { label: app.reduced ? 'Turn animation on' : 'Reduce animation', icon: 'plot', run: () => app.setReduced(!app.reduced) },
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
    if (app.bar === 'builds' && app.space) {
      builds = null;
      backend.builds(app.space.sketch.folder).then((b) => (builds = b)).catch((e) => { app.fail(e); app.bar = null; });
    }
  });
  $effect(() => {
    list?.querySelector(`[data-i="${pick}"]`)?.scrollIntoView({ block: 'nearest' });
  });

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
    } else if (e.key === 'Enter' && !e.ctrlKey) choose(hits[pick]);
    else if (e.key === 'Escape') app.bar = null;
  }

  const empty = $derived(app.bar === 'builds' ? (builds ? 'Nothing has been uploaded to this board from this sketch yet.' : 'Looking…') : 'Nothing matches. Try “run” or “open”.');
</script>

<svelte:window onpointerdown={(e) => { if (app.bar && !(e.target as Element).closest('#cmd, #addr')) app.bar = null; }} />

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
  #list { border-top: 1px solid var(--line); padding-top: 6px; max-height: 44vh; overflow: auto; scrollbar-width: thin; scrollbar-color: #ffffff2b transparent; }
  button { display: flex; align-items: center; gap: 12px; width: 100%; height: 42px; padding: 0 12px; border-radius: 9px; font-size: 14.5px; text-align: left; }
  [aria-selected='true'] { background: #ffffff1a; }
  span { margin-left: auto; color: var(--soft); font-size: 13px; }
  p { padding: 12px; color: var(--soft); }
</style>
