<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { pinsOf, usesSerial } from '../lib/pins';

  let { close }: { close: Snippet } = $props();
  const uno = $derived(app.board?.fqbn === 'arduino:avr:uno');
  const used = $derived.by(() => {
    void app.edits;
    const source = app.space?.sketch.files.map((f) => f.text).join('\n') ?? '';
    const pins = pinsOf(source);
    if (uno && usesSerial(source)) pins.unshift({ pin: '0', use: 'Serial receive' }, { pin: '1', use: 'Serial send' });
    return pins;
  });
  const isUsed = (name: string) => used.some((p) => p.pin === name.replace(/^D/, '') || (name.startsWith('A') && String(14 + Number(name.slice(1))) === p.pin));

  // The Uno, in tenths of a millimetre.
  const PITCH = 25.4;
  const top: [string, number][] = [['AREF', 262], ['GND', 287], ['D13', 312], ['D12', 338], ['D11', 363], ['D10', 389], ['D9', 414], ['D8', 439], ...[7, 6, 5, 4, 3, 2, 1, 0].map((n, i): [string, number] => [`D${n}`, 480 + i * PITCH])];
  const low: [string, number][] = [...['', 'IORF', 'RST', '3V3', '5V', 'GND', 'GND', 'VIN'].map((n, i): [string, number] => [n, 287 + i * PITCH]), ...[0, 1, 2, 3, 4, 5].map((n, i): [string, number] => [`A${n}`, 531 + i * PITCH])];
</script>

{#snippet pin([name, x]: [string, number], y: number)}
  <g class={["pin", { used: isUsed(name) }]}><rect x={x - 9} y={y - 9} width="18" height="18" />
    <text transform="translate({x + 5} {y < 200 ? y + 20 : y - 18}) rotate({y < 200 ? 90 : -90})">{name.replace(/^D/, '')}</text></g>
{/snippet}

<div class="head"><span class="title">Pins</span>{@render close()}</div>
<div id="pins">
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
    {#each used as p (p.pin)}<div><dt>{p.pin}</dt><dd>{p.use}</dd></div>
    {:else}<p>No pins found in this sketch.</p>{/each}
  </dl>
  <p>Read from the code. Pins chosen while the program runs are not listed.</p>
</div>

<style>
  #pins { position: absolute; inset: 58px 0 0; padding: 0 18px 18px; overflow: auto; scrollbar-width: none; }
  svg { display: block; width: 100%; max-height: 62%; margin-bottom: 16px; }
  text { font: 14px var(--ui); fill: #a0a0a6; } .mark { font-size: 20px; } .big { font-size: 52px; font-weight: 700; fill: #fff; }
  .pcb { fill: #161618; stroke: #ffffff3d; stroke-width: 2; } .metal { fill: #2a2a2e; stroke: #ffffff30; stroke-width: 2; }
  .hdr { fill: #050506; } .chip { fill: #050506; stroke: #ffffff24; stroke-width: 2; } .hole { fill: #0d0d0e; stroke: #ffffff3d; stroke-width: 2; }
  .pin rect { fill: #3a3a40; } .used rect { fill: var(--tint); } .used text { fill: #fff; }
  dl { display: grid; grid-template-columns: repeat(auto-fill, minmax(170px, 1fr)); gap: 0 24px; margin: 0 0 14px; }
  dl div { display: flex; gap: 12px; height: 34px; align-items: center; border-bottom: 1px solid var(--line); }
  dt { min-width: 26px; font-weight: 600; font-variant-numeric: tabular-nums; } dd { margin: 0; color: var(--soft); overflow: hidden; text-overflow: ellipsis; }
  p { color: var(--dim); font-size: 13px; }
</style>
