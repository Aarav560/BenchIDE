<script lang="ts">
  // A board seen from above: its two rows of pins, what each is called, and what the sketch does with it.
  import type { BoardMap, BoardPin } from '../lib/backend';
  import { chipName, chipOf, isPort, limits, onlyInput, pinNamed, roles, type Pin } from '../lib/pins';
  import type { Layout } from '../lib/layouts';

  let { map, layout, name, used, levels, fqbn, chosen = $bindable(null) }:
    { map: BoardMap; layout?: Layout; name: string; used: Pin[]; levels: Map<string, number>; fqbn: string; chosen: BoardPin | null } = $props();

  interface Spot { text: string; pin?: BoardPin; gap?: boolean }
  const chip = $derived(chipOf(fqbn, map));
  const spot = (label: string): Spot => {
    const [text, pin = text] = label.split('=') as [string, string?];
    return { text, pin: pinNamed(map, pin), gap: text === '-' };
  };
  // Without a known layout the pins stand in order: by port where they are named after one, else by number.
  const inOrder = $derived.by(() => {
    const key = (p: BoardPin) => isPort(p.label) ? p.label.charCodeAt(1) * 1000 + Number(p.label.slice(2)) : p.number;
    return [...map.pins].sort((a, b) => key(a) - key(b)).map((pin): Spot => ({ text: pin.label, pin }));
  });
  const half = $derived(Math.ceil(inOrder.length / 2));
  const left = $derived(layout ? layout.left.map(spot) : inOrder.slice(0, half));
  const right = $derived(layout ? layout.right.map(spot) : inOrder.slice(half));
  const rows = $derived(Math.max(left.length, right.length));

  const useOf = (p?: BoardPin) => p && used.find((u) => u.pin === p.label);
  const look = (p?: BoardPin) => {
    const use = useOf(p);
    return { none: !p, used: !!use, warn: !!use?.notes.length, high: !!use && !!levels.get(use.pin), avoid: !!p && !use && !!limits(chip, p.number, fqbn)[0]?.startsWith('Connected'), chosen: !!p && chosen?.number === p.number };
  };
  const says = ({ text, pin }: Spot) => {
    if (!pin) return '';
    return useOf(pin)?.use || roles(pin).filter((r) => r !== text).slice(0, 3).join(' ');
  };
  const about = (s: Spot) => [s.text, says(s), s.pin && onlyInput(chip, s.pin.number) ? 'input only' : ''].filter(Boolean).join(', ');
  const pick = (p?: BoardPin) => { if (p) chosen = chosen?.number === p.number ? null : p; };
</script>

{#snippet pin(s: Spot, side: 'l' | 'r', row: number)}
  {#if !s.gap}
    <button class={['pin', side, look(s.pin)]} style:grid-row={row + 1} disabled={!s.pin} aria-label={about(s)} aria-pressed={chosen?.number === s.pin?.number && !!s.pin} onclick={() => pick(s.pin)}>
      {#if s.pin}<span>{says(s)}</span>{/if}<b>{#if s.pin?.pwm}<i>~</i>{/if}{s.text}</b><em></em></button>
  {/if}
{/snippet}

<div class={['board', { footed: layout?.foot }]} style:--rows={rows} role="group" aria-label="{layout?.name ?? name}, seen from above">
  <div class="pcb" style:grid-row="1 / span {rows}">
    {#if layout}<div class={['usb', layout.usb]}>USB</div>{/if}
    <div class="chip"><strong>{layout?.name ?? name}</strong><small>{chipName(map.chip)}</small></div>
  </div>
  {#each left as s, i (i)}{@render pin(s, 'l', i)}{/each}
  {#each right as s, i (i)}{@render pin(s, 'r', i)}{/each}
  {#if layout?.foot}
    <div class="low">
      {#each layout.foot as row, r (r)}{#each row.map(spot) as s, i (i)}
        <button class={['small', look(s.pin)]} disabled={!s.pin} aria-label={about(s)} onclick={() => pick(s.pin)}>{#if !r}<b>{s.text}</b>{/if}<em></em>{#if r}<b>{s.text}</b>{/if}</button>
      {/each}{/each}
    </div>
  {/if}
</div>

<style>
  .board { display: grid; grid-template-columns: minmax(0, 1fr) clamp(110px, 34%, 190px) minmax(0, 1fr); grid-template-rows: repeat(var(--rows), 23px); padding: 20px 0; }
  .board.footed { grid-template-rows: repeat(var(--rows), 23px) auto; }
  .pcb { grid-column: 2; position: relative; margin: -12px 0; border-radius: 12px; background: rgb(var(--a) / .05); box-shadow: inset 0 0 0 1px rgb(var(--a) / .22); display: grid; place-items: center; }
  .footed .pcb { margin-bottom: 0; }
  .usb { position: absolute; left: calc(50% - 24px); width: 48px; height: 26px; display: grid; place-items: center; border-radius: 5px; background: var(--pop); box-shadow: inset 0 0 0 1px rgb(var(--a) / .22); color: var(--dim); font-size: 11px; } .usb.top { top: -8px; } .usb.bottom { bottom: -8px; }
  .chip { width: calc(100% - 64px); padding: 14px 6px; display: grid; gap: 3px; text-align: center; border-radius: 6px; background: var(--back); box-shadow: inset 0 0 0 1px rgb(var(--a) / .14); } .chip strong { font-size: 13px; font-weight: 600; overflow-wrap: anywhere; } .chip small { color: var(--soft); font-size: 11.5px; overflow-wrap: anywhere; }
  .pin { height: 23px; display: flex; align-items: center; gap: 8px; min-width: 0; font-size: 13px; color: var(--soft); border-radius: 6px; } .pin:hover:enabled { color: var(--ink); }
  .l { grid-column: 1; justify-content: flex-end; margin-right: -18px; } .r { grid-column: 3; flex-direction: row-reverse; justify-content: flex-end; margin-left: -18px; }
  .pin span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--dim); font-size: 12px; }
  b { font-weight: 500; font-variant-numeric: tabular-nums; min-width: 22px; white-space: nowrap; } .l b { text-align: right; } .r b { text-align: left; } i { font-style: normal; color: var(--dim); }
  em { position: relative; z-index: 1; flex: none; width: 11px; height: 11px; border-radius: 3px; background: rgb(var(--a) / .3); }
  .none { opacity: 1; color: var(--dim); } .none em { background: none; box-shadow: inset 0 0 0 1px rgb(var(--a) / .25); }
  .avoid em { background: repeating-linear-gradient(45deg, var(--warn) 0 2px, transparent 2px 4px); opacity: .7; }
  .used, .used b { color: var(--ink); } .used span { color: var(--tint); } .used em { background: var(--tint); } .warn em { background: var(--warn); } .warn span { color: var(--warn); } .high em { box-shadow: 0 0 0 2px var(--ink); }
  .chosen em { outline: 2px solid var(--ink); outline-offset: 2px; }
  .low { grid-column: 1 / -1; justify-self: center; display: grid; grid-template-columns: repeat(18, 21px); justify-items: center; padding: 8px 10px 6px; border-radius: 12px; background: rgb(var(--a) / .05); box-shadow: inset 0 0 0 1px rgb(var(--a) / .22); margin-top: -1px; }
  .small { display: grid; justify-items: center; gap: 4px; padding: 3px 0; font-size: 11px; color: var(--soft); } .small b { min-width: 0; font-size: 10.5px; } .small:hover:enabled { color: var(--ink); }
</style>
