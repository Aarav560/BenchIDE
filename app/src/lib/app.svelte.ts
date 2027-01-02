import { getCurrentWindow } from '@tauri-apps/api/window';
import { open, save } from '@tauri-apps/plugin-dialog';
import { backend, problem } from './backend';
import type { Batch, Board, BoardMap, Format, Install, Lock, PanelInfo, Problem, Sketch, Step, Uploaded, Value, Work } from './backend';
import type { Rgb } from './dither';
import { EXAMPLES, type Example } from './gallery';
import { codeOf, manifestOf } from './module';
import { look, wear, type Custom, type Theme } from './look';
import { settle, shift, type Edit, type Mark } from './marks';
import { HELPER, helper, pinsOf, withHelper } from './pins';
import { Spring, clamp, motion } from './spring';
import { match } from './stream';
import { Wire, type Action } from './wire.svelte';

/** A built-in view, or `ext:` and a panel's id. `@` and a port at the end ties it to another board than the sketch's. */
export type View = string;
export const VIEWS: Record<string, string> = { radar: 'Radar', plot: 'Plot', serial: 'Serial', pins: 'Pins', memory: 'Memory', output: 'Output' };
const TOGETHER = 4;
const AUTOSAVE = 600;
const BACKGROUND_BUILD = 1200;

export interface Space {
  sketch: Sketch;
  file: string;
  port: string | null;
  tint: number;
  /** The live view to open after an upload. Unset until the user has chosen one. */
  live: View | null;
  views: View[];
  open: boolean;
  /** The share of the height each view gets. */
  sizes: Record<View, number>;
  /** Set by hand when several formats fit. */
  format: Format | null;
  range: number;
  /** Serial speeds chosen by hand, by port. */
  speeds: Record<string, number>;
  /** Choices in the board's menus, by board. */
  options: Record<string, Record<string, string>>;
  programmer: string;
  /** Build with the versions in `sketch.yaml`. Null until the user was asked. */
  pinned: boolean | null;
  /** Which field is which input, and the settings, by panel. */
  fields: Record<string, Record<string, string>>;
  settings: Record<string, Record<string, Value>>;
}
type Kept = Omit<Space, 'sketch'>;
type Saved = { folder: string } & Kept;
export interface Preferences {
  reduced: boolean; theme: Theme; font: number; assistant: boolean; maps: boolean;
  custom: Custom; codeFont: string; uiFont: string; spacing: number; bold: boolean; ligatures: boolean;
  wrap: boolean; numbers: boolean; minimap: boolean; folding: boolean; brackets: boolean;
}
export const PREFERENCES: Preferences = {
  reduced: motion.reduced, theme: 'black', font: 13.5, assistant: false, maps: false,
  custom: {}, codeFont: '', uiFont: '', spacing: 1.56, bold: true, ligatures: false,
  wrap: false, numbers: true, minimap: false, folding: true, brackets: false,
};
export type Bar = 'commands' | 'boards' | 'kinds' | 'builds' | 'panels' | 'sketches';
export type Shelf = 'libraries' | 'boards' | 'examples' | 'panels';
export type Mode = 'run' | 'verify' | 'upload';
export interface Question { title: string; text: string; detail?: string; choices: string[]; done: (choice: string | null) => void }

const css = (name: string) => (v: number) => document.documentElement.style.setProperty(name, String(v));
/** A board that is not plugged in takes the place of a port, as `away:arduino:avr:uno|Arduino Uno`. */
const AWAY = 'away:';
function awayBoard(port: string | null | undefined): Board | undefined {
  if (!port?.startsWith(AWAY)) return undefined;
  const [fqbn, name] = port.slice(AWAY.length).split('|');
  return { port, fqbn: fqbn!, name: name || fqbn!, simulated: false, away: true };
}
export const plain = (fqbn: string) => fqbn.split(':').slice(0, 3).join(':');
export const kindOf = (view: View) => view.split('@')[0]!;
export const portOf = (view: View) => view.split('@')[1] ?? null;
/** Views that show a board's data, and so need its port. */
export const isLive = (view: View) => !['pins', 'memory', 'output'].includes(kindOf(view));

class App {
  spaces = $state<Space[]>([]);
  at = $state(0);
  boards = $state<Board[]>([]);
  known = $state.raw<[string, string][]>([]);
  panels = $state.raw<PanelInfo[]>([]);
  prefs = $state<Preferences>({ ...PREFERENCES });
  /** Counts up when the colours or fonts change, for everything that draws with them. */
  worn = $state(0);
  private wearing = '';
  warnings = $state('');
  boardLists = $state.raw<string[]>([]);
  status = $state('');
  action = $state.raw<Action | null>(null);
  phase = $state<string | null>(null);
  marks = $state.raw<Mark[]>([]);
  /** Counts the builds that had something to say, so that the editor goes to an error once. */
  found = 0;
  output = $state('');
  bar = $state<Bar | null>(null);
  /** Covers the editor and the views. */
  page = $state<'packages' | 'settings' | 'creator' | 'missing' | 'licences' | null>(null);
  /** What Libraries and boards shows. */
  shelf = $state<Shelf>('libraries');
  /** The module that is open in the module creator, or null for a new one. */
  making = $state.raw<PanelInfo | null>(null);
  questions = $state.raw<Question[]>([]);
  /** The versions the project asks for. */
  lock = $state.raw<Lock | null>(null);
  /** Source files outside the sketch, shown read-only: the path and its text. */
  outside = $state.raw<{ path: string; text: string; line: number } | null>(null);
  /** Goes up with every edit, so views that read the code know when to look again. */
  edits = $state(0);
  /** Headers that the last build did not find, and what the user wanted when it stopped. */
  absent = $state.raw<{ headers: string[]; mode: Mode }>({ headers: [], mode: 'verify' });
  /** What the search for libraries starts with. */
  lookup = '';
  /** Goes up when libraries or boards were installed or removed. */
  installed = $state(0);
  /** Goes up with every finished build. */
  built = $state(0);

  space = $derived(this.spaces[this.at]);
  board = $derived(this.boards.find((b) => b.port === this.space?.port) ?? awayBoard(this.space?.port));
  fqbn = $derived(this.fqbnOf(this.space, this.board));
  wire = $derived(this.wireOf(this.space?.port ?? ''));
  /** What the installed package says about the chosen board's pins. `missing` when there is no package. */
  about = $state.raw<{ fqbn: string; map: BoardMap | null; missing: boolean } | null>(null);
  map = $derived(this.about && this.about.fqbn === plain(this.fqbn ?? '') ? this.about.map : null);
  tint = $derived.by((): Rgb => {
    void this.worn;
    return look.tints[(this.space?.tint ?? 0) % look.tints.length]!;
  });

  /** Read by the draw loop; not reactive on purpose. */
  progress = 0;
  side = new Spring(1, css('--side'));
  open = new Spring(0, css('--open'), 190, 27);
  split = new Spring(0.5, css('--split'), 210, 24);
  /** Set by the window: carries the filled button over to the panel. */
  morph: () => Promise<void> = async () => this.open.to(1);
  /** Set by the editor: puts text that changed on disk into its model, and moves the cursor. */
  reload: (space: Space, name: string, text: string) => void = () => {};
  jump: (line: number, column: number) => void = () => {};
  format: () => unknown = () => {};
  /** Set in windows of their own, which pass their requests to the main window. */
  remote: ((name: string, ...args: unknown[]) => Promise<unknown>) | null = null;
  /** Set by the main window: passes data on to views in windows of their own. */
  relay: (port: string, batch: Batch) => void = () => {};

  /** Ports shown in windows of their own, by window. */
  popped = new Map<string, string>();

  private wires = new Map<string, Wire>();
  private dirty = new Map<string, { space: Space; name: string }>();
  private saveTimer = 0;
  private buildTimer = 0;
  /** Boards whose support is installed, so that background builds can work. */
  private buildable = new Set<string>();
  private started = false;

  // ---- start and settings

  async start() {
    const { ui, known, warnings, board_lists } = await backend.hello();
    this.known = known;
    this.warnings = warnings || 'default';
    this.boardLists = board_lists;
    type Old = Saved & { tool?: View };
    const saved = (ui ?? {}) as { spaces?: Old[]; at?: number; side?: number; split?: number; reduced?: boolean; prefs?: Partial<Preferences> };
    this.setPreferences({ ...(saved.reduced ? { reduced: true } : {}), ...saved.prefs });
    const lost: string[] = [];
    for (const { folder, tool, ...rest } of saved.spaces ?? []) {
      try {
        const sketch = await backend.openSketch(folder);
        const file = sketch.files.some((f) => f.name === rest.file) ? rest.file : sketch.files[0]!.name;
        this.spaces.push({ ...this.fresh(sketch), ...(tool ? { views: [tool] } : {}), ...rest, file });
      } catch {
        lost.push(folder);
      }
    }
    if (!this.spaces.length) this.spaces.push(this.fresh(await backend.openExample()));
    this.at = clamp(saved.at ?? 0, 0, this.spaces.length - 1);
    if (innerWidth >= 760) this.side.set(saved.side ?? 1);
    this.split.set(clamp(saved.split ?? 0.5, 0.3, 0.7));
    this.started = true;
    await Promise.all([this.refreshBoards(), this.refreshPanels()]);
    this.ready();
    if (lost.length) this.say(`${lost.join(', ')} could not be opened. It may have been moved.`);
    this.enter();
    setInterval(() => void this.refreshBoards(), 1500);
  }

  private fresh(sketch: Sketch): Space {
    return {
      sketch, file: sketch.files[0]!.name, port: null, tint: this.spaces.length, live: null, views: ['serial'], open: false, sizes: {},
      format: null, range: 40, speeds: {}, options: {}, programmer: '', pinned: null, fields: {}, settings: {},
    };
  }

  remember() {
    if (!this.started) return;
    const spaces: Saved[] = this.spaces.map(({ sketch, ...s }) => ({ ...s, folder: sketch.folder }));
    const ui = { spaces, at: this.at, side: this.side.target, split: this.split.target, prefs: this.prefs };
    backend.remember($state.snapshot(ui)).catch((e) => this.fail(e));
  }

  private prefsTimer = 0;
  setPreferences(change: Partial<Preferences>) {
    Object.assign(this.prefs, change);
    motion.reduced = this.prefs.reduced;
    document.documentElement.classList.toggle('still', this.prefs.reduced);
    const { theme, custom, codeFont, uiFont } = this.prefs;
    const wish = JSON.stringify([theme, custom, codeFont, uiFont]);
    if (wish !== this.wearing) {
      this.wearing = wish;
      wear({ theme, custom, codeFont, uiFont });
      this.worn++;
    }
    // A colour being dragged changes many times a second.
    clearTimeout(this.prefsTimer);
    this.prefsTimer = window.setTimeout(() => this.remember(), 250);
  }

  say(text: string, action: Action | null = null) {
    this.status = text;
    this.action = action;
  }

  fail(e: unknown, action: Action | null = null) {
    const p = problem(e);
    this.say(p.fix ? `${p.message} ${p.fix}` : p.message, action);
  }

  /** Asks inside the window. The answer is one of the choices, or null when the user closed the question. */
  ask(question: Omit<Question, 'done'>): Promise<string | null> {
    return new Promise((done) => {
      const q: Question = { ...question, done: (choice) => { this.questions = this.questions.filter((o) => o !== q); done(choice); } };
      this.questions = [...this.questions, q];
    });
  }

  private ready() {
    const b = this.board;
    if (!b) this.say('No board connected. Plug one in, or choose the simulator.', { label: 'Choose a board', run: () => (this.bar = 'boards') });
    else if (b.simulated) this.say(b.port === 'Simulator' ? 'Ready. The simulated board plays a radar demo.' : `Ready. ${b.port} plays in a loop.`);
    else if (b.away) this.say(`Run checks your code for ${b.name}. Plug one in to upload.`);
    else this.say(`Ready. ${b.name} on ${b.port}.`);
  }

  // ---- boards

  private fqbnOf(s: Space | undefined, board: Board | undefined): string | null {
    if (!s || !board?.fqbn) return null;
    const base = plain(board.fqbn);
    const chosen = Object.entries(s.options[base] ?? {}).map(([k, v]) => `${k}=${v}`).join(',');
    return chosen ? `${base}:${chosen}` : board.fqbn;
  }

  /** Runs again when the board, its options or the installed packages change. */
  async lookUpPins(fqbn: string | null, still: () => boolean) {
    if (!fqbn) return void (this.about = null);
    const found = await backend.boardDetails(fqbn).then((d) => ({ map: d.map, missing: false }), () => ({ map: null, missing: true }));
    if (still()) this.about = { fqbn: plain(fqbn), ...found };
  }

  private async refreshBoards() {
    if (this.phase) return; // a board resets during an upload and may vanish for a moment
    let boards: Board[];
    try {
      boards = await backend.boards();
    } catch {
      return;
    }
    if (this.phase) return;
    const before = this.boards;
    if (JSON.stringify(before) !== JSON.stringify(boards)) this.boards = boards;
    // Boards that were plugged back in are read again.
    for (const w of this.wires.values()) if (w.wanted && !w.connected && boards.some((b) => b.port === w.port)) void this.connect(w.port);
    const s = this.space;
    if (!s) return;
    const added = boards.filter((b) => !b.simulated && !before.some((o) => o.port === b.port));
    if (s.port === null) {
      const real = boards.find((b) => !b.simulated);
      if (real) this.useBoard(real);
      else s.port = boards.find((b) => b.simulated)?.port ?? null;
    } else if (added[0]?.fqbn && awayBoard(s.port) && plain(added[0].fqbn) === plain(awayBoard(s.port)!.fqbn!)) {
      this.useBoard(added[0]); // the board that was chosen before it was plugged in
    } else if (added[0] && (before.length || awayBoard(s.port)) && s.port !== added[0].port && !this.wireOf(added[0].port).wanted) {
      const board = added[0];
      this.say(`${board.name} was plugged in on ${board.port}.`, { label: 'Use it', run: () => this.useBoard(board) });
    }
  }

  useBoard(board: Board) {
    const s = this.space;
    if (!s || this.phase) return;
    const old = s.port;
    const live = !!old && this.wireOf(old).wanted;
    s.port = board.port;
    s.format = null;
    if (old && old !== board.port) this.releaseUnused(old);
    this.marks = [];
    this.remember();
    this.ready();
    if (!board.fqbn && !board.simulated) {
      this.say(`Which board is on ${board.port}? Its USB chip is used by several.`, { label: 'Choose', run: () => (this.bar = 'kinds') });
      this.bar = 'kinds';
    } else if (live || (s.open && s.views.some(isLive))) void this.connect();
  }

  /** Chooses a kind of board that is not plugged in. */
  useAway(fqbn: string, name: string) {
    this.useBoard({ port: `${AWAY}${fqbn}|${name}`, fqbn, name, simulated: false, away: true });
  }

  /** What to try when a board is plugged in but not in the list. */
  async helpFind() {
    await this.ask({
      title: 'Your board is not listed?', text: 'The app lists every board that Windows sees as a USB serial port, a second or two after it is plugged in. If yours is missing, try another USB cable first: many only charge. Then try another USB port. If it is still missing, open Device Manager. An entry with a yellow sign means the driver is missing, usually CH340 or CP210x.', choices: ['Close'],
    });
  }

  async setKind(fqbn: string) {
    const port = this.space?.port;
    if (!port) return;
    await backend.pickBoard(port, fqbn).catch((e) => this.fail(e));
    await this.refreshBoards();
    this.ready();
  }

  /** All boards that could be on a port: the common ones and everything installed. */
  async allBoards(): Promise<[string, string][]> {
    const more = await backend.allBoards().catch(() => []);
    return [...this.known, ...more.filter(([fqbn]) => !this.known.some((k) => k[0] === fqbn))];
  }

  setOption(id: string, value: string, isDefault: boolean) {
    const s = this.space;
    if (!s || !this.board?.fqbn) return;
    const chosen = { ...s.options[plain(this.board.fqbn)], [id]: value };
    if (isDefault) delete chosen[id];
    s.options[plain(this.board.fqbn)] = chosen;
    this.marks = [];
    this.remember();
  }

  // ---- serial

  wireOf(port: string): Wire {
    let wire = this.wires.get(port);
    if (!wire) this.wires.set(port, (wire = new Wire(port)));
    return wire;
  }

  /** Opens the port, or waits for the attempt that is already running. */
  connect(port = this.space?.port ?? ''): Promise<boolean> {
    const wire = this.wireOf(port);
    wire.connecting ??= this.openPort(wire).finally(() => (wire.connecting = null));
    return wire.connecting;
  }

  /** The sketch that belongs to a port: the one in front if it can be. */
  private owner(port: string): Space | undefined {
    return this.space?.port === port ? this.space : this.spaces.find((s) => s.port === port);
  }

  private async openPort(wire: Wire): Promise<boolean> {
    const { port } = wire;
    if (this.remote) return wire.connected;
    if (!this.boards.some((b) => b.port === port)) return false;
    if (wire.connected) return true;
    const s = this.owner(port) ?? this.space;
    if (!s) return false;
    wire.wanted = true;
    wire.reset();
    try {
      wire.baud = await backend.connect(port, this.mainText(s), s.speeds[port] ?? null, s.port === port ? s.format : null, (b) => this.receive(wire, b));
      if (!wire.wanted) return false; // released in the meantime
      wire.connected = true;
      return true;
    } catch (e) {
      wire.wanted = false;
      this.fail(e, { label: 'Try again', run: () => void this.connect(port) });
      return false;
    }
  }

  release(port: string) {
    const wire = this.wireOf(port);
    if (!wire.wanted && !wire.connected) return;
    wire.wanted = wire.connected = wire.recording = false;
    wire.reset();
    backend.disconnect(port).catch((e) => this.fail(e));
  }

  /** Frees a port that no open sketch needs any more. */
  releaseUnused(port: string) {
    if (![...this.popped.values()].includes(port) && !this.spaces.some((s) => s.port === port || s.views.some((v) => portOf(v) === port))) this.release(port);
  }

  private async reconnect(port: string) {
    this.release(port);
    await this.connect(port);
  }

  setSpeed(port: string, speed: number | null) {
    const s = this.owner(port) ?? this.space;
    if (!s) return;
    if (speed) s.speeds[port] = speed;
    else delete s.speeds[port];
    this.remember();
    void this.reconnect(port);
  }

  private receive(wire: Wire, batch: Batch) {
    if (!wire.wanted) return;
    this.relay(wire.port, batch);
    this.take(wire, batch);
    if (batch.state?.is === 'closed') {
      wire.connected = wire.recording = false;
      this.say(`${batch.state.why} It reconnects when you plug the board back in.`);
    }
    const s = this.owner(wire.port);
    if (!s) return;
    if (batch.unclear.length && !wire.offer) {
      const names: Record<Format, string> = {
        radar: 'Angle and whole distance', 'radar-decimal': 'Angle and decimal distance', csv: 'Numbers in columns', labels: 'Named values', 'json-lines': 'JSON',
      };
      const readAs = (format: Format) => () => {
        s.format = format;
        this.remember();
        void this.reconnect(wire.port);
      };
      wire.offer = { text: 'This data can be read in two ways.', choices: batch.unclear.map((f) => ({ label: names[f], run: readAs(f) })) };
    }
    if (batch.format) wire.suits = batch.format[1];
    if (wire.suits && wire.fields.length) {
      this.suggest(s, wire, wire.suits);
      wire.suits = null;
    }
    if (/Backtrace:|register dump/.test(batch.text)) this.explain(s, wire);
  }

  /** What the main window and a window of its own have in common. */
  take(wire: Wire, batch: Batch) {
    if (batch.state?.is === 'resumed') {
      wire.stream.clear();
      wire.crash = null;
    }
    wire.stream.add(batch, performance.now());
    const latest = batch.readings.at(-1)?.fields;
    if (latest && (latest.length !== wire.fields.length || latest.some((f, i) => f.name !== wire.fields[i]))) wire.fields = latest.map((f) => f.name);
  }

  /** Asks the first time. The answer is kept for the project. */
  private suggest(s: Space, wire: Wire, suits: 'radar' | 'plot') {
    // A panel whose inputs are all there by name knows the data better than a plot does.
    const known = this.panels.filter((p) => {
      const needed = p.inputs.filter((i) => !i.optional);
      const found = match(p.inputs, wire.fields.filter((n) => !/^value\d+$/.test(n)));
      return needed.length > 1 && needed.every((i) => found[i.id]);
    });
    const grids = suits === 'plot' && wire.fields.length >= 16 ? this.panels.filter((p) => p.built_in && ['heatmap', 'matrix'].includes(p.id)) : [];
    const views = suits === 'radar' ? ['radar'] : [...known, ...grids].map((p) => `ext:${p.id}`).slice(0, 3);
    if (!views.length) views.push('plot');
    if (s.live || (s.open && views.some((v) => s.views.includes(v)))) return;
    const choose = (live: View) => () => {
      s.live = live;
      wire.offer = null;
      this.show(live);
    };
    const text = suits === 'radar' ? 'This looks like a radar sweep.' : known.length ? `This looks like data for ${known[0]!.name}.`
      : grids.length ? 'These could be the cells of a grid.' : 'These are numbers that can be plotted.';
    wire.offer = { text, choices: [...views.map((v) => ({ label: `Open ${this.title(v)}`, run: choose(v) })), { label: 'Keep Serial', run: choose('serial') }] };
  }

  private explaining = 0;
  /** The board printed a crash: names the lines that led to it. */
  private explain(s: Space, wire: Wire) {
    clearTimeout(this.explaining);
    this.explaining = window.setTimeout(async () => {
      const board = this.boards.find((b) => b.port === wire.port);
      if (!board?.fqbn) return;
      try {
        const crash = await backend.decodeCrash(s.sketch.folder, board.fqbn, wire.port, wire.stream.tail(120));
        if (!crash) return;
        wire.crash = crash;
        if (this.space === s) this.say(`The board crashed. ${crash.meaning || crash.reason}`, s.open && s.views.includes('serial') ? null : { label: 'Show where', run: () => this.show('serial') });
      } catch (e) {
        this.fail(e);
      }
    }, 300);
  }

  sendTo(port: string, text: string): Promise<unknown> {
    if (this.remote) return this.remote('sendTo', port, text);
    return backend.send(port, text).catch((e) => this.fail(e));
  }

  async record(wire: Wire) {
    if (wire.recording) {
      wire.recording = false;
      return backend.stopRecording(wire.port).then(() => this.say('The recording is saved. “Play a recording” in the command bar plays it like a board.')).catch((e) => this.fail(e));
    }
    const path = await save({ title: 'Record serial data', defaultPath: 'recording.jsonl', filters: [{ name: 'Recording', extensions: ['jsonl'] }] });
    if (path) await backend.record(wire.port, path).then(() => (wire.recording = true)).catch((e) => this.fail(e));
  }

  async replay() {
    const path = await open({ title: 'Play a recording', filters: [{ name: 'Recording', extensions: ['jsonl'] }] });
    if (!path) return;
    try {
      const port = await backend.replay(path);
      await this.refreshBoards();
      const board = this.boards.find((b) => b.port === port);
      if (board) this.useBoard(board);
      this.show('serial');
    } catch (e) {
      this.fail(e);
    }
  }

  /** Saves what is in Serial: the text with its times, or the values as a table. */
  async exportSerial(wire: Wire) {
    const path = await save({ title: 'Save serial data', defaultPath: 'serial.txt', filters: [{ name: 'Text with times', extensions: ['txt'] }, { name: 'Values as a table', extensions: ['csv'] }] });
    if (!path) return;
    const { lines, readings } = wire.stream;
    const names = [...new Set(readings.flatMap((r) => r.fields.map((f) => f.name)))];
    const cell = (v: string) => (/[",\n]/.test(v) ? `"${v.replaceAll('"', '""')}"` : v);
    const table = () => [['time_ms', ...names.map(cell)], ...readings.map((r) => [Math.round(r.t - readings[0]!.t), ...names.map((n) => r.fields.find((f) => f.name === n)?.value ?? '')])].map((r) => r.join(',')).join('\n');
    const text = path.toLowerCase().endsWith('.csv') ? table() : lines.map((l) => `${clock(l.t)}  ${l.text}`).join('\n');
    await backend.saveText(path, `${text}\n`).then(() => this.say(`Saved ${path}.`)).catch((e) => this.fail(e));
  }

  // ---- views

  title(view: View): string {
    const kind = kindOf(view);
    const name = VIEWS[kind] ?? this.panelOf(view)?.name ?? kind.slice(4);
    return portOf(view) ? `${name}, ${portOf(view)}` : name;
  }

  panelOf(view: View): PanelInfo | undefined {
    const kind = kindOf(view);
    return kind.startsWith('ext:') ? this.panels.find((p) => p.id === kind.slice(4)) : undefined;
  }

  isShown(view: View): boolean {
    return !!this.space?.open && this.space.views.includes(view);
  }

  show(view: View, toggle = false) {
    const s = this.space;
    if (!s) return;
    this.page = null;
    if (this.isShown(view)) return toggle ? this.close(view) : undefined;
    if (isLive(view)) {
      const port = portOf(view) ?? s.port ?? '';
      if (!this.boards.some((b) => b.port === port)) return this.ready();
      void this.connect(port);
    }
    const views = s.open ? s.views.slice() : [];
    // Serial stays at the bottom. When it gets crowded, the oldest view makes room.
    if (views.length >= TOGETHER) views.shift();
    const serial = views.findIndex((v) => kindOf(v) === 'serial');
    views.splice(kindOf(view) === 'serial' || serial < 0 ? views.length : serial, 0, view);
    s.views = views;
    s.open = true;
    this.open.to(1);
    this.remember();
  }

  close(view: View) {
    const s = this.space;
    if (!s) return;
    // The last view stays while the panel slides away.
    if (s.views.length > 1) s.views = s.views.filter((v) => v !== view);
    else {
      s.open = false;
      this.open.to(0);
    }
    const port = portOf(view);
    if (port && !s.views.some((v) => portOf(v) === port)) this.releaseUnused(port);
    this.remember();
  }

  async popOut(view: View) {
    const s = this.space;
    if (!s) return;
    const port = portOf(view) ?? s.port ?? '';
    const query = new URLSearchParams({ view: `${kindOf(view)}@${port}`, folder: s.sketch.folder });
    try {
      // The window takes a moment to ask for its data. The port must not be closed before.
      this.popped.set(query.toString(), port);
      await backend.popOut(query.toString(), `${this.title(view)} – ${s.sketch.name}`);
      this.close(view);
    } catch (e) {
      this.fail(e);
    }
  }

  go(index: number) {
    if (index === this.at || !this.spaces[index] || this.phase) return;
    void this.saveAll();
    this.at = index;
    this.page = this.outside = null;
    this.marks = [];
    this.output = '';
    this.remember();
    void this.refreshBoards().then(() => {
      this.ready();
      this.enter();
    });
  }

  /** A sketch comes to the front. */
  private enter() {
    const s = this.space;
    if (!s) return;
    this.open.to(s.open ? 1 : 0);
    if (s.open) for (const v of s.views.filter(isLive)) void this.connect(portOf(v) ?? s.port ?? '');
    this.lock = null;
    void this.checkPins(s);
  }

  // ---- panels

  async refreshPanels() {
    this.panels = await backend.panels().catch(() => this.panels);
  }

  private async pickPanel(add: () => Promise<string | null>) {
    try {
      const id = await add();
      if (!id) return;
      await this.refreshPanels();
      this.show(`ext:${id}`);
    } catch (e) {
      this.fail(e);
    }
  }

  addPanelFrom = (path: string) => this.pickPanel(() => backend.addPanel(path));
  async addPanel(folder: boolean) {
    const path = await open(folder ? { title: 'Add a module from its folder', directory: true } : { title: 'Add a module', filters: [{ name: 'Module', extensions: ['zip'] }] });
    if (path) await this.addPanelFrom(path);
  }

  makeModule(panel: PanelInfo | null = null) {
    this.making = panel;
    this.page = 'creator';
  }

  /** The uninstaller asks once more, and what to do with the data. */
  async uninstall() {
    const yes = await this.ask({
      title: 'Uninstall BenchIDE?', text: 'BenchIDE closes and its uninstaller opens. Sketches that you saved in your own folders are never touched. If you also choose to delete the application data there, your example sketches and modules are first copied to Documents.', choices: ['Uninstall', 'Keep it'],
    });
    if (yes !== 'Uninstall' || !(await this.saveAll())) return;
    await backend.uninstall().then(() => getCurrentWindow().close(), (e) => this.fail(e));
  }

  browseModules() {
    this.shelf = 'panels';
    this.page = 'packages';
  }

  /** Adds one of the example modules. It is the user's from then on, and can be changed. */
  async addExample(e: Example) {
    try {
      await backend.saveModule(manifestOf(e.id, e.name, '1.0.0', e.pieces), codeOf(e.pieces), null, true, true);
      await this.refreshPanels();
      this.say(`“${e.name}” is added.`, { label: 'Open it', run: () => this.show(`ext:${e.id}`) });
    } catch (error) {
      this.fail(error);
    }
  }

  async sharePanel(p: PanelInfo) {
    const path = await save({ title: `Share “${p.name}”`, defaultPath: `${p.id}.zip`, filters: [{ name: 'Module', extensions: ['zip'] }] });
    if (path) await backend.shareModule(p.id, path).then(() => this.say(`“${p.name}” is in ${path}. Others add it under Modules, Add from a zip.`), (e) => this.fail(e));
  }

  async createPanel() {
    const path = await save({ title: 'New module', defaultPath: 'my-module' });
    if (!path) return;
    await this.pickPanel(async () => {
      const folder = await backend.createPanel(path);
      this.say(`Your module is in ${folder}. Edit panel.js in any editor; the module here reloads when you save.`);
      return folder.split(/[\\/]/).pop()!;
    });
  }

  async removePanel(id: string) {
    const panel = this.panels.find((p) => p.id === id);
    if (panel?.pieces?.length && !EXAMPLES.some((e) => e.id === id)) {
      const yes = await this.ask({ title: `Delete “${panel.name}”?`, text: 'It was made in the module creator and is only on this computer. Share it first to keep a copy.', choices: ['Delete it', 'Keep it'] });
      if (yes !== 'Delete it') return;
    }
    for (const s of this.spaces) {
      s.views = s.views.filter((v) => kindOf(v) !== `ext:${id}`);
      if (!s.views.length) [s.views, s.open] = [['serial'], false];
      if (s.live === `ext:${id}`) s.live = null;
    }
    if (this.space && !this.space.open) this.open.to(0);
    await backend.removePanel(id).catch((e) => this.fail(e));
    await this.refreshPanels();
    this.remember();
  }

  /** Whether a panel may do something. Asks the first time. Built-in panels may send; loading maps is always asked. */
  private asking = new Map<string, Promise<boolean>>();
  private allowed(panel: PanelInfo, permission: 'send' | 'map'): Promise<boolean> {
    if (!panel.permissions.includes(permission)) return Promise.resolve(false);
    if (permission === 'map' && panel.built_in ? this.prefs.maps : panel.allowed.includes(permission)) return Promise.resolve(true);
    const key = `${panel.id} ${permission}`;
    let answer = this.asking.get(key);
    if (!answer) {
      answer = this.ask(permission === 'send'
        ? { title: `Let “${panel.name}” send to your board?`, text: 'It can then send any text to the board that its view shows. You can take this back by removing the module.', choices: ['Allow', 'Refuse'] }
        : { title: `Let “${panel.name}” load maps?`, text: 'Map images come from openstreetmap.org, which then learns roughly where the shown place is. They are kept on this computer.', choices: ['Allow', 'Refuse'] },
      ).then(async (choice) => {
        if (choice !== 'Allow') return false; // asked again only after the panel is reopened
        this.asking.delete(key);
        if (panel.built_in) this.setPreferences({ maps: true });
        else {
          await backend.allowPanel(panel.id, permission);
          await this.refreshPanels();
        }
        return true;
      });
      this.asking.set(key, answer);
    }
    return answer;
  }
  /** A refusal holds until the panel is opened again. */
  forgetRefusals(id: string) {
    for (const key of [...this.asking.keys()]) if (key.startsWith(`${id} `)) this.asking.delete(key);
  }

  async panelSend(id: string, port: string, text: string): Promise<unknown> {
    if (this.remote) return this.remote('panelSend', id, port, text);
    const panel = this.panels.find((p) => p.id === id);
    if (panel && (await this.allowed(panel, 'send'))) return this.sendTo(port, text.slice(0, 2000));
  }

  async panelTile(id: string, z: number, x: number, y: number): Promise<ArrayBuffer> {
    if (this.remote) return this.remote('panelTile', id, z, x, y) as Promise<ArrayBuffer>;
    const panel = this.panels.find((p) => p.id === id);
    if (!panel || !(await this.allowed(panel, 'map'))) throw new Error('Maps are not allowed for this module.');
    return backend.tile(z, x, y).catch((e) => { throw new Error(problem(e).message); });
  }

  /** Keeps what the user set in a view with the project. */
  saveView(folder: string, kind: string, change: { fields?: Record<string, string>; settings?: Record<string, Value>; range?: number }) {
    if (this.remote) void this.remote('saveView', folder, kind, change);
    const s = this.spaces.find((o) => o.sketch.folder === folder);
    if (!s) return;
    if (change.fields) s.fields[kind] = change.fields;
    if (change.settings) s.settings[kind] = change.settings;
    if (change.range) s.range = change.range;
    if (!this.remote) this.remember();
  }

  // ---- sketches

  add(sketch: Sketch) {
    const known = this.spaces.findIndex((s) => s.sketch.folder === sketch.folder);
    if (known < 0) this.spaces.push(this.fresh(sketch));
    this.page = null;
    this.go(known < 0 ? this.spaces.length - 1 : known);
    this.remember();
  }

  async openSketch() {
    const path = await open({ title: 'Open a sketch', filters: [{ name: 'Arduino sketch', extensions: ['ino'] }] });
    if (!path) return;
    try {
      this.add(await backend.openSketch(path));
    } catch (e) {
      const file = path.split(/[\\/]/).pop()!;
      const folder = path.split(/[\\/]/).at(-2);
      if (!/\.ino$/i.test(file) || folder === file.slice(0, -4)) return this.fail(e);
      const yes = await this.ask({
        title: `Make a folder for ${file}?`, text: 'Every sketch needs a folder of the same name. BenchIDE can make one beside this file and put a copy in it. Your file stays as it is.', choices: ['Make it', 'Cancel'],
      });
      if (yes === 'Make it') await backend.adoptSketch(path).then((s) => this.add(s)).catch((e) => this.fail(e));
    }
  }

  /** Makes a file of this sketch a program of its own, in a folder beside this one. */
  async splitFile(name: string) {
    const s = this.space;
    if (!s || this.phase) return;
    try {
      if (!(await this.saveAll())) return;
      const own = await backend.splitSketch(s.sketch.folder, name);
      s.sketch.files = s.sketch.files.filter((f) => f.name !== name);
      if (s.file === name) s.file = s.sketch.files[0]!.name;
      this.add(own);
      this.say(`${own.name} is now its own sketch. Run uploads only the sketch you are in.`);
    } catch (e) {
      this.fail(e);
    }
  }

  /** The copy takes the place of this sketch in the sidebar. The old folder stays. */
  async copyElsewhere() {
    const s = this.space;
    if (!s || this.phase) return;
    const path = await save({ title: 'Copy this sketch to', defaultPath: s.sketch.name });
    if (!path) return;
    try {
      if (!(await this.saveAll())) return;
      const old = s.sketch.folder;
      const copy = await backend.copySketch(old, path);
      s.file = copy.files[0]!.name;
      s.sketch = copy;
      this.marks = [];
      this.remember();
      this.say(`You now work in ${copy.folder}. The sketch in ${old} stays as it was.`);
    } catch (e) {
      this.fail(e);
    }
  }

  /** Files that are compiled into the program, in the order of the sidebar. */
  get parts(): string[] {
    return this.space?.sketch.files.map((f) => f.name).filter((n) => !/\.(md|txt)$/i.test(n)) ?? [];
  }

  async newSketch() {
    const path = await save({ title: 'New sketch', defaultPath: 'my-sketch' });
    if (path) await backend.newSketch(path).then((s) => this.add(s)).catch((e) => this.fail(e));
  }

  /** From a board or a library by its path, or one of the app's own by its name. */
  async openExample(path?: string, name?: string) {
    await (path ? backend.copyExample(path) : backend.openExample(name)).then((s) => this.add(s)).catch((e) => this.fail(e));
  }

  async newFile(name: string) {
    const s = this.space;
    if (!s || !name) return;
    try {
      if (/\.ino$/i.test(name)) {
        const own = name.slice(0, -4);
        const answer = await this.ask({
          title: `Is ${own} a program of its own?`, text: `All files in a sketch become one program and are uploaded together. Choose “Its own sketch” for a separate program with its own setup() and loop(). Choose “Part of ${s.sketch.name}” to spread one program over several files.`, choices: ['Its own sketch', `Part of ${s.sketch.name}`],
        });
        if (!answer) return;
        if (answer === 'Its own sketch') {
          const cut = Math.max(s.sketch.folder.lastIndexOf('/'), s.sketch.folder.lastIndexOf('\\'));
          return this.add(await backend.newSketch(s.sketch.folder.slice(0, cut + 1) + own));
        }
      }
      if (!(await this.saveAll())) return;
      const sketch = await backend.addFile(s.sketch.folder, name);
      s.sketch.files = sketch.files;
      this.pickFile(sketch.files.find((f) => f.name.toLowerCase() === name.toLowerCase())?.name ?? sketch.files.at(-1)!.name);
    } catch (e) {
      this.fail(e);
    }
  }

  /** Takes a sketch out of the sidebar. Its files stay where they are. */
  async forget() {
    if (this.spaces.length < 2 || this.phase) return this.say('This is the only open sketch. Open or make another one first.');
    await this.saveAll();
    const [gone] = this.spaces.splice(this.at, 1);
    if (gone?.port) this.releaseUnused(gone.port);
    this.at = Math.min(this.at, this.spaces.length - 1);
    this.marks = [];
    this.remember();
    await this.refreshBoards();
    this.ready();
    this.enter();
  }

  pickFile(name: string) {
    if (this.space) this.space.file = name;
    this.page = this.outside = null;
    this.remember();
  }

  /** Opens a place in the code, inside the sketch or in a library. */
  async goto(path: string, line: number, column = 1) {
    const s = this.space;
    if (!s) return;
    const file = this.inSketch(s, path);
    if (s.sketch.files.some((f) => f.name === file)) {
      this.pickFile(file);
      await Promise.resolve();
      this.jump(line, column);
      return;
    }
    await backend.readSource(path).then((text) => { this.page = null; this.outside = { path, text, line }; }).catch((e) => this.fail(e));
  }

  private inSketch(s: Space, path: string): string {
    const [folder, file] = [s.sketch.folder, path].map((p) => p.replaceAll('\\', '/')) as [string, string];
    return file.toLowerCase().startsWith(`${folder.toLowerCase()}/`) ? file.slice(folder.length + 1) : file;
  }

  mainText(s: Space): string {
    return s.sketch.files[0]?.text ?? '';
  }

  edited(space: Space, name: string, text: string, changes?: Edit[]) {
    const file = space.sketch.files.find((f) => f.name === name);
    if (!file || file.text === text) return;
    file.text = text;
    this.edits++;
    if (this.marks.length) this.marks = changes ? shift(this.marks, name, changes) : this.marks.filter((m) => m.file !== name);
    this.dirty.set(`${space.sketch.folder}/${name}`, { space, name });
    clearTimeout(this.saveTimer);
    this.saveTimer = window.setTimeout(() => void this.saveAll(), AUTOSAVE);
    clearTimeout(this.buildTimer);
    this.buildTimer = window.setTimeout(() => void this.buildQuietly(), BACKGROUND_BUILD);
  }

  /** True when everything is on disk. */
  async saveAll(): Promise<boolean> {
    clearTimeout(this.saveTimer);
    for (const [key, { space, name }] of [...this.dirty]) {
      const text = space.sketch.files.find((f) => f.name === name)?.text ?? '';
      try {
        await backend.saveFile(space.sketch.folder, name, text);
        // Typing may have gone on while the file was being written.
        if (space.sketch.files.find((f) => f.name === name)?.text === text) this.dirty.delete(key);
      } catch (e) {
        this.fail(e, { label: 'Save again', run: () => void this.saveAll() });
        return false;
      }
    }
    return true;
  }

  /** Another program may have changed the files while this window was in the background. */
  async lookAgain() {
    const s = this.space;
    if (!s) return;
    try {
      const sketch = await backend.openSketch(s.sketch.folder);
      const mine = (name: string) => this.dirty.has(`${s.sketch.folder}/${name}`);
      for (const f of sketch.files) {
        const old = s.sketch.files.find((o) => o.name === f.name);
        if (old && old.text !== f.text && !mine(f.name)) {
          old.text = f.text;
          this.edits++;
          this.reload(s, f.name, f.text);
        }
      }
      const kept = s.sketch.files.filter((f) => mine(f.name) && !sketch.files.some((n) => n.name === f.name));
      s.sketch.files = [...sketch.files.map((f) => s.sketch.files.find((o) => o.name === f.name) ?? f), ...kept];
      if (!s.sketch.files.some((f) => f.name === s.file)) s.file = s.sketch.files[0]!.name;
    } catch {
      this.say(`${s.sketch.name} is no longer in ${s.sketch.folder}. Your text is still here; save it somewhere before closing.`);
    }
  }

  /** Adds the file that reports pin levels, or brings it up to date with the pins the sketch uses. */
  async addPinHelper() {
    const s = this.space;
    const main = s?.sketch.files[0];
    if (!s || !main) return;
    const text = withHelper(main.text);
    if (!text) return this.say('This sketch has no loop() to report from.');
    const pins = pinsOf(s.sketch.files.filter((f) => f.name !== HELPER).map((f) => f.text).join('\n'), this.fqbn, this.map).filter((p) => p.use);
    try {
      if (!s.sketch.files.some((f) => f.name === HELPER)) s.sketch.files = (await backend.addFile(s.sketch.folder, HELPER)).files.map((f) => s.sketch.files.find((o) => o.name === f.name) ?? f);
      for (const [name, next] of [[HELPER, helper(pins)], [main.name, text]] as const) {
        this.reload(s, name, next);
        this.edited(s, name, next);
      }
      this.say(`${HELPER} was added to the sketch. Run it to see the levels.`);
    } catch (e) {
      this.fail(e);
    }
  }

  // ---- versions

  private async checkPins(s: Space) {
    const lock = await backend.pinned(s.sketch.folder).catch(() => null);
    if (this.space !== s) return;
    this.lock = lock;
    if (lock && s.pinned === null) {
      this.say(`This project was pinned to ${this.versions(lock)}.`, { label: 'Use those versions', run: () => void this.restore() });
    }
  }

  versions(lock: Lock): string {
    const all = [...lock.platforms, ...lock.libraries].map((p) => `${p.name} ${p.version}`);
    return all.length > 3 ? `${all.slice(0, 3).join(', ')} and ${all.length - 3} more` : all.join(', ') || 'fixed versions';
  }

  async restore() {
    const [s, lock] = [this.space, this.lock];
    if (!s || !lock) return;
    if (await this.task('Restoring', (on) => backend.restore(s.sketch.folder, lock.profile, on))) {
      s.pinned = true;
      this.remember();
      this.say('Builds now use the pinned versions.');
    }
  }

  async pin() {
    const s = this.space;
    if (!s || !this.fqbn) return this.ready();
    const work = { ...this.work(s, this.fqbn), profile: null };
    if (await this.task('Pinning', async (on) => { this.lock = await backend.pin(work, on); })) {
      s.pinned = true;
      this.remember();
      this.say(`Pinned ${this.versions(this.lock!)}. The versions are in sketch.yaml.`);
    }
  }

  async unpin() {
    const s = this.space;
    if (!s) return;
    try {
      await backend.unpin(s.sketch.folder);
      s.pinned = false;
      this.lock = null;
      this.remember();
      this.say('Builds use the installed versions again.');
    } catch (e) {
      this.fail(e);
    }
  }

  // ---- building and uploading

  work(s: Space, fqbn: string): Work {
    return {
      sketch: s.sketch.folder, fqbn, port: awayBoard(s.port) ? '' : (s.port ?? ''), speed: s.speeds[s.port ?? ''] ?? null,
      files: Object.fromEntries(s.sketch.files.map((f) => [f.name, f.text])), profile: s.pinned && this.lock ? this.lock.profile : null,
    };
  }

  /** Something long with a progress bar on the button. True when it worked. */
  async task(phase: string, run: (on: (i: Install) => void) => Promise<unknown>): Promise<boolean> {
    if (this.phase) return false;
    this.phase = phase;
    this.verifyOnly = true;
    this.action = null;
    try {
      await run((i) => {
        this.progress = i.total ? i.done / i.total : this.progress;
        this.status = i.total ? `${i.label}, ${(i.done / 1e6).toFixed(0)} of ${(i.total / 1e6).toFixed(0)} MB` : i.label;
      });
      return true;
    } catch (e) {
      this.fail(e);
      return false;
    } finally {
      this.phase = null;
      this.progress = 0;
    }
  }

  private async buildQuietly() {
    const s = this.space;
    const fqbn = this.fqbn;
    if (!s || !fqbn || this.phase || !this.buildable.has(plain(fqbn))) return;
    const edits = this.edits;
    try {
      const compiled = await backend.compile(this.work(s, fqbn), true, () => {});
      if (this.edits === edits && this.space === s && !this.phase) this.mark(s, { diagnostics: compiled?.warnings ?? [], output: '' });
    } catch (e) {
      // Half-typed code is wrong most of the time, so a quiet build only marks the line.
      if (this.edits === edits && this.space === s && !this.phase) this.mark(s, problem(e));
    }
  }

  private mark(s: Space, p: Pick<Problem, 'diagnostics' | 'output'> & { headers?: string[] }, mode?: Mode) {
    this.found++;
    const headers = p.headers ?? [];
    // A check while typing changes nothing in the open page, nor what the user wanted.
    if (mode || headers.join() !== this.absent.headers.join()) this.absent = { headers, mode: mode ?? 'verify' };
    this.marks = p.diagnostics.map((d) => {
      const file = this.inSketch(s, d.file);
      const text = s.sketch.files.find((f) => f.name === file)?.text;
      return text === undefined ? { ...d, file } : settle({ ...d, file }, text);
    });
    this.output = p.output;
  }

  private step = (step: Step) => {
    // Compiling, then the four upload phases, on one bar.
    const from: Record<string, [number, number]> = {
      Compiling: [0, 0.5], Connecting: [0.5, 0.56], Comparing: [0.56, 0.66], Writing: [0.66, 0.9], Verifying: [0.9, 1],
    };
    const [a, b] = from[step.phase] ?? [0, 1];
    this.phase = step.phase;
    this.progress = this.verifyOnly ? step.part : a + (b - a) * step.part;
  };
  private verifyOnly = false;

  /** True when it worked. */
  async run(mode: Mode = 'run'): Promise<boolean> {
    const s = this.space;
    const board = this.board;
    if (!s || this.phase) return false;
    if (!board) return this.ready(), false;
    const fqbn = this.fqbn;
    if (!fqbn) return (this.bar = 'kinds'), false;
    const wire = this.wire;
    this.verifyOnly = mode === 'verify' || !!board.away;
    wire.rewind = wire.hold = null;
    this.page = null;
    this.marks = [];
    this.progress = 0;
    this.phase = 'Compiling';
    this.say(`Compiling for ${board.name}`);
    clearTimeout(this.buildTimer);
    try {
      if (!(await this.saveAll())) return false;
      let note = '';
      try {
        const compiled = await backend.compile(this.work(s, fqbn), false, this.step);
        this.buildable.add(plain(fqbn));
        this.built++;
        const flash = compiled?.sections[0];
        if (flash) note = `${flash.size.toLocaleString('en')} bytes, ${Math.round((100 * flash.size) / flash.max)}% of flash`;
        if (compiled?.warnings.length) {
          this.mark(s, { diagnostics: compiled.warnings, output: compiled.warnings.map((w) => `${w.file}:${w.line}: ${w.message}`).join('\n') });
          note += `, ${compiled.warnings.length} ${compiled.warnings.length === 1 ? 'warning' : 'warnings'}`;
        }
      } catch (e) {
        const p = problem(e);
        if (!(board.simulated && p.missing && mode !== 'verify')) return this.refuse(s, p, mode), false;
        note = `Your code was not compiled: support for ${board.name} is not installed.`;
      }
      if (mode === 'verify') return this.say(`Compiled: ${note || 'done'}.`), true;
      if (board.away) return this.say(`Compiled for ${board.name}: ${note || 'done'}. Plug one in to upload.`, { label: 'Not listed?', run: () => void this.helpFind() }), false;
      if (!(await this.connect())) return false;
      const done = board.simulated ? await backend.simulate(board.port, this.step) : await backend.upload(this.work(s, fqbn), this.step);
      wire.baud = done.baud;
      this.say(this.report(done, board, note));
      // The upload is over: the button is free again while the panel grows out of it.
      this.phase = null;
      if (mode === 'run') await this.reveal(s);
      return true;
    } catch (e) {
      const { output } = problem(e);
      if (output) this.output = output;
      this.fail(e, output ? { label: 'Show details', run: () => this.show('output') } : { label: 'Try again', run: () => void this.run(mode) });
      return false;
    } finally {
      this.phase = null;
      this.progress = 0;
      this.remember();
    }
  }

  private async reveal(s: Space) {
    if (s.open && (s.live ? s.views.includes(s.live) : s.views.some(isLive))) return;
    const view = s.live ?? 'serial';
    if (s.open) return this.show(view);
    s.views = [view];
    s.open = true;
    await this.morph();
  }

  private report(u: Uploaded, board: Board, note: string): string {
    if (u.simulated) return `Simulated. The board plays ${board.port === 'Simulator' ? 'a radar demo' : 'a recording'}, whatever the sketch says. ${note.startsWith('Your') ? note : ''}`.trim();
    const wrote = u.written === null ? '' : u.written < u.size ? ` Wrote only the ${(u.written / 1024).toFixed(1)} KB that changed.` : '';
    const repaired = u.repaired ? ' The board held a different program than expected; that was corrected.' : '';
    return `Uploaded and verified in ${u.seconds.toFixed(1)} s.${wrote}${repaired} Reading ${board.port} at ${u.baud} baud.`;
  }

  /** The build failed: point at the line, or offer what is missing. */
  private refuse(s: Space, p: Problem, mode: Mode) {
    this.mark(s, p, mode);
    const not = mode === 'verify' ? 'Did not compile.' : 'Not uploaded.';
    const output = p.output ? { label: 'Show output', run: () => this.show('output') } : null;
    const first = this.marks.find((m) => m.error);
    const mine = first && s.sketch.files.some((f) => f.name === first.file);
    if (mine) s.file = first.file;
    // Also when a library needs another one that is not there.
    if (p.headers.length) return this.say(`${not} ${listed(p.headers)} ${p.headers.length > 1 ? 'were' : 'was'} not found.`, { label: p.headers.length > 1 ? 'Find the libraries' : 'Find the library', run: () => (this.page = 'missing') });
    // Two programs in one folder: both have a setup() and a loop().
    const twice = this.marks.find((m) => m.error && /redefinition of .void (setup|loop)\(/.test(m.message));
    const guest = twice && s.sketch.files.slice(1).find((f) => /\.ino$/i.test(f.name) && /\bvoid\s+(setup|loop)\s*\(/.test(f.text));
    if (guest) {
      s.file = guest.name;
      return this.say(`${not} ${s.sketch.files[0]!.name} and ${guest.name} each have their own setup() or loop(), but all files of a sketch become one program.`, { label: `Make ${guest.name.slice(0, -4)} its own sketch`, run: () => void this.splitFile(guest.name) });
    }
    if (mine) {
      const where = first.file === s.sketch.files[0]!.name ? '' : ` of ${first.file}`;
      const others = this.marks.filter((m) => m.error).length - 1;
      return this.say(`${not} Line ${first.line}${where} has an error.${others > 0 ? ` ${others} more ${others > 1 ? 'follow' : 'follows'}; F8 goes to the next.` : ''}`, output);
    }
    if (first) return this.say(`${not} ${first.message}, in ${first.file.split('/').pop()}.`, output);
    if (p.missing === 'platform') return this.say(p.message, { label: 'Install it', run: () => void this.install(mode) });
    this.fail(p, output);
  }

  /** Compiles only to see which libraries are missing. */
  async scan() {
    if (this.phase) return;
    this.absent = { headers: [], mode: 'verify' };
    const good = await this.run('verify');
    if (this.absent.headers.length) this.page = 'missing';
    else if (good) this.say('No library is missing. The sketch compiles.');
  }

  /** Installs support for the chosen board, then goes on with what needed it. */
  async install(mode?: Mode) {
    const board = this.board;
    if (!board?.fqbn || this.phase) return;
    const yes = await this.ask({
      title: `Install support for ${board.name}?`, text: 'It is downloaded from the board’s maker. The ESP32 package is several hundred megabytes; the Uno’s is much smaller.', choices: ['Install', 'Cancel'],
    });
    if (yes !== 'Install') return;
    if (!(await this.task('Installing', (on) => backend.install(board.fqbn!, on)))) return (this.action = { label: 'Try again', run: () => void this.install(mode) }), undefined;
    this.installed++;
    if (mode) await this.run(mode);
    else this.say(`Support for ${board.name} is installed.`);
  }

  async rollBack(id: number) {
    const [s, board, fqbn] = [this.space, this.board, this.fqbn];
    if (!s || !board || !fqbn || this.phase) return;
    this.verifyOnly = false;
    this.phase = 'Connecting';
    try {
      if (!(await this.connect())) return;
      const done = await backend.rollBack(this.work(s, fqbn), id, this.step);
      this.wire.baud = done.baud;
      this.say(`Went back to an earlier upload. ${this.report(done, board, '')} Your code here is unchanged.`);
    } catch (e) {
      this.fail(e);
    } finally {
      this.phase = null;
      this.progress = 0;
    }
  }

  async exportProgram() {
    const s = this.space;
    if (!s || !this.fqbn) return this.ready();
    const work = this.work(s, this.fqbn);
    let folder = '';
    if (await this.task('Exporting', async () => { folder = await backend.export(work); })) this.say(`The compiled program is in ${folder}.`);
  }

  async uploadWithProgrammer() {
    const s = this.space;
    if (!s || !this.fqbn) return this.ready();
    if (!s.programmer) return (this.page = 'settings'), this.say('Choose your programmer first, under “Programmer”.');
    const work = this.work(s, this.fqbn);
    if (await this.task('Uploading', () => backend.program(work, s.programmer))) this.say(`Uploaded with ${s.programmer}. The board’s bootloader may be gone; uploads over USB need it back.`);
  }

  /** Writes fuses and erases the chip, so it asks every time. */
  async burnBootloader() {
    const [s, board, fqbn] = [this.space, this.board, this.fqbn];
    if (!s || !board || !fqbn) return this.ready();
    if (!s.programmer) return (this.page = 'settings'), this.say('Choose your programmer first, under “Programmer”.');
    const yes = await this.ask({
      title: `Burn the bootloader of ${board.name}?`,
      text: `This erases the whole chip, sets its fuses and writes a new bootloader through ${s.programmer} on ${board.port}. With the wrong board or a loose wire the chip can become unreachable.`,
      detail: fqbn, choices: ['Erase and burn', 'Cancel'],
    });
    if (yes !== 'Erase and burn') return;
    if (await this.task('Burning', () => backend.burnBootloader(board.port, fqbn, s.programmer))) this.say('The bootloader was burned.');
  }
}

/** “a, b and c”. */
export const listed = (names: string[]) => names.join(', ').replace(/, ([^,]*)$/, ' and $1');

/** The time of day of a moment on the window's clock. */
export function clock(t: number): string {
  const d = new Date(performance.timeOrigin + t);
  const two = (n: number) => String(n).padStart(2, '0');
  return `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}.${String(d.getMilliseconds()).padStart(3, '0')}`;
}

export const app = new App();
