<script lang="ts">
  // Questions that need an answer before anything happens. Shown one at a time.
  import { app } from '../lib/app.svelte';

  const q = $derived(app.questions[0]);
  let box = $state<HTMLElement>();
  $effect(() => {
    if (!q || !box) return;
    const before = document.activeElement as HTMLElement | null;
    // The refusal has the focus: a stray Enter must never approve anything.
    box.querySelector<HTMLElement>('button:last-of-type')?.focus();
    return () => before?.focus?.();
  });
  function keys(e: KeyboardEvent) {
    if (!q) return;
    if (e.key === 'Escape') q.done(null);
    if (e.key !== 'Tab' || !box) return;
    const all = [...box.querySelectorAll('button')];
    const next = (all.indexOf(document.activeElement as HTMLButtonElement) + (e.shiftKey ? -1 : 1) + all.length) % all.length;
    e.preventDefault();
    all[next]!.focus();
  }
</script>

<svelte:window onkeydowncapture={keys} />
{#if q}
  <div class="veil">
    <div class="ask pop" role="alertdialog" aria-modal="true" aria-labelledby="ask-title" aria-describedby="ask-text" bind:this={box}>
      <h2 id="ask-title">{q.title}</h2>
      <p id="ask-text">{q.text}</p>
      {#if q.detail}<pre class="scroll">{q.detail}</pre>{/if}
      <div>{#each q.choices as c, i (c)}<button class={['key', { main: i === 0 }]} onclick={() => q.done(c)}>{c}</button>{/each}</div>
    </div>
  </div>
{/if}

<style>
  .veil { position: fixed; inset: 0; z-index: 60; display: grid; place-items: center; padding: 20px; background: rgb(0 0 0 / .45); }
  .ask { width: min(440px, 100%); max-height: 80vh; padding: 20px; border-radius: 15px; display: flex; flex-direction: column; gap: 10px; }
  h2 { font-size: 17px; font-weight: 600; letter-spacing: -.015em; overflow-wrap: anywhere; } p { color: var(--soft); line-height: 1.5; white-space: pre-line; }
  pre { margin: 0; padding: 10px 12px; max-height: 200px; border-radius: 9px; background: var(--lift); font: 12.5px/19px var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  div div { display: flex; flex-wrap: wrap; justify-content: flex-end; flex-direction: row-reverse; gap: 6px; margin-top: 8px; }
  .key { height: 34px; padding: 0 14px; }
</style>
