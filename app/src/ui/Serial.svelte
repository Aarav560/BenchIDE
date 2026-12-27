<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { frames } from './frames';

  let { close }: { close: Snippet } = $props();
  const ENDINGS = [['\n', 'New line'], ['\r\n', 'CR and new line'], ['\r', 'CR'], ['', 'No ending']] as const;

  let out: HTMLElement;
  let input = $state('');
  let ending = $state('\n');
  let follow = $state(true);
  let total = $state(0);
  let bad = $state(0);
  let lost = $state(0);
  let version = -1;
  const past: string[] = [];
  let at = 0;

  $effect(() => frames(() => {
    if (version === app.stream.version || !app.space?.open) return;
    // Reading back or selecting must not be disturbed; the text is kept and shown afterwards.
    if (!follow || String(getSelection())) return;
    version = app.stream.version;
    out.textContent = app.stream.text;
    out.scrollTop = out.scrollHeight;
    [total, bad, lost] = [app.stream.total, app.stream.bad, app.stream.lost];
  }));

  function scrolled() {
    follow = out.scrollHeight - out.scrollTop - out.clientHeight < 30;
  }

  function send(e: Event) {
    e.preventDefault();
    if (!input) return;
    void app.send(input + ending);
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
</script>

<div class="head">
  <span class="title">Serial</span>
  {#if !follow}<button class="key main" onclick={() => { follow = true; version = -1; }}>Latest</button>{/if}
  <button class="key" onclick={() => app.stream.clear()}>Clear</button>
  {@render close()}
</div>
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<pre bind:this={out} onscroll={scrolled} tabindex="0" aria-label="Text from the board"></pre>
<form onsubmit={send}>
  <input bind:value={input} onkeydown={recall} placeholder="Send to the board" aria-label="Send to the board" autocomplete="off" spellcheck="false" disabled={!app.connected} />
  <select bind:value={ending} aria-label="Line ending">{#each ENDINGS as [value, name] (name)}<option {value}>{name}</option>{/each}</select>
</form>
<div class="foot"><span>{app.connected ? `${app.baud} baud, from the sketch` : 'Not connected'}</span><span>{n(total, 'readings')}{bad ? `, ${n(bad, 'bad')}` : ''}{lost ? `, ${n(lost, 'bytes lost')}` : ''}</span></div>

<style>
  pre { position: absolute; inset: 58px 0 88px; margin: 0; padding: 0 18px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; cursor: text; color: #d5d5d9; font: 13px/21px var(--mono); scrollbar-width: thin; scrollbar-color: #ffffff2b transparent; }
  form { position: absolute; left: 12px; right: 12px; bottom: 40px; height: 38px; display: flex; border-radius: 10px; background: var(--lift); }
  form:focus-within { box-shadow: 0 0 0 1px var(--tint); }
  input { flex: 1; padding: 0 12px; border: 0; outline: 0; background: none; color: var(--ink); font: 13px var(--mono); }
  input::placeholder { font-family: var(--ui); color: var(--dim); }
  select { border: 0; outline-offset: -3px; border-radius: 10px; background: none; color: var(--soft); font: inherit; padding: 0 8px; }
  option { background: #1b1b1d; color: var(--ink); }
</style>
