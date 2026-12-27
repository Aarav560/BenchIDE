<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app, clock } from '../lib/app.svelte';
  import type { Wire } from '../lib/wire.svelte';
  import { frames } from './frames';
  import Icon from './Icon.svelte';

  let { wire, controls }: { wire: Wire; controls: Snippet } = $props();
  const ENDINGS = [['\n', 'New line'], ['\r\n', 'CR and new line'], ['\r', 'CR'], ['', 'No ending']] as const;
  const SPEEDS = [300, 1200, 2400, 4800, 9600, 19200, 38400, 57600, 74880, 115200, 230400, 250000, 460800, 500000, 921600, 1000000, 2000000];
  /** Lines on screen while text is coming in. Scrolling back shows all that are kept. */
  const NEWEST = 600;

  let out: HTMLElement;
  let input = $state('');
  let ending = $state('\n');
  let follow = $state(true);
  let menu = $state(false);
  let words = $state('');
  let only = $state(true);
  let total = $state(0);
  let bad = $state(0);
  let lost = $state(0);
  let hits = $state(0);
  let shown = '';
  let last = 0;
  const past: string[] = [];
  let at = 0;
  const space = $derived(app.space);
  const times = $derived(!!space?.settings.serial?.times);
  const chosen = $derived(space?.speeds[wire.port] ?? 0);
  const marks = 'highlights' in CSS ? new Highlight() : null;

  $effect(() => {
    if (!marks) return;
    CSS.highlights.set('found', marks);
    return () => void CSS.highlights.delete('found');
  });

  $effect(() => frames(() => {
    const { stream } = wire;
    if (!space?.open) return;
    // Reading back or selecting must not be disturbed; the text is kept and shown afterwards.
    const state = `${stream.version} ${words} ${only} ${times} ${out.clientHeight}`;
    if (state === shown || !follow || String(getSelection())) return;
    shown = state;
    render(NEWEST);
    out.scrollTop = out.scrollHeight;
    last = out.scrollTop;
    [total, bad, lost] = [stream.total, stream.bad, stream.lost];
  }));

  function render(most: number) {
    const { stream } = wire;
    const find = words.toLowerCase();
    let lines = stream.lines;
    if (find && only) lines = lines.filter((l) => l.text.toLowerCase().includes(find));
    const stamp = (t: number) => (times ? `${clock(t)}  ` : '');
    const text = lines.slice(-most).map((l) => `${stamp(l.t)}${l.text}\n`).join('') + (find || !stream.partial || stream.partial.startsWith('~') ? '' : stamp(performance.now()) + stream.partial);
    // One piece of text, however long: the browser lays it out in one go, and nothing in it can become markup.
    out.textContent = text;
    marks?.clear();
    hits = 0;
    const node = out.firstChild;
    if (!find || !node) return;
    const lower = text.toLowerCase();
    for (let i = lower.indexOf(find); i >= 0; i = lower.indexOf(find, i + find.length)) {
      if (++hits > 5000) break;
      const range = new Range();
      range.setStart(node, i);
      range.setEnd(node, i + find.length);
      marks?.add(range);
    }
  }

  function pause() {
    const up = out.scrollHeight - out.scrollTop;
    follow = false;
    render(Infinity);
    out.scrollTop = out.scrollHeight - up;
  }
  function scrolled() {
    const end = out.scrollHeight - out.scrollTop - out.clientHeight < 30;
    // Only a hand moves the text up. A card that got smaller does not.
    if (follow && !end && out.scrollTop < last - 1) pause();
    else if (!follow && end) resume();
  }
  function resume() {
    follow = true;
    shown = '';
  }

  function send(e: Event) {
    e.preventDefault();
    if (!input) return;
    void app.sendTo(wire.port, input + ending);
    past.push(input);
    at = past.length;
    input = '';
  }
  function recall(e: KeyboardEvent) {
    const step = { ArrowUp: -1, ArrowDown: 1 }[e.key];
    if (!step || !past.length) return;
    e.preventDefault();
    at = Math.max(0, Math.min(past.length, at + step));
    input = past[at] ?? '';
  }
  const n = (v: number, word: string) => `${v.toLocaleString('en')} ${word}`;
  const does = (f: () => unknown) => () => { menu = false; void f(); };
</script>

<svelte:window onpointerdown={(e) => { if (menu && !(e.target as Element).closest('.menubox')) menu = false; }} onkeydown={(e) => { if (e.key === 'Escape') menu = false; }} />

<div class="head">
  <input class="find" type="search" bind:value={words} placeholder="Serial" aria-label="Search the text" title="Search" autocomplete="off" spellcheck="false" />
  {#if words}
    <button class="key" aria-pressed={only} title="Show only the lines that match" onclick={() => { only = !only; if (!follow) render(Infinity); }}>Filter</button>
    <span class="hits">{hits > 5000 ? 'over 5,000' : hits}</span>
  {/if}
  <button class={['key', { main: !follow }]} onclick={() => (follow ? pause() : resume())}>{follow ? 'Pause' : 'Latest'}</button>
  {#if !app.remote}
    <div class="menubox">
      <button class="ic" aria-label="More for Serial" aria-expanded={menu} onclick={() => (menu = !menu)}><Icon name="more" /></button>
      {#if menu}
        <div class="menu pop">
          <button onclick={does(() => space && app.saveView(space.sketch.folder, 'serial', { settings: { times: !times } }))}>{times ? 'Hide times' : 'Show times'}</button>
          <button disabled={!wire.connected} onclick={does(() => app.record(wire))}>{wire.recording ? 'Stop recording' : 'Record'}</button>
          <button onclick={does(() => app.exportSerial(wire))}>Save as a file</button>
          <button onclick={does(() => wire.stream.clear())}>Clear</button>
        </div>
      {/if}
    </div>
  {/if}
  {@render controls()}
</div>
<div class="body">
  {#if wire.crash}
    <div class="crash pop" role="alert">
      <div><b>The board crashed</b><button class="ic" aria-label="Close" onclick={() => (wire.crash = null)}><Icon name="close" /></button></div>
      <p>{wire.crash.meaning || wire.crash.reason}</p>
      {#each wire.crash.frames.slice(0, 8) as f, i (i)}
        <button disabled={!f.file || !!app.remote} title={f.file} onclick={() => app.goto(f.file, f.line)}><span>{f.function || `0x${f.address.toString(16)}`}</span>{#if f.file}<i>{f.file.split(/[\\/]/).pop()}:{f.line}</i>{/if}</button>
      {/each}
      {#if wire.crash.partial}<p>This chip does not print the calls that led here, so only the last place is known.</p>{/if}
      {#if wire.crash.same_program === false}<p>The program on the board is not the one uploaded from here last. The lines may be wrong.</p>{/if}
    </div>
  {/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <pre class="scroll" bind:this={out} onscroll={scrolled} tabindex="0" aria-label="Text from the board"></pre>
  <form onsubmit={send}>
    <input bind:value={input} onkeydown={recall} placeholder="Send to the board" aria-label="Send to the board" autocomplete="off" spellcheck="false" disabled={!wire.connected} />
    <select bind:value={ending} aria-label="Line ending">{#each ENDINGS as [value, name] (name)}<option {value}>{name}</option>{/each}</select>
  </form>
  <div class="foot">
    {#if app.remote || !wire.connected}<span>{wire.connected ? `${wire.baud} baud` : 'Not connected'}</span>
    {:else}
      <select value={chosen} aria-label="Speed" title="Serial speed" onchange={(e) => app.setSpeed(wire.port, Number(e.currentTarget.value) || null)}>
        <option value={0}>{chosen ? 'Speed from the sketch' : `${wire.baud} baud, from the sketch`}</option>
        {#each SPEEDS as v (v)}<option value={v}>{v} baud</option>{/each}
      </select>
    {/if}
    <span>{wire.recording ? 'Recording, ' : ''}{n(total, 'readings')}{bad ? `, ${n(bad, 'bad')}` : ''}{lost ? `, ${n(lost, 'bytes lost')}` : ''}</span>
  </div>
</div>

<style>
  .body { position: absolute; inset: 54px 0 0; display: flex; flex-direction: column; gap: 8px; padding-bottom: 10px; }
  pre { flex: 1; min-height: 0; margin: 0; padding: 0 18px; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; cursor: text; color: var(--code); font: 13px/21px var(--mono); }
  :global(::highlight(found)) { background: var(--tint); color: var(--back); }
  .find { flex: 1; height: 30px; padding: 0; border: 0; outline: 0; background: none; color: var(--ink); font: 600 20px/30px var(--ui); letter-spacing: -.02em; }
  .find::placeholder { color: var(--ink); opacity: 1; }
  .find:focus::placeholder { color: var(--dim); }
  .hits { line-height: 30px; padding: 0 4px; color: var(--soft); font-variant-numeric: tabular-nums; }
  .menubox { position: relative; }
  .menu { position: absolute; z-index: 6; right: 0; top: 34px; width: 170px; padding: 5px; transform-origin: 100% 0; }
  .menu button { display: block; width: 100%; padding: 9px 12px; border-radius: 8px; text-align: left; }
  .menu button:hover { background: var(--lift); } .menu button:disabled { opacity: .4; }
  form { flex: none; margin: 0 12px; height: 38px; display: flex; border-radius: 10px; background: var(--lift); }
  form:focus-within { box-shadow: 0 0 0 1px var(--tint); }
  form input { flex: 1; padding: 0 12px; border: 0; outline: 0; background: none; color: var(--ink); font: 13px var(--mono); }
  form input::placeholder { font-family: var(--ui); color: var(--dim); }
  form select { height: auto; background-color: transparent; color: var(--soft); }
  .foot { position: static; margin: 0 18px; align-items: center; }
  .foot select { height: 20px; margin-left: -4px; padding: 0 22px 0 4px; background-color: transparent; color: inherit; }
  .foot select:hover { color: var(--ink); }
  .crash { position: static; flex: 0 1 auto; margin: 0 12px; padding: 8px 8px 10px 14px; overflow: auto; box-shadow: inset 0 0 0 1px var(--err); }
  .crash div { display: flex; align-items: center; justify-content: space-between; }
  .crash p { color: var(--soft); padding: 0 6px 4px 0; user-select: text; }
  .crash > button { display: flex; gap: 12px; width: 100%; padding: 4px 8px; margin-left: -8px; border-radius: 6px; font: 12.5px/20px var(--mono); text-align: left; }
  .crash > button:not(:disabled):hover { background: var(--lift); }
  .crash span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .crash i { margin-left: auto; font-style: normal; color: var(--tint); }
  @container (max-height: 230px) { form { display: none; } }
</style>
