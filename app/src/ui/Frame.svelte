<script lang="ts">
  // Shows a panel. Its page is a stranger: it runs in a frame without an origin, cut off from the app, the files and the
  // network, and reaches the board only through the few messages handled here.
  import type { Snippet } from 'svelte';
  import { app, portOf } from '../lib/app.svelte';
  import { backend, type PanelInfo, type Reading, type Value } from '../lib/backend';
  import { variables } from '../lib/look';
  import { match } from '../lib/stream';
  import type { Wire } from '../lib/wire.svelte';
  import Fields from './Fields.svelte';

  /** In the module creator there is no title, and what the panel would send is only shown. */
  let { panel, wire, controls, sends }: { panel: PanelInfo; wire: Wire; controls?: Snippet; sends?: (text: string) => void } = $props();
  const PING = 1000;
  /** A panel that does not answer for this long hangs in a loop and is taken down. */
  const PATIENCE = 4000;
  /** Messages to the board, per second. */
  const MOST = 25;

  let frame = $state<HTMLIFrameElement>();
  let ready = $state(false);
  let trouble = $state('');
  let run = $state(0);
  let dead = $state(false);
  const kind = $derived(`ext:${panel.id}`);
  const chosen = $derived(app.space?.fields[kind]);
  const found = $derived(match(panel.inputs, wire.fields, chosen));
  const settings = $derived({ ...Object.fromEntries(panel.settings.map((s) => [s.id, s.value])), ...app.space?.settings[kind] });
  const missing = $derived(panel.inputs.filter((i) => !i.optional && !found[i.id]));

  // The frame has no origin that could be named, so messages to it go to “*”. They hold only the board's data.
  const post = (message: unknown, transfer: Transferable[] = []) => frame?.contentWindow?.postMessage(message, '*', transfer);
  const readings = (list: Reading[], inputs: [string, string][]) => {
    if (list.length) post({ is: 'readings', readings: list.map((r) => {
      const fields = Object.fromEntries(r.fields.map((f) => [f.name, f.value]));
      return { t: r.t, fields, in: Object.fromEntries(inputs.map(([id, name]) => [id, fields[name]])) };
    }) });
  };

  // A refusal holds until the panel is opened again.
  $effect(() => app.forgetRefusals(panel.id));

  let heard = 0;
  let sent: number[] = [];

  function hear(e: MessageEvent) {
    if (!frame || e.source !== frame.contentWindow || typeof e.data !== 'object' || !e.data) return;
    const m = e.data as { do?: string; text?: unknown; settings?: unknown; id?: unknown; z?: unknown; x?: unknown; y?: unknown; key?: unknown };
    heard = performance.now();
    if (m.do === 'ready') ready = true;
    else if (m.do === 'error') trouble = String(m.text).slice(0, 300);
    else if (m.do === 'send' && sends) sends(String(m.text).slice(0, 200));
    else if (m.do === 'send') {
      sent = sent.filter((t) => t > heard - 1000);
      if (sent.push(heard) <= MOST) void app.panelSend(panel.id, wire.port, String(m.text));
      else trouble = `More than ${MOST} messages a second to the board. The rest was left out.`;
    } else if (m.do === 'save') keep(m.settings);
    else if (m.do === 'tile') {
      const [z, x, y] = [m.z, m.x, m.y].map(Number) as [number, number, number];
      app.panelTile(panel.id, z, x, y).then((png) => post({ is: 'tile', id: m.id, png }), (error: Error) => post({ is: 'tile', id: m.id, error: error.message }));
    } else if (m.do === 'key' && !app.remote) {
      if (m.key === 'k') app.bar = 'commands';
      if (m.key === 'b') app.side.to(1 - app.side.target);
    }
  }

  function keep(given: unknown) {
    if (typeof given !== 'object' || !given || !app.space) return;
    // Only settings that the panel declared, and only plain values.
    const clean: Record<string, Value> = {};
    for (const { id } of panel.settings) {
      const v = (given as Record<string, unknown>)[id];
      if (typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean') clean[id] = typeof v === 'string' ? v.slice(0, 20_000) : v;
    }
    app.saveView(app.space.sketch.folder, kind, { settings: clean });
  }

  function restart() {
    app.forgetRefusals(panel.id);
    [ready, dead, trouble] = [false, false, ''];
    run++;
  }

  // What the panel should look like.
  $effect(() => {
    void app.prefs.theme;
    if (ready) post({ is: 'state', tint: [...app.tint], look: variables(), reduced: app.prefs.reduced, connected: wire.connected, now: performance.now() });
  });
  $effect(() => { if (ready) post({ is: 'state', settings }); });

  // The data: first what is there already, then everything new.
  const route = $derived(JSON.stringify(Object.entries(found)));
  $effect(() => {
    if (!ready) return;
    const inputs = JSON.parse(route) as [string, string][];
    const { stream } = wire;
    post({ is: 'clear' });
    readings(stream.readings, inputs);
    if (stream.lines.length) post({ is: 'text', text: `${stream.lines.slice(-200).map((l) => l.text).join('\n')}\n${stream.partial}` });
    const listen = (list: Reading[] | null, text: string) => {
      if (!list) return post({ is: 'clear' });
      readings(list, inputs);
      if (text) post({ is: 'text', text });
    };
    stream.listeners.add(listen);
    return () => void stream.listeners.delete(listen);
  });

  $effect(() => {
    void run;
    if (dead) return;
    let last = (heard = performance.now());
    const timer = setInterval(() => {
      const now = performance.now();
      // The whole window was asleep: that is not the panel's fault.
      if (now - last > PING * 2) heard = now;
      last = now;
      if (now - heard > PATIENCE) dead = true;
      else post({ is: 'ping' });
    }, PING);
    return () => clearInterval(timer);
  });

  // While somebody writes the panel, it follows the file.
  $effect(() => {
    if (panel.built_in || app.remote) return;
    let stamp = -1;
    const timer = setInterval(async () => {
      const now = await backend.panelStamp(panel.id).catch(() => stamp);
      if (stamp >= 0 && now !== stamp) {
        await app.refreshPanels();
        restart();
      }
      stamp = now;
    }, 700);
    return () => clearInterval(timer);
  });
</script>

<svelte:window onmessage={hear} />

{#if controls}<div class="head">
  <span class="title">{panel.name}</span>
  <Fields {kind} inputs={panel.inputs} names={wire.fields} {found} settings={panel.settings} />
  {@render controls()}
</div>{/if}
<div class={['page', { bare: !controls }]}>
  {#if dead}
    <div class="note"><p>“{panel.name}” stopped answering and was closed.</p><button class="key" onclick={restart}>Start it again</button></div>
  {:else}
    {#key run}<iframe bind:this={frame} class={{ ready }} src={`${backend.panelUrl(panel.id)}?${run}`} title={panel.name} sandbox="allow-scripts" referrerpolicy="no-referrer"></iframe>{/key}
  {/if}
</div>
{#if trouble && !dead}
  <button class="trouble" title="Close" onclick={() => (trouble = '')}>{trouble}</button>
{:else if controls && missing.length && wire.fields.length && !dead}
  <p class="trouble">Which value is {missing.map((i) => i.name.toLowerCase()).join(' and ')}? Choose it with the button above.</p>
{/if}

<style>
  .page { position: absolute; inset: 54px 0 0; }
  .page.bare { inset: 16px 0 0; }
  iframe { width: 100%; height: 100%; border: 0; display: block; background: transparent; opacity: 0; transition: opacity .2s; color-scheme: inherit; }
  iframe.ready { opacity: 1; }
  .note { height: 100%; display: grid; place-content: center; justify-items: center; gap: 12px; padding: 20px; text-align: center; color: var(--soft); }
  .note button { color: var(--ink); }
  .trouble { position: absolute; left: 12px; right: 12px; bottom: 12px; padding: 9px 13px; border-radius: 10px; background: var(--pop); color: var(--warn); text-align: left; overflow-wrap: anywhere; }
</style>
