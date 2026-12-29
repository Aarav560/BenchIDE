<script lang="ts">
  import { onMount } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { app } from '../lib/app.svelte';
  import { dither } from '../lib/dither';
  import { Spring, clamp } from '../lib/spring';
  import { answer, forget } from '../lib/assistant';
  import { backend } from '../lib/backend';
  import { serve } from '../lib/pops.svelte';
  import Ask from './Ask.svelte';
  import CommandBar from './CommandBar.svelte';
  import Editor from './Editor.svelte';
  import Packages from './Packages.svelte';
  import Creator from './Creator.svelte';
  import Licences from './Licences.svelte';
  import Missing from './Missing.svelte';
  import Panel from './Panel.svelte';
  import Settings from './Settings.svelte';
  import Sidebar from './Sidebar.svelte';

  let run = $state<HTMLElement>();
  let panel = $state<HTMLElement>();
  let stage: HTMLElement;
  let ghost: HTMLElement;
  let dots: HTMLCanvasElement;
  let morphing = $state(false);
  let peeking = false;

  $effect(() => document.documentElement.style.setProperty('--tint', `rgb(${app.tint})`));
  $effect(serve);
  $effect(() => {
    void app.installed;
    let still = true;
    void app.lookUpPins(app.fqbn, () => still);
    return () => (still = false);
  });
  $effect(() => {
    if (!app.prefs.assistant) return;
    backend.openAssistant((call) => void answer(call)).catch((e) => app.fail(e));
    return () => {
      forget();
      backend.closeAssistant().catch(() => {});
    };
  });

  /** The filled button itself travels to the panel's place and becomes it. */
  app.morph = async () => {
    if (app.prefs.reduced || app.side.x < 0.5 || !run || !panel) return app.open.to(1);
    const root = document.documentElement.style;
    const from = run.getBoundingClientRect();
    root.setProperty('--open', '1');
    const to = panel.getBoundingClientRect();
    root.setProperty('--open', String(app.open.x));
    morphing = true;
    ghost.style.opacity = '1';
    app.open.to(1);
    const rgb = app.tint;
    await new Promise<void>((done) => {
      let landed = false;
      new Spring(0, (x) => {
        const at = (k: 'left' | 'top' | 'width' | 'height') => Math.max(0, from[k] + (to[k] - from[k]) * x);
        const [w, h] = [at('width'), at('height')];
        Object.assign(ghost.style, { left: `${at('left')}px`, top: `${at('top')}px`, width: `${w}px`, height: `${h}px` });
        const thin = 1 - clamp(x, 0, 1);
        dither(dots, w, h, rgb, (cx, cy, _, cw, ch) => clamp(thin * 1.15 - 0.35 * Math.hypot(cx / cw - 0.5, cy / ch - 0.5), 0, 1));
        if (x > 0.92 && !landed) {
          landed = true;
          morphing = false;
          ghost.style.opacity = '0';
          setTimeout(done, 280);
        }
      }, 120, 20).to(1);
    });
    ghost.style.width = '0';
  };

  function drag(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    const box = stage.getBoundingClientRect();
    el.setPointerCapture(e.pointerId);
    el.onpointermove = (m) => app.split.to(clamp((m.clientX - box.left) / box.width, 0.3, 0.7));
    el.onpointerup = el.onpointercancel = () => {
      el.onpointermove = null;
      if (Math.abs(0.5 - app.split.target) < 0.05) app.split.to(0.5);
      app.remember();
    };
  }

  function nudge(e: KeyboardEvent) {
    const step = { ArrowLeft: -0.05, ArrowRight: 0.05 }[e.key];
    if (step) app.split.to(clamp(app.split.target + step, 0.3, 0.7));
  }

  function keys(e: KeyboardEvent) {
    if (e.key === 'Escape' && app.page && !app.bar && !app.questions.length) return void (app.page = null);
    if (!(e.ctrlKey || e.metaKey) || e.altKey || app.questions.length) return;
    const act: Record<string, () => unknown> = {
      k: () => (app.bar = app.bar ? null : 'commands'),
      b: () => { app.side.to(1 - app.side.target); app.remember(); },
      s: async () => { if (await app.saveAll()) app.say('Saved.'); },
      o: () => app.openSketch(),
      n: () => app.newSketch(),
      enter: () => app.run(),
      t: () => app.format(),
      ',': () => (app.page = app.page === 'settings' ? null : 'settings'),
    };
    const found = act[e.key.toLowerCase()];
    if (!found) return;
    e.preventDefault();
    e.stopPropagation();
    void found();
  }

  function peek(on: boolean) {
    if (on ? app.side.target : !peeking) return;
    peeking = on;
    app.side.to(on ? 1 : 0);
  }

  onMount(() => {
    app.start().catch((e) => app.fail(e));
    const leave = getCurrentWindow().onCloseRequested(async (e) => {
      // Closing is refused only when text would be lost.
      if (!(await app.saveAll())) e.preventDefault();
    });
    return () => void leave.then((off) => off());
  });
</script>

<svelte:window onkeydowncapture={keys} onfocus={() => app.lookAgain()} />
<svelte:document onpointerleave={() => peek(false)} />

<div id="edge" onpointerenter={() => peek(true)} aria-hidden="true"></div>
<Sidebar bind:run />
<div id="bar" data-tauri-drag-region></div>
<main id="stage" bind:this={stage} class={{ morphing }} onpointerenter={() => peek(false)}>
  <div class="card" id="edcard"><Editor /></div>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
  <div id="split" role="separator" aria-label="Resize the editor" aria-orientation="vertical" tabindex="0" onpointerdown={drag} onkeydown={nudge}></div>
  <div id="panel" bind:this={panel} inert={!app.space?.open}><Panel /></div>
  {#if app.page}<div class="card scroll" id="page">{#if app.page === 'settings'}<Settings />{:else if app.page === 'creator'}{#key app.making}<Creator />{/key}{:else if app.page === 'missing'}{#key app.absent}<Missing />{/key}{:else if app.page === 'licences'}<Licences />{:else}<Packages />{/if}</div>{/if}
</main>
<div id="ghost" bind:this={ghost} aria-hidden="true"><canvas class="dots" bind:this={dots}></canvas></div>
<CommandBar />
<Ask />

<style>
  #edge { position: fixed; inset: 0 auto 0 0; width: 6px; z-index: 4; }
  #bar { position: fixed; inset: 0 0 auto 0; height: 8px; z-index: 4; }
  #stage { position: absolute; top: 8px; right: 8px; bottom: 8px; left: calc(8px + var(--side) * (var(--sw) - 8px)); }
  .card { position: absolute; top: 0; bottom: 0; border-radius: 11px; background: var(--card); box-shadow: 0 0 0 1px var(--line); overflow: hidden; }
  #edcard { left: 0; right: calc(var(--open) * (1 - var(--split)) * 100%); }
  #page { left: 0; right: 0; z-index: 4; padding: 0 26px 30px; overflow: auto; animation: page .28s var(--ease); }
  @keyframes page { from { opacity: 0; transform: translateY(14px); } }
  #page :global(header) { position: sticky; top: 0; z-index: 2; display: flex; align-items: center; justify-content: space-between; height: 66px; margin-right: -12px; background: var(--card); }
  #page :global(h1) { margin: 0; font-size: 22px; font-weight: 600; letter-spacing: -.025em; }
  #panel { position: absolute; top: 0; bottom: 0; right: 0; width: calc((1 - var(--split)) * 100% - 8px); transform: translateX(calc((1 - var(--open)) * (100% + 20px))); transition: opacity .2s; }
  .morphing #panel { opacity: 0; transition: none; }
  #split { position: absolute; top: 0; bottom: 0; z-index: 3; width: 16px; left: calc(var(--split) * 100% - 4px); opacity: var(--open); cursor: col-resize; touch-action: none; transform: translateX(calc((1 - var(--open)) * 100vw)); }
  #split::after { content: ''; position: absolute; left: 6px; top: calc(50% - 18px); width: 4px; height: 36px; border-radius: 4px; transition: background .2s; }
  #split:hover::after, #split:focus-visible::after { background: rgb(var(--a) / .4); }
  #ghost { position: fixed; z-index: 20; width: 0; pointer-events: none; overflow: hidden; border-radius: 11px; background: var(--card); box-shadow: 0 0 0 1px rgb(var(--a) / .25), 0 20px 60px #0008; opacity: 0; transition: opacity .25s; }
</style>
