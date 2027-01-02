<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { app, kindOf, type Mode } from '../lib/app.svelte';
  import { dither } from '../lib/dither';
  import { dark } from '../lib/look';
  import { clamp } from '../lib/spring';
  import Icon, { type IconName } from './Icon.svelte';

  let { run = $bindable() }: { run?: HTMLElement } = $props();
  const tiles = ['radar', 'plot', 'serial', 'pins'] as const;
  const more: [string, IconName, () => boolean, () => void][] = [
    ['Modules', 'panels', () => !!space?.open && space.views.some((v) => v.startsWith('ext:')), () => (app.bar = 'panels')],
    ['Memory', 'memory', () => app.isShown('memory'), () => app.show('memory', true)],
    ['Libraries and boards', 'packages', () => app.page === 'packages', () => (app.page = app.page === 'packages' ? null : 'packages')],
    ['Settings', 'settings', () => app.page === 'settings', () => (app.page = app.page === 'settings' ? null : 'settings')],
  ];
  const win = getCurrentWindow();
  let menu = $state(false);
  let haze: HTMLCanvasElement;
  let fill: HTMLCanvasElement;
  let height = $state(innerHeight);

  const space = $derived(app.space);
  const shown = $derived(space?.open ? space.views : []);
  const icon = (v: string): IconName => (kindOf(v).startsWith('ext:') ? 'panels' : (kindOf(v) as IconName));
  let naming = $state(false);
  let name = $state('');
  function create(e: Event) {
    e.preventDefault();
    void app.newFile(name.trim());
    [naming, name] = [false, ''];
  }

  $effect(() => {
    void app.worn;
    const shade = app.tint.map((c) => (dark ? c * 0.42 : 255 - (255 - c) * 0.45) | 0) as typeof app.tint;
    dither(haze, 228, Math.min(300, height * 0.4), shade, (x, y, _, w, h) =>
      0.62 * Math.max(0, 1 - Math.hypot((x / w - 0.5) * 0.7, 1 - y / h)) ** 2.2);
  });

  // The button fills up with dots while it works.
  $effect(() => {
    if (!app.phase) return;
    const rgb = app.tint;
    let edge = 0;
    let last = performance.now();
    let frame = requestAnimationFrame(function draw(now) {
      edge = Math.max(edge, edge + (app.progress - edge) * (1 - Math.exp(-(now - last) / 90)));
      last = now;
      dither(fill, run!.clientWidth, 40, rgb, (x, _y, _i, w) => clamp((edge * (w + 40) - x) / 40, 0, 1) * 0.8);
      frame = requestAnimationFrame(draw);
    });
    return () => {
      cancelAnimationFrame(frame);
      dither(fill, run!.clientWidth, 40, rgb, () => 0);
    };
  });

  function start(mode: Mode) {
    menu = false;
    void app.run(mode);
  }
</script>

<svelte:window bind:innerHeight={height} onpointerdown={(e) => { if (!(e.target as Element).closest('#runbox')) menu = false; }} onkeydown={(e) => { if (e.key === 'Escape') menu = false; }} />

<nav id="side" data-tauri-drag-region>
  <canvas id="haze" class="dots" bind:this={haze} aria-hidden="true"></canvas>
  <div id="win" data-tauri-drag-region>
    <button class="light close" aria-label="Close window" onclick={() => win.close()}></button>
    <button class="light low" aria-label="Minimise window" onclick={() => win.minimize()}></button>
    <button class="light full" aria-label="Maximise window" onclick={() => win.toggleMaximize()}></button>
    <button class="ic" aria-label="Hide sidebar" title="Hide sidebar (Ctrl+B)" onclick={() => app.side.to(0)}><Icon name="side" /></button>
  </div>

  <button id="addr" class={{ off: !app.board || app.board.away }} title="Choose a board" onclick={() => (app.bar = 'boards')}>
    <i></i><b>{app.board?.name ?? 'No board'}</b><span>{app.board ? (app.board.simulated ? '' : app.board.away ? 'Not connected' : app.board.port) : (space?.port ?? '')}</span>
  </button>

  <div id="runbox" class={{ busy: app.phase }}>
    <button id="run" bind:this={run} title="Compile, upload and open the live view (Ctrl+Enter)" disabled={!!app.phase} onclick={() => start('run')}>
      <canvas class="dots" bind:this={fill} aria-hidden="true"></canvas><span>{app.phase ?? 'Run'}</span>
    </button>
    <button id="more" aria-label="Run options" aria-expanded={menu} disabled={!!app.phase} onclick={() => (menu = !menu)}><Icon name="down" /></button>
    {#if menu}
      <div id="menu" class="pop">
        <button onclick={() => start('verify')}>Verify only</button>
        <button onclick={() => start('upload')}>Upload only</button>
        <p>{space?.live ? `After upload, opens ${app.title(space.live)}` : 'After upload, opens Serial'}</p>
      </div>
    {/if}
  </div>

  <div id="status" role="status">
    <p title={app.status}>{app.status}</p>
    {#if app.action && !app.phase}<button class="key" onclick={app.action.run}>{app.action.label}</button>{/if}
  </div>

  <div id="tiles">
    {#each tiles as v (v)}
      <button title={app.title(v)} aria-label={app.title(v)} aria-pressed={!app.page && shown.includes(v)} onclick={() => app.show(v, true)}><Icon name={v} /></button>
    {/each}
    {#each more as [name, icon, on, act] (name)}
      <button title={name} aria-label={name} aria-pressed={on()} onclick={act}><Icon name={icon} /></button>
    {/each}
  </div>

  {#key app.at}
    <div id="space">
      <h2><button id="sketch" title="{space?.sketch.folder}
Change the sketch or its folder" onclick={() => (app.bar = app.bar === 'sketches' ? null : 'sketches')}><Icon name="folder" /><span>{space?.sketch.name ?? ''}</span><Icon name="down" /></button></h2>
      {#each space?.sketch.files ?? [] as file (file.name)}
        <button class={["tab", { on: !app.page && !app.outside && space?.file === file.name }]} onclick={() => app.pickFile(file.name)}><Icon name="file" /><span>{file.name}</span>{#if app.marks.some((m) => m.error && m.file === file.name)}<i class="bad" title="Has an error"></i>{/if}</button>
      {/each}
      {#if naming}
        <!-- svelte-ignore a11y_autofocus -->
        <form onsubmit={create}><input bind:value={name} autofocus placeholder="motor.h" aria-label="Name of the new file" autocomplete="off" spellcheck="false" onblur={() => (naming = false)} onkeydown={(e) => { if (e.key === 'Escape') naming = false; }} /></form>
      {:else}<button class="tab" onclick={() => (naming = true)}><Icon name="plus" /><span>New file</span></button>{/if}
      <button class="tab" onclick={() => app.newSketch()}><Icon name="folder" /><span>New sketch</span></button>
      {#if app.parts.length > 1}<p class="note">These {app.parts.length} files are one program. Run uploads them together.</p>{/if}
      {#if shown.length}<hr />{/if}
      {#each shown as v (v)}
        <div class="tab on"><Icon name={icon(v)} /><span>{app.title(v)}</span><button class="ic" aria-label="Close {app.title(v)}" onclick={() => app.close(v)}><Icon name="close" /></button></div>
      {/each}
    </div>
  {/key}

  <div id="dock">
    <button class="ic" aria-label="Open a sketch" title="Open a sketch (Ctrl+O)" onclick={() => app.openSketch()}><Icon name="folder" /></button>
    <div>
      {#each app.spaces as s, i (s.sketch.folder)}
        <button class="dot" title={s.sketch.name} aria-label="Go to {s.sketch.name}" aria-pressed={i === app.at} onclick={() => app.go(i)}></button>
      {/each}
    </div>
    <button class="ic" aria-label="New sketch" title="New sketch (Ctrl+N)" onclick={() => app.newSketch()}><Icon name="plus" /></button>
  </div>
</nav>

<style>
  #side { position: fixed; inset: 0 auto 0 0; z-index: 5; width: var(--sw); padding: 10px 8px 8px 10px; display: flex; flex-direction: column; gap: 8px; transform: translateX(calc((var(--side) - 1) * var(--sw))); }
  #haze { position: absolute; left: 0; bottom: 0; z-index: -1; pointer-events: none; }
  #win { display: flex; align-items: center; gap: 8px; padding: 0 0 2px 4px; }
  #win .ic { margin-left: auto; }
  .light { position: relative; width: 12px; height: 12px; border-radius: 50%; background: rgb(var(--a) / .17); transition: background .15s; }
  .light::after { content: ''; position: absolute; inset: -6px -4px; }
  #win:hover .close { background: #ff5f57; } #win:hover .low { background: #febc2e; } #win:hover .full { background: #28c840; }
  #addr { display: flex; align-items: center; gap: 8px; height: 36px; padding: 0 11px; border-radius: 10px; background: var(--lift); text-align: left; white-space: nowrap; transition: background .15s; flex: none; }
  #addr:hover { background: rgb(var(--a) / .11); }
  #addr b { font-weight: 500; overflow: hidden; text-overflow: ellipsis; }
  #addr span { margin-left: auto; color: var(--soft); }
  #addr i { width: 7px; height: 7px; flex: none; border-radius: 50%; background: var(--tint); }
  #addr.off i { background: none; box-shadow: inset 0 0 0 1.5px var(--dim); }
  #runbox { position: relative; display: flex; height: 40px; flex: none; }
  #run { position: relative; flex: 1; overflow: hidden; border-radius: 10px 0 0 10px; background: var(--ink); color: var(--back); font-weight: 600; font-size: 14px; transition: background .3s, color .3s; }
  #run canvas { position: absolute; left: 0; top: 0; }
  #run span { position: relative; border-radius: 6px; padding: 3px 9px; }
  #more { width: 36px; border-radius: 0 10px 10px 0; background: var(--ink); color: var(--back); border-left: 1px solid rgb(from var(--back) r g b / .2); display: grid; place-items: center; transition: background .3s, color .3s; }
  .busy :is(#run, #more), .busy #run span { background: var(--pop); color: var(--ink); }
  #menu { position: absolute; z-index: 30; top: 46px; left: 0; right: 0; padding: 5px; }
  #menu button { display: block; width: 100%; text-align: left; padding: 9px 12px; border-radius: 8px; }
  #menu button:hover { background: var(--lift); }
  #menu p { padding: 9px 12px 7px; margin-top: 5px; color: var(--soft); border-top: 1px solid var(--line); }
  #status { flex: none; min-height: 36px; padding: 0 4px; color: var(--soft); font-size: 13px; line-height: 18px; user-select: text; }
  #status p { display: -webkit-box; -webkit-box-orient: vertical; line-clamp: 6; -webkit-line-clamp: 6; overflow: hidden; overflow-wrap: anywhere; }
  #status button { margin-top: 8px; color: var(--ink); }
  #tiles { display: grid; grid-template-columns: repeat(4, 1fr); gap: 6px; flex: none; }
  #tiles button { height: 44px; border-radius: 10px; background: var(--lift); display: grid; place-items: center; color: var(--soft); transition: background .15s, color .15s, box-shadow .2s; }
  #tiles button:hover { background: rgb(var(--a) / .11); }
  #tiles [aria-pressed='true'] { color: var(--ink); background: rgb(var(--a) / .13); box-shadow: inset 0 0 0 1px rgb(var(--a) / .18); }
  #space { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 2px; overflow: hidden auto; scrollbar-width: none; animation: arrive .38s var(--ease); }
  @keyframes arrive { from { transform: translateX(28px); opacity: 0; } }
  h2 { flex: none; font: inherit; }
  #sketch { display: flex; align-items: center; gap: 10px; width: 100%; height: 36px; padding: 0 9px; border-radius: 10px; text-align: left; color: var(--ink); font-weight: 500; transition: background .15s; }
  #sketch:hover { background: var(--lift); }
  #sketch span { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .note { flex: none; padding: 6px 9px; color: var(--soft); font-size: 12.5px; line-height: 17px; }
  .tab { display: flex; flex: none; align-items: center; gap: 10px; height: 36px; width: 100%; padding: 0 6px 0 9px; border-radius: 10px; text-align: left; color: var(--soft); transition: background .15s, color .15s; }
  .tab:hover { background: var(--lift); }
  .tab.on { background: var(--lifted); color: var(--ink); box-shadow: 0 1px 3px #0004; }
  .tab span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .bad { flex: none; width: 7px; height: 7px; margin: 0 5px 0 auto; border-radius: 50%; background: var(--err); }
  .tab .ic { margin-left: auto; width: 24px; height: 24px; }
  form { flex: none; } form input { width: 100%; height: 36px; padding: 0 12px; border: 0; outline: 0; border-radius: 10px; background: var(--lift); color: var(--ink); font: inherit; box-shadow: 0 0 0 1px var(--tint) inset; }
  hr { flex: none; width: calc(100% - 16px); height: 1px; border: 0; background: var(--line); margin: 7px 8px; }
  #dock { display: flex; align-items: center; justify-content: space-between; flex: none; padding: 3px; border-radius: 11px; background: rgb(from var(--back) r g b / .8); }
  #dock div { display: flex; overflow: auto hidden; scrollbar-width: none; }
  .dot { width: 26px; height: 30px; flex: none; display: grid; place-items: center; }
  .dot::before { content: ''; width: 8px; height: 8px; border-radius: 8px; background: rgb(var(--a) / .27); transition: width .35s var(--ease), background .3s; }
  .dot[aria-pressed='true']::before { width: 18px; background: var(--tint); }
</style>
