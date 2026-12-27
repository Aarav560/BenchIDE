<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { HELPER, chipOf, order, pinsOf, usesSerial } from '../lib/pins';
  import type { Wire } from '../lib/wire.svelte';
  import { frames } from './frames';

  let { wire, controls }: { wire: Wire; controls: Snippet } = $props();
  const uno = $derived(/^arduino:avr:(uno|nano)\b/.test(app.board?.fqbn ?? '') && !app.board!.fqbn!.includes('nano'));
  const files = $derived.by(() => (void app.edits, app.space?.sketch.files ?? []));
  const helped = $derived(files.some((f) => f.name === HELPER));
  const used = $derived.by(() => {
    const source = files.filter((f) => f.name !== HELPER).map((f) => f.text).join('\n');
    const pins = pinsOf(source, app.board?.fqbn);
    const chip = chipOf(app.board?.fqbn);
    if (chip?.serial && usesSerial(source))
      for (const [i, use] of (['Serial receive', 'Serial send'] as const).entries())
        if (!pins.some((p) => p.pin === String(chip.serial![i]))) pins.push({ pin: String(chip.serial[i]), use, notes: [] });
    return pins.sort((a, b) => order(a.pin) - order(b.pin));
  });
  const isUsed = (name: string) => used.find((p) => p.pin === name.replace(/^D/, '') || (name.startsWith('A') && String(14 + Number(name.slice(1))) === p.pin));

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
  const top: [string, number][] = [['AREF', 262], ['GND', 287], ['D13', 312], ['D12', 338], ['D11', 363], ['D10', 389], ['D9', 414], ['D8', 439], ...[7, 6, 5, 4, 3, 2, 1, 0].map((n, i): [string, number] => [`D${n}`, 480 + i * PITCH])];
  const low: [string, number][] = [...['', 'IORF', 'RST', '3V3', '5V', 'GND', 'GND', 'VIN'].map((n, i): [string, number] => [n, 287 + i * PITCH]), ...[0, 1, 2, 3, 4, 5].map((n, i): [string, number] => [`A${n}`, 531 + i * PITCH])];
</script>

{#snippet pin([name, x]: [string, number], y: number)}
  <g class={["pin", { used: isUsed(name), warn: isUsed(name)?.notes.length, high: isUsed(name) && levels.get(isUsed(name)!.pin) }]}><rect x={x - 9} y={y - 9} width="18" height="18" />
    <text transform="translate({x + 5} {y < 200 ? y + 20 : y - 18}) rotate({y < 200 ? 90 : -90})">{name.replace(/^D/, '')}</text></g>
{/snippet}

<div class="head"><span class="title">Pins</span>{#if !app.remote && used.some((p) => p.use)}<button class="key" onclick={helper}>{helped ? 'Update the helper' : 'Live levels'}</button>{/if}{@render controls()}</div>
<div class="pins">
  {#if uno}
    <svg viewBox="-70 -6 760 546" role="img" aria-label="Arduino Uno. Pins in use are listed below.">
      <path class="pcb" d="M12 0H640l25 25v88l21 21v300l-21 21v65l-13 13H12Q0 533 0 521V12Q0 0 12 0Z" />
      <rect class="metal" x="-62" y="94" width="160" height="120" rx="4" /><rect class="metal" x="-18" y="410" width="140" height="88" rx="5" />
      {#each [[140, 25], [660, 200], [660, 457], [153, 508]] as [x, y] (y)}<circle class="hole" cx={x} cy={y} r="15" />{/each}
      <path class="hdr" d="M250 11h204v28H250zM467 11h204v28H467zM274 494h204v28H274zM518 494h153v28H518z" />
      <rect class="chip" x="290" y="330" width="352" height="72" rx="4" /><text class="mark" x="466" y="374" text-anchor="middle">ATmega328P</text>
      <text class="big" x="400" y="250">UNO</text>
      {#each top as p (p[1])}{@render pin(p, 25)}{/each}{#each low as p (p[1])}{@render pin(p, 508)}{/each}
    </svg>
  {/if}
  <dl>
    {#each used as p (p.pin)}<div class={{ warn: p.notes.length }}><dt>{p.pin}</dt><dd>{p.use}{#each p.notes as note (note)}<small>{note}</small>{/each}</dd>{#if levels.has(p.pin)}<b>{level(p.pin)}</b>{/if}</div>
    {:else}<p>No pins found in this sketch.</p>{/each}
  </dl>
  <p>Read from the code. Pins chosen while the program runs are not listed.</p>
</div>

<style>
  .pins { position: absolute; inset: 58px 0 0; padding: 0 18px 18px; overflow: auto; scrollbar-width: none; }
  svg { display: block; width: 100%; max-height: 62%; margin-bottom: 16px; }
  text { font: 14px var(--ui); fill: var(--soft); } .mark { font-size: 20px; } .big { font-size: 52px; font-weight: 700; fill: var(--ink); }
  .pcb { fill: rgb(var(--a) / .05); stroke: rgb(var(--a) / .24); stroke-width: 2; } .metal { fill: rgb(var(--a) / .14); stroke: rgb(var(--a) / .19); stroke-width: 2; }
  .hdr, .chip { fill: var(--back); } .chip { stroke: rgb(var(--a) / .14); stroke-width: 2; } .hole { fill: var(--card); stroke: rgb(var(--a) / .24); stroke-width: 2; }
  .pin rect { fill: rgb(var(--a) / .22); } .used rect { fill: var(--tint); } .used text { fill: var(--ink); } .pin.warn rect { fill: var(--warn); } .high rect { stroke: var(--ink); stroke-width: 4; }
  dl { margin: 0 0 14px; }
  dl div { display: flex; gap: 12px; padding: 8px 0; border-bottom: 1px solid var(--line); }
  dt { min-width: 30px; font-weight: 600; font-variant-numeric: tabular-nums; } dd { flex: 1; margin: 0; color: var(--soft); }
  small { display: block; margin-top: 2px; color: var(--warn); font-size: 13px; } b { font-weight: 500; font-variant-numeric: tabular-nums; }
  p { color: var(--dim); font-size: 13px; }
</style>
