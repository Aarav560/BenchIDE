<script lang="ts">
  // The module creator: choose pieces, say which value each shows, see it at once, save it as a module.
  import { app } from '../lib/app.svelte';
  import { backend, type PanelInfo } from '../lib/backend';
  import { KINDS, MOST, STARTS, clean, codeOf, fromFields, idOf, inputsOf, manifestOf, piece, trouble, type Kind, type Piece } from '../lib/module';
  import Frame from './Frame.svelte';
  import Icon from './Icon.svelte';

  type Row = Piece & { key: number };
  let keys = 0;
  const rows = (list: Piece[]): Row[] => list.map((p) => ({ ...p, key: keys++ }));
  const old = app.making;
  let name = $state(old?.name ?? '');
  let pieces = $state<Row[]>(rows(clean(old?.pieces)));
  let open = $state<number | null>(null);
  let sent = $state('');
  let saving = $state(false);
  const wire = $derived(app.wire);
  const wrong = $derived(trouble(name, pieces));
  const print = $derived(inputsOf(pieces).map((i) => i.name));

  // The preview is a panel like any other, in the same closed-off frame.
  const preview = $derived<PanelInfo>({
    id: 'maker', name: 'Preview', version: '1', about: '', inputs: inputsOf(pieces), permissions: [], built_in: true, allowed: [], folder: null,
    settings: [{ id: 'pieces', name: '', value: JSON.stringify(clean($state.snapshot(pieces))) }, { id: 'pretend', name: '', value: !wire.fields.length }],
  });

  const start = (list: Piece[], title: string) => { pieces = rows(list); name ||= title; open = null; };
  function add(kind: Kind) {
    const [row] = rows([piece(kind)]);
    pieces.push(row!);
    open = row!.key;
  }
  function move(i: number, by: number) {
    const [p] = pieces.splice(i, 1);
    pieces.splice(i + by, 0, p!);
  }

  async function save() {
    if (wrong || saving) return;
    saving = true;
    try {
      const list = $state.snapshot(pieces);
      let id = old?.id;
      if (!id) {
        const taken = new Set([...app.panels.map((p) => p.id), 'radar', 'plot', 'serial', 'shared', 'maker']);
        const base = idOf(name).slice(0, 34);
        id = base;
        for (let n = 2; taken.has(id); n++) id = `${base}-${n}`;
      }
      const version = old ? old.version.replace(/\d+$/, (n) => String(Number(n) + 1)) : '1.0.0';
      const [manifest, code] = [manifestOf(id, name, version, list), codeOf(list)];
      if (!(await backend.saveModule(manifest, code, old ? codeOf(clean(old.pieces)) : null, !old))) {
        const choice = await app.ask({ title: 'Replace what was changed by hand?', text: `The code of “${old!.name}” was edited outside the module creator. Saving here replaces it. The edited file is kept beside it as panel.before.js.`, choices: ['Replace it', 'Cancel'] });
        if (choice !== 'Replace it') return;
        await backend.saveModule(manifest, code, null, false);
      }
      await app.refreshPanels();
      app.say(`“${name.trim()}” is saved. It is under Modules, and opens beside your code.`);
      app.show(`ext:${id}`);
    } catch (e) {
      app.fail(e);
    } finally {
      saving = false;
    }
  }
</script>

<header><h1>{old ? 'Change a module' : 'New module'}</h1><button class="ic" aria-label="Close the module creator" onclick={() => (app.page = null)}><Icon name="close" /></button></header>
<div class="two">
  <div class="make">
    <div class="name"><input class="field" bind:value={name} maxlength="60" placeholder="Name of the module" aria-label="Name of the module" /><button class="key main" disabled={!!wrong || saving} onclick={save}>{old ? 'Save changes' : 'Save module'}</button></div>
    {#if pieces.length && wrong}<p class="wrong">{wrong}</p>{/if}

    {#if !pieces.length}
      <h2>Start from</h2>
      <div class="chips">
        {#if wire.fields.length}<button class="key" onclick={() => start(fromFields(wire.fields), app.space?.sketch.name ?? '')}>The values of your board</button>{/if}
        {#each STARTS as s (s.name)}<button class="key" onclick={() => start(s.pieces(), s.name)}>{s.name}</button>{/each}
      </div>
    {/if}

    <ol>
      {#each pieces as p, i (p.key)}
        <li class={{ open: open === p.key }}>
          <div class="bar">
            <button class="what" aria-expanded={open === p.key} onclick={() => (open = open === p.key ? null : p.key)}><b>{p.label || '…'}</b><span>{KINDS[p.kind].name}</span></button>
            <button class="ic up" aria-label="Move {p.label} up" disabled={!i} onclick={() => move(i, -1)}><Icon name="down" /></button>
            <button class="ic" aria-label="Move {p.label} down" disabled={i === pieces.length - 1} onclick={() => move(i, 1)}><Icon name="down" /></button>
            <button class="ic" aria-label="Remove {p.label}" onclick={() => pieces.splice(i, 1)}><Icon name="close" /></button>
          </div>
          {#if open === p.key}
            <div class="set">
              <label>Label<input class="field" bind:value={p.label} maxlength="80" /></label>
              {#each KINDS[p.kind].settings as [key, title, type, hint] (key)}
                <label>{title}
                  {#if type === 'when'}<select bind:value={p[key]}><option value="above">above</option><option value="below">below</option><option value="equal">equal to</option></select>
                  {:else}<input class="field" bind:value={p[key]} maxlength="200" placeholder={hint ?? ''} list={type === 'value' ? 'values' : undefined} inputmode={type === 'number' ? 'decimal' : undefined} autocomplete="off" spellcheck="false" />{/if}
                </label>
              {/each}
              {#if !KINDS[p.kind].full}<label class="wide"><input type="checkbox" checked={!!p.wide} onchange={(e) => (p.wide = e.currentTarget.checked)} />As wide as the module</label>{/if}
            </div>
          {/if}
        </li>
      {/each}
    </ol>
    <datalist id="values">{#each wire.fields as f (f)}<option value={f}></option>{/each}</datalist>

    <h2>Add a piece</h2>
    <div class="kinds">{#each Object.entries(KINDS) as [kind, about] (kind)}<button disabled={pieces.length >= MOST} onclick={() => add(kind as Kind)}><b>{about.name}</b><span>{about.about}</span></button>{/each}</div>
    <p class="dim">For anything else, <button class="link" onclick={() => app.createPanel()}>write a module in JavaScript</button>.</p>
  </div>

  <div class="see">
    <div class="view" aria-label="Preview">
      {#if pieces.length}<Frame panel={preview} {wire} sends={(text) => (sent = text)} />{:else}<p class="none">Add a piece and it shows up here.</p>{/if}
    </div>
    {#if pieces.length}
      <p>{wire.fields.length ? `Values from ${app.board?.name ?? 'your board'}.` : 'The preview uses made-up values until your board sends some.'}{#if sent} Would send “{sent.trim()}”. The preview sends nothing.{/if}</p>
      {#if print.length}<p>Your sketch prints one line with all values:</p><code>{print.map((n, i) => `Serial.print("${i ? ' ' : ''}${n}:"); Serial.print(${n.replace(/\W+/g, '_')});`).join('\n')}{'\n'}Serial.println();</code>{/if}
    {/if}
  </div>
</div>

<style>
  .two { display: grid; grid-template-columns: minmax(300px, 5fr) minmax(320px, 6fr); gap: 28px; align-items: start; }
  .see { position: sticky; top: 0; } .view { position: relative; height: min(56vh, 520px); border-radius: 14px; background: var(--card); box-shadow: 0 0 0 1px var(--line); overflow: hidden; }
  .none { height: 100%; display: grid; place-content: center; color: var(--dim); } .see p { padding-top: 10px; color: var(--soft); font-size: 13px; }
  .name { display: flex; gap: 8px; } .name .field { flex: 1; height: 38px; font-size: 15px; } .name .key { height: 38px; } .key:disabled { opacity: .45; }
  .wrong { padding-top: 8px; color: var(--warn); } h2 { padding: 20px 0 8px; font-size: 13.5px; font-weight: 500; color: var(--soft); }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  ol { list-style: none; margin: 14px 0 0; padding: 0; } li { border-bottom: 1px solid var(--line); } .bar { display: flex; align-items: center; gap: 2px; }
  .what { flex: 1; display: flex; gap: 10px; line-height: 42px; text-align: left; } .what b { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .what span { color: var(--dim); } .up :global(svg) { transform: rotate(180deg); } .ic:disabled { opacity: .25; }
  .set { display: grid; grid-template-columns: 1fr 1fr; gap: 10px 12px; padding: 4px 0 16px; } .set label { display: grid; gap: 5px; color: var(--soft); font-size: 13px; } .set label:first-child { grid-column: 1 / -1; } .set select { height: 34px; }
  .set .wide { grid-column: 1 / -1; display: flex; align-items: center; gap: 8px; } .wide input { width: 16px; height: 16px; accent-color: var(--tint); margin: 0; }
  .kinds { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 6px; } .kinds button { display: grid; gap: 2px; padding: 10px 12px; border-radius: 10px; background: var(--lift); text-align: left; align-content: start; transition: background .15s; } .kinds button:hover { background: var(--lifted); } .kinds b { font-weight: 500; } .kinds span { color: var(--soft); font-size: 12.5px; }
  .dim { padding: 14px 0 20px; color: var(--dim); } .link { color: var(--soft); text-decoration: underline; text-underline-offset: 3px; }
  code { display: block; margin-top: 8px; padding: 10px 12px; border-radius: 9px; background: var(--lift); font: 12.5px/19px var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
</style>
