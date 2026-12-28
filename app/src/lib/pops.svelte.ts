// Views in windows of their own. The main window owns the ports and the project; the others show copies of the data
// and pass on what the user does. They talk over a channel that only this app's own pages can reach.
import { app, portOf, type Preferences, type Space, type View } from './app.svelte';
import { problem, type Batch, type Board, type PanelInfo, type Reading } from './backend';
import type { Line } from './stream';

interface State { space: Space; prefs: Preferences; panels: PanelInfo[]; boards: Board[]; connected: boolean; baud: number; about: typeof app.about }
interface Past { readings: Reading[]; lines: Line[]; partial: string }
type Message =
  | { is: 'hello' | 'bye'; from: string }
  | { is: 'state'; to: string; state: State }
  | { is: 'past'; to: string; past: Past }
  | { is: 'batch'; port: string; batch: Batch }
  | { is: 'ask'; from: string; id: number; name: string; args: unknown[] }
  | { is: 'answer'; to: string; id: number; value?: unknown; error?: string };

/** What another window may ask the main one to do. */
const ALLOWED = ['sendTo', 'panelSend', 'panelTile', 'saveView'] as const;
const CHANNEL = 'bench';

/** In the main window. */
export function serve() {
  const channel = new BroadcastChannel(CHANNEL);
  const post = (m: Message) => channel.postMessage(m);
  let windows = $state.raw<string[]>([]);
  const parts = (query: string) => {
    const q = new URLSearchParams(query);
    return { port: portOf(q.get('view') ?? '') ?? '', folder: q.get('folder') };
  };

  channel.onmessage = async ({ data: m }: MessageEvent<Message>) => {
    if (m.is === 'hello') {
      const { port } = parts(m.from);
      app.popped.set(m.from, port);
      if (!windows.includes(m.from)) windows = [...windows, m.from];
      const { stream } = app.wireOf(port);
      const now = performance.now();
      const early = <T extends { t: number }>(list: T[]) => list.map((o) => ({ ...o, t: o.t - now }));
      post({ is: 'past', to: m.from, past: { readings: early(stream.readings), lines: early(stream.lines.slice(-2000)), partial: stream.partial } });
      void app.connect(port);
    } else if (m.is === 'bye') {
      app.popped.delete(m.from);
      windows = windows.filter((w) => w !== m.from);
      app.releaseUnused(parts(m.from).port);
    } else if (m.is === 'ask' && (ALLOWED as readonly string[]).includes(m.name)) {
      try {
        const run = app[m.name as (typeof ALLOWED)[number]] as (...args: unknown[]) => unknown;
        post({ is: 'answer', to: m.from, id: m.id, value: await run.apply(app, m.args) });
      } catch (e) {
        post({ is: 'answer', to: m.from, id: m.id, error: problem(e).message });
      }
    }
  };
  app.relay = (port, batch) => { if (windows.length) post({ is: 'batch', port, batch }); };

  $effect(() => {
    for (const to of windows) {
      const { port, folder } = parts(to);
      const space = app.spaces.find((s) => s.sketch.folder === folder);
      const wire = app.wireOf(port);
      if (space) post({ is: 'state', to, state: $state.snapshot({ space: { ...space, port, open: true }, prefs: app.prefs, panels: app.panels, boards: app.boards, connected: wire.connected, baud: wire.baud, about: app.about }) as State });
    }
  });
  return () => channel.close();
}

/** In a window of its own. */
export function join(): View {
  const me = location.search.slice(1);
  const view = new URLSearchParams(me).get('view')!;
  const wire = app.wireOf(portOf(view) ?? '');
  const channel = new BroadcastChannel(CHANNEL);
  const post = (m: Message) => channel.postMessage(m);
  const waiting = new Map<number, { done: (v: unknown) => void; fail: (e: Error) => void }>();
  let asked = 0;
  app.remote = (name, ...args) => new Promise((done, fail) => {
    waiting.set(++asked, { done, fail });
    post({ is: 'ask', from: me, id: asked, name, args: $state.snapshot(args) });
  });
  channel.onmessage = ({ data: m }: MessageEvent<Message>) => {
    if (m.is === 'state' && m.to === me) {
      const { space, prefs, panels, boards, connected, baud, about } = m.state;
      if (connected && !wire.connected && wire.baud) wire.reset();
      wire.wanted = wire.connected = connected;
      wire.baud = baud;
      app.spaces = [space];
      app.boards = boards;
      app.about = about;
      app.panels = panels;
      app.setPreferences(prefs);
    } else if (m.is === 'past' && m.to === me) {
      const now = performance.now();
      const late = <T extends { t: number }>(list: T[]) => list.map((o) => ({ ...o, t: o.t + now }));
      wire.stream.clear();
      Object.assign(wire.stream, { readings: late(m.past.readings), lines: late(m.past.lines), partial: m.past.partial });
      wire.fields = m.past.readings.at(-1)?.fields.map((f) => f.name) ?? [];
      wire.stream.version++;
    } else if (m.is === 'batch' && m.port === wire.port) app.take(wire, m.batch);
    else if (m.is === 'answer' && m.to === me) {
      const { done, fail } = waiting.get(m.id) ?? {};
      waiting.delete(m.id);
      if (m.error) fail?.(new Error(m.error));
      else done?.(m.value);
    }
  };
  addEventListener('pagehide', () => post({ is: 'bye', from: me }));
  post({ is: 'hello', from: me });
  return view;
}
