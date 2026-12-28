<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app } from '../lib/app.svelte';
  import type { BoardPin } from '../lib/backend';
  import { layoutOf, shieldOf } from '../lib/layouts';
  import { HELPER, chipName, chipOf, isPort, limits, onlyInput, pinNamed, pinsOf, roles, sorted, usesSerial } from '../lib/pins';
  import type { Wire } from '../lib/wire.svelte';
  import BoardMap from './BoardMap.svelte';
  import { frames } from './frames';

  let { wire, controls }: { wire: Wire; controls: Snippet } = $props();
  const fqbn = $derived(app.fqbn ?? '');
  const shield = $derived(shieldOf(fqbn));
  const layout = $derived(layoutOf(fqbn));
  const map = $derived(app.map);
  const chip = $derived(chipOf(fqbn, map));
  const byPort = $derived(!!map?.pins.some((p) => isPort(p.label)));
  const files = $derived.by(() => (void app.edits, app.space?.sketch.files ?? []));
  const helped = $derived(files.some((f) => f.name === HELPER));
  const used = $derived.by(() => {
    const source = files.filter((f) => f.name !== HELPER).map((f) => f.text).join('\n');
    const pins = pinsOf(source, fqbn, map);
    if (chip?.serial && usesSerial(source))
      for (const [i, use] of (['Serial receive', 'Serial send'] as const).entries()) {
        const pin = pinNamed(map, String(chip.serial[i]))?.label ?? String(chip.serial[i]);
        if (!pins.some((p) => p.pin === pin)) pins.push({ pin, use, notes: [] });
      }
    return sorted(pins, map);
  });
  const isUsed = (name: string) => {
    const bare = name.replace(/^D/, '');
    const pin = pinNamed(map, bare)?.label ?? bare;
    return used.find((p) => p.pin === pin || (pin.startsWith('A') && String(14 + Number(pin.slice(1))) === p.pin));
  };

  /** The pin that was clicked. */
  let chosen = $state.raw<BoardPin | null>(null);
  $effect(() => { void app.about?.fqbn; chosen = null; });
  const pick = (name: string) => {
    const pin = pinNamed(map, name.replace(/^D/, ''));
    chosen = pin && chosen?.number !== pin.number ? pin : null;
  };
  const other = $derived.by(() => {
    if (!chosen) return null;
    const names = [...new Set([...roles(chosen), ...chosen.names.filter((n) => !/^(PIN_|LED_BUILTIN|RGB_BUILTIN)/.test(n))])].filter((n) => n !== `D${chosen!.label}` && n !== chosen!.label);
    const use = used.find((u) => u.pin === chosen!.label);
    return {
      names: new Intl.ListFormat('en').format(names), use: use?.use,
      notes: [...new Set([...limits(chip, chosen.number, fqbn), ...(use?.notes ?? []), ...(onlyInput(chip, chosen.number) ? ['This pin can only be an input'] : []), ...(chip?.adc2?.includes(chosen.number) ? ['analogRead does not work here while Wi-Fi is on'] : [])])],
    };
  });

  // Levels from the helper, once per frame at most.
  let levels = $state.raw(new Map<string, number>());
  let version = -1;
  $effect(() => frames(() => {
    if (version === wire.stream.version || !wire.stream.pins.size) return;
    version = wire.stream.version;
    levels = new Map(wire.stream.pins);
  }));
  const level = (pin: string) => {
    const v = levels.get(pin);
    return v === undefined ? '' : pin.startsWith('A') ? String(v) : v ? 'High' : 'Low';
  };

  async function helper() {
    const yes = await app.ask({
      title: 'Show live pin levels?', choices: ['Add the helper', 'Cancel'],
      text: `This adds the file ${HELPER} to your sketch and one line to loop(). It reads the pins above ten times a second and prints them to Serial, which costs a little memory and time. Reading a pin does not change it.`,
    });
    if (yes === 'Add the helper') await app.addPinHelper();
  }

  // The Uno, in tenths of a millimetre.
  const PITCH = 25.4;
  const top: [string, number][] = [['SCL', 211], ['SDA', 236], ['AREF', 262], ['GND', 287], ['D13', 312], ['D12', 338], ['D11', 363], ['D10', 389], ['D9', 414], ['D8', 439], ...[7, 6, 5, 4, 3, 2, 1, 0].map((n, i): [string, number] => [`D${n}`, 480 + i * PITCH])];
  const low: [string, number][] = [...['', 'IORF', 'RST', '3V3', '5V', 'GND', 'GND', 'VIN'].map((n, i): [string, number] => [n, 287 + i * PITCH]), ...[0, 1, 2, 3, 4, 5].map((n, i): [string, number] => [`A${n}`, 531 + i * PITCH])];
</script>

{#snippet pin([name, x]: [string, number], y: number)}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <g onclick={() => pick(name)} class={["pin", { used: isUsed(name), warn: isUsed(name)?.notes.length, high: isUsed(name) && levels.get(isUsed(name)!.pin) }]}><rect x={x - 9} y={y - 9} width="18" height="18" /><rect class="hit" x={x - 12} y={y < 200 ? y - 12 : y - 60} width="25" height="72" />
    <text transform="translate({x + 5} {y < 200 ? y + 20 : y - 18}) rotate({y < 200 ? 90 : -90})">{name.replace(/^D/, '')}</text></g>
{/snippet}

<div class="head"><span class="title">Pins</span>{#if !app.remote && used.some((p) => p.use)}<button class="key" onclick={helper}>{helped ? 'Update the helper' : 'Live levels'}</button>{/if}{@render controls()}</div>
<div class="pins">
  {#if shield}
    <svg viewBox="-70 -6 760 546" role="img" aria-label="{app.board?.name}. Pins in use are listed below.">
      <path class="pcb" d="M12 0H640l25 25v88l21 21v300l-21 21v65l-13 13H12Q0 533 0 521V12Q0 0 12 0Z" />
      <rect class="metal" x="-62" y="94" width="160" height="120" rx="4" /><rect class="metal" x="-18" y="410" width="140" height="88" rx="5" />
      {#each [[140, 25], [660, 200], [660, 457], [153, 508]] as [x, y] (y)}<circle class="hole" cx={x} cy={y} r="15" />{/each}
      <path class="hdr" d="M199 11h255v28H199zM467 11h204v28H467zM274 494h204v28H274zM518 494h153v28H518z" />
      <rect class="chip" x="290" y="330" width="352" height="72" rx="4" /><text class="mark" x="466" y="374" text-anchor="middle">{chipName(map?.chip ?? (fqbn.startsWith('arduino:avr:uno') ? 'atmega328p' : ''))}</text>
      <text class="big" x="655" y="250" text-anchor="end">{shield}</text>
      {#each top as p (p[1])}{@render pin(p, 25)}{/each}{#each low as p (p[1])}{@render pin(p, 508)}{/each}
    </svg>
  {:else if map}
    {#key app.about?.fqbn}<BoardMap {map} {layout} {used} {levels} {fqbn} bind:chosen name={app.board?.name ?? ''} />{/key}
    {#if layout?.about}<p>{layout.about}</p>
    {:else if !layout}<p>Pins in {byPort ? 'the order of their ports' : 'number order'}. The board’s package gives their names and numbers, but not where they are on the board.{map.complete ? '' : ' It names only these.'}</p>{/if}
  {:else if app.about?.missing && !app.remote}
    <div class="get"><p>The map of {app.board?.name} comes with its board support.</p><button class="key main" disabled={!!app.phase} onclick={() => app.install()}>Install it</button></div>
  {:else if app.about && !app.about.missing}
    <p>The package of {app.board?.name} does not describe its pins.</p>
  {/if}
  {#if chosen && other}
    <div class="chosen" role="status"><b>{chosen.label}</b><p>
      {#if other.use}<span>Your sketch: {other.use}</span>{/if}
      {#if other.names}<span>Also called {other.names}</span>{/if}
      {#if chosen.pwm}<span>analogWrite can dim it</span>{/if}
      {#each other.notes as n (n)}<small>{n}</small>{/each}
      {#if !other.use && !other.names && !other.notes.length && !chosen.pwm}<span>A plain digital pin</span>{/if}</p></div>
  {/if}
  <dl>
    {#each used as p (p.pin)}<div class={{ warn: p.notes.length }}><dt>{p.pin}</dt><dd>{p.use}{#each p.notes as note (note)}<small>{note}</small>{/each}</dd>{#if levels.has(p.pin)}<b>{level(p.pin)}</b>{/if}</div>
    {:else}<p>No pins found in this sketch.</p>{/each}
  </dl>
  <p>Read from the code. Pins chosen while the program runs are not listed.</p>
</div>

<style>
  .pins { position: absolute; inset: 58px 0 0; padding: 0 18px 18px; overflow: auto; scrollbar-width: none; }
  svg { display: block; width: 100%; max-height: max(62%, 300px); margin-bottom: 16px; }
  text { font: 14px var(--ui); fill: var(--soft); } .mark { font-size: 20px; } .big { font-size: 52px; font-weight: 700; fill: var(--ink); }
  .pcb { fill: rgb(var(--a) / .05); stroke: rgb(var(--a) / .24); stroke-width: 2; } .metal { fill: rgb(var(--a) / .14); stroke: rgb(var(--a) / .19); stroke-width: 2; }
  .hdr, .chip { fill: var(--back); } .chip { stroke: rgb(var(--a) / .14); stroke-width: 2; } .hole { fill: var(--card); stroke: rgb(var(--a) / .24); stroke-width: 2; }
  .pin rect { fill: rgb(var(--a) / .22); } .used rect { fill: var(--tint); } .used text { fill: var(--ink); } .pin.warn rect { fill: var(--warn); } .high rect { stroke: var(--ink); stroke-width: 4; }
  .hit { fill: transparent !important; stroke: none !important; }
  .get { display: grid; justify-items: start; gap: 10px; padding: 4px 0 18px; } .get p { color: var(--soft); font-size: 14px; }
  .chosen { position: sticky; bottom: 0; z-index: 2; display: flex; gap: 14px; margin: 10px 0; padding: 11px 14px; border-radius: 11px; background: var(--pop); } .chosen b { min-width: 26px; font-weight: 600; } .chosen p { display: grid; gap: 3px; color: var(--soft); font-size: 13.5px; }
  dl { margin: 0 0 14px; }
  dl div { display: flex; gap: 12px; padding: 8px 0; border-bottom: 1px solid var(--line); }
  dt { min-width: 30px; font-weight: 600; font-variant-numeric: tabular-nums; } dd { flex: 1; margin: 0; color: var(--soft); }
  small { display: block; margin-top: 2px; color: var(--warn); font-size: 13px; } b { font-weight: 500; font-variant-numeric: tabular-nums; }
  p { color: var(--dim); font-size: 13px; }
</style>
