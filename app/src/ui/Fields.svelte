<script lang="ts">
  // Chooses which value of the data is which input of a view, and changes the view's settings.
  import { app } from '../lib/app.svelte';
  import type { PanelInfo, PanelInput, Value } from '../lib/backend';
  import Icon from './Icon.svelte';

  let { kind, inputs, names, found, settings = [] }: {
    kind: string; inputs: PanelInput[]; names: string[]; found: Record<string, string>; settings?: PanelInfo['settings'];
  } = $props();
  let open = $state(false);
  const folder = $derived(app.space?.sketch.folder ?? '');
  const chosen = $derived(app.space?.fields[kind] ?? {});
  const values = $derived(app.space?.settings[kind] ?? {});
  /** Settings without a name are the panel's own business. */
  const named = $derived(settings.filter((s) => s.name));

  function pick(id: string, name: string) {
    const fields = { ...chosen, [id]: name };
    if (!name) delete fields[id];
    app.saveView(folder, kind, { fields });
  }
  const set = (id: string, value: Value) => app.saveView(folder, kind, { settings: { ...Object.fromEntries(settings.map((s) => [s.id, s.value])), ...values, [id]: value } });
</script>

<svelte:window onpointerdown={(e) => { if (open && !(e.target as Element).closest('.fields')) open = false; }} onkeydown={(e) => { if (e.key === 'Escape') open = false; }} />

{#if inputs.length || named.length}
  <div class="fields">
    <button class="ic" aria-label="Values and settings" title="Values and settings" aria-expanded={open} onclick={() => (open = !open)}><Icon name="settings" /></button>
    {#if open}
      <div class="box pop scroll">
        {#each inputs as i (i.id)}
          <label>{i.name}
            <select value={chosen[i.id] ?? ''} onchange={(e) => pick(i.id, e.currentTarget.value)}>
              <option value="">{found[i.id] ? `Automatic: ${found[i.id]}` : 'Not found'}</option>
              {#each names as n (n)}<option>{n}</option>{/each}
            </select>
          </label>
        {/each}
        {#each named as s (s.id)}
          {const value = $derived(values[s.id] ?? s.value)}
          <label>{s.name}
            {#if typeof s.value === 'boolean'}<input type="checkbox" checked={!!value} onchange={(e) => set(s.id, e.currentTarget.checked)} />
            {:else}<input class="field" type={typeof s.value === 'number' ? 'number' : 'text'} value={value} onchange={(e) => set(s.id, typeof s.value === 'number' ? Number(e.currentTarget.value) : e.currentTarget.value)} />{/if}
          </label>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .fields { position: relative; }
  .box { position: absolute; z-index: 6; right: 0; top: 34px; width: 250px; max-height: 60vh; padding: 12px 14px 14px; display: flex; flex-direction: column; gap: 10px; transform-origin: 100% 0; }
  label { display: flex; flex-direction: column; gap: 5px; color: var(--soft); }
  label:has([type='checkbox']) { flex-direction: row-reverse; justify-content: flex-end; }
  input[type='checkbox'] { accent-color: var(--tint); }
</style>
