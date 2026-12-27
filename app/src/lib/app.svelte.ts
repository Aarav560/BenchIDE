import { ask, open, save } from '@tauri-apps/plugin-dialog';
import { backend, problem } from './backend';
import type { Batch, Board, Format, Problem, Sketch, Step, Uploaded, Work } from './backend';
import type { Rgb } from './dither';
import { Spring, clamp, motion } from './spring';
import { Stream } from './stream';

export type Tool = 'radar' | 'plot' | 'serial' | 'pins' | 'output';
export const TOOLS: Record<Tool, string> = { radar: 'Radar', plot: 'Plot', serial: 'Serial', pins: 'Pins', output: 'Compiler output' };
const TINTS: Rgb[] = [[169, 188, 255], [255, 190, 150], [150, 226, 190], [232, 170, 240], [240, 216, 140]];
const AUTOSAVE = 600;
const BACKGROUND_BUILD = 1200;

export interface Space {
  sketch: Sketch;
  file: string;
  port: string | null;
  /** The live view to open after an upload. Unset until the user has chosen one. */
  live: Tool | null;
  tool: Tool;
  open: boolean;
  /** Set by hand when several formats fit. */
  format: Format | null;
  range: number;
}
export interface Mark { file: string; line: number; column: number; message: string; error: boolean }
export interface Action { label: string; run: () => void }
type Saved = { folder: string } & Pick<Space, 'file' | 'port' | 'live' | 'tool' | 'open' | 'format' | 'range'>;
export type Bar = 'commands' | 'boards' | 'kinds' | 'builds';

const css = (name: string) => (v: number) => document.documentElement.style.setProperty(name, String(v));
const delay = (ms: number) => new Promise((done) => setTimeout(done, ms));

class App {
  spaces = $state<Space[]>([]);
  at = $state(0);
  boards = $state<Board[]>([]);
  known = $state.raw<[string, string][]>([]);
  connected = $state<string | null>(null);
  baud = $state(9600);
  status = $state('');
  action = $state.raw<Action | null>(null);
  phase = $state<string | null>(null);
  marks = $state.raw<Mark[]>([]);
  output = $state('');
  bar = $state<Bar | null>(null);
  /** A view that suits the data, waiting for the user's yes. */
  offer = $state.raw<{ text: string; choices: Action[] } | null>(null);
  reduced = $state(motion.reduced);
  /** Goes up with every edit, so views that read the code know when to look again. */
  edits = $state(0);

  space = $derived(this.spaces[this.at]);
  board = $derived(this.boards.find((b) => b.port === this.space?.port));
  tint = $derived(TINTS[this.at % TINTS.length]!);

  /** Read by the draw loop; not reactive on purpose. */
  progress = 0;
  stream = new Stream();
  hold: number | null = null;
  rewind: number | null = null;

  side = new Spring(1, css('--side'));
  open = new Spring(0, css('--open'), 190, 27);
  split = new Spring(0.5, css('--split'), 210, 24);
  /** Set by the window: carries the filled button over to the panel. */
  morph: () => Promise<void> = async () => this.open.to(1);
  /** Set by the editor: puts text that changed on disk into its model. */
  reload: (space: Space, name: string, text: string) => void = () => {};

  private dirty = new Map<string, { space: Space; name: string }>();
  private saveTimer = 0;
  private buildTimer = 0;
  /** Boards whose support is installed, so that background builds can work. */
  private buildable = new Set<string>();
  private wanted = false;
  private connecting: Promise<boolean> | null = null;
  private started = false;

  // ---- start and settings

  async start() {
    const { ui, known } = await backend.hello();
    this.known = known;
    const saved = (ui ?? {}) as { spaces?: Saved[]; at?: number; side?: number; split?: number; reduced?: boolean };
    if (saved.reduced) this.setReduced(true);
    const lost: string[] = [];
    for (const { folder, ...rest } of saved.spaces ?? []) {
      try {
        const sketch = await backend.openSketch(folder);
        const file = sketch.files.some((f) => f.name === rest.file) ? rest.file : sketch.files[0]!.name;
        this.spaces.push({ ...rest, sketch, file });
      } catch {
        lost.push(folder);
      }
    }
    if (!this.spaces.length) this.spaces.push(this.fresh(await backend.openExample()));
    this.at = clamp(saved.at ?? 0, 0, this.spaces.length - 1);
    if (innerWidth >= 760) this.side.set(saved.side ?? 1);
    this.split.set(clamp(saved.split ?? 0.5, 0.3, 0.7));
    this.started = true;
    await this.refreshBoards();
    this.ready();
    if (lost.length) this.say(`${lost.join(', ')} could not be opened. It may have been moved.`);
    if (this.space?.open) this.show(this.space.tool);
    setInterval(() => void this.refreshBoards(), 1500);
  }

  private fresh(sketch: Sketch): Space {
    return { sketch, file: sketch.files[0]!.name, port: null, live: null, tool: 'serial', open: false, format: null, range: 40 };
  }

  remember() {
    if (!this.started) return;
    const spaces: Saved[] = this.spaces.map(({ sketch, ...s }) => ({ ...s, folder: sketch.folder }));
    const ui = { spaces, at: this.at, side: this.side.target, split: this.split.target, reduced: this.reduced };
    backend.remember($state.snapshot(ui)).catch((e) => this.fail(e));
  }

  setReduced(on: boolean) {
    motion.reduced = this.reduced = on;
    document.documentElement.classList.toggle('still', on);
    this.remember();
  }

  say(text: string, action: Action | null = null) {
    this.status = text;
    this.action = action;
  }

  fail(e: unknown, action: Action | null = null) {
    const p = problem(e);
    this.say(p.fix ? `${p.message} ${p.fix}` : p.message, action);
  }

  private ready() {
    const b = this.board;
    if (!b) this.say('No board connected. Plug one in, or choose the simulator.', { label: 'Choose a board', run: () => (this.bar = 'boards') });
    else if (b.simulated) this.say('Ready. The simulated board plays a radar demo.');
    else this.say(`Ready. ${b.name} on ${b.port}.`);
  }

  // ---- boards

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
    const s = this.space;
    if (!s) return;
    const added = boards.filter((b) => !b.simulated && !before.some((o) => o.port === b.port));
    if (s.port === null) {
      const real = boards.find((b) => !b.simulated);
      if (real) this.useBoard(real);
      else s.port = boards.find((b) => b.simulated)?.port ?? null;
    } else if (added[0] && before.length && s.port !== added[0].port) {
      const board = added[0];
      this.say(`${board.name} was plugged in on ${board.port}.`, { label: 'Use it', run: () => this.useBoard(board) });
    }
    if (this.wanted && !this.connected && this.board && !this.connecting) void this.connect();
  }

  useBoard(board: Board) {
    const s = this.space;
    if (!s || this.phase) return;
    const live = this.wanted;
    this.release();
    s.port = board.port;
    s.format = null;
    this.marks = [];
    this.remember();
    this.ready();
    if (!board.fqbn) {
      this.say(`Which board is on ${board.port}? Its USB chip is used by several.`, { label: 'Choose', run: () => (this.bar = 'kinds') });
      this.bar = 'kinds';
    } else if (live) void this.connect();
  }

  async setKind(fqbn: string) {
    const port = this.space?.port;
    if (!port) return;
    await backend.pickBoard(port, fqbn).catch((e) => this.fail(e));
    await this.refreshBoards();
    this.ready();
  }

  // ---- serial

  /** Opens the port, or waits for the attempt that is already running. */
  connect(): Promise<boolean> {
    this.connecting ??= this.openPort().finally(() => (this.connecting = null));
    return this.connecting;
  }

  private async openPort(): Promise<boolean> {
    const s = this.space;
    if (!s || !this.board) return false;
    const port = this.board.port;
    if (this.connected === port) return true;
    this.wanted = true;
    this.stream.clear();
    this.offer = null;
    try {
      this.baud = await backend.connect(port, this.mainText(s), s.format, (b) => {
        if (this.space === s && s.port === port) this.receive(s, b);
      });
      if (this.space !== s || s.port !== port) return false;
      this.connected = port;
      return true;
    } catch (e) {
      this.wanted = false;
      this.fail(e, { label: 'Try again', run: () => void this.connect() });
      return false;
    }
  }

  release() {
    this.wanted = false;
    this.connected = null;
    this.offer = null;
    this.hold = this.rewind = null;
    this.stream.clear();
    backend.disconnect().catch((e) => this.fail(e));
  }

  private receive(s: Space, batch: Batch) {
    this.stream.add(batch, performance.now());
    if (batch.state?.is === 'closed') {
      this.connected = null;
      this.say(`${batch.state.why} It reconnects when you plug the board back in.`);
    }
    if (batch.state?.is === 'resumed') this.stream.clear();
    if (batch.unclear.length && !this.offer) {
      const names: Record<Format, string> = {
        radar: 'Angle and whole distance', 'radar-decimal': 'Angle and decimal distance', csv: 'Numbers in columns', labels: 'Named values', 'json-lines': 'JSON',
      };
      this.offer = {
        text: 'This data can be read in two ways.',
        choices: batch.unclear.map((f) => ({ label: names[f], run: () => this.readAs(f) })),
      };
    }
    if (batch.format) this.suggest(s, batch.format[1]);
  }

  private readAs(format: Format) {
    if (!this.space) return;
    this.space.format = format;
    this.remember();
    this.release();
    void this.connect();
  }

  /** Asks the first time. The answer is kept for the project. */
  private suggest(s: Space, tool: 'radar' | 'plot') {
    if (s.live || (s.open && s.tool === tool)) return;
    const choose = (live: Tool) => () => {
      s.live = live;
      this.offer = null;
      this.show(live);
    };
    this.offer = {
      text: tool === 'radar' ? 'This looks like a radar sweep.' : 'These are numbers that can be plotted.',
      choices: [{ label: `Open ${TOOLS[tool]}`, run: choose(tool) }, { label: 'Keep Serial', run: choose('serial') }],
    };
  }

  send(text: string) {
    return backend.send(text).catch((e) => this.fail(e));
  }

  // ---- views

  show(tool: Tool, toggle = false) {
    const s = this.space;
    if (!s) return;
    if (toggle && s.open && s.tool === tool) return this.close();
    if (tool !== 'pins' && tool !== 'output') {
      if (!this.board) return this.ready();
      void this.connect();
    }
    s.tool = tool;
    s.open = true;
    this.open.to(1);
    this.remember();
  }

  close() {
    if (!this.space) return;
    this.space.open = false;
    this.open.to(0);
    this.remember();
  }

  go(index: number) {
    if (index === this.at || !this.spaces[index] || this.phase) return;
    void this.saveAll();
    this.release();
    this.at = index;
    this.marks = [];
    this.output = '';
    this.remember();
    void this.refreshBoards().then(() => {
      this.ready();
      if (this.space?.open) this.show(this.space.tool);
      else this.open.to(0);
    });
  }

  // ---- sketches

  private add(sketch: Sketch) {
    const known = this.spaces.findIndex((s) => s.sketch.folder === sketch.folder);
    if (known < 0) this.spaces.push(this.fresh(sketch));
    this.go(known < 0 ? this.spaces.length - 1 : known);
    this.remember();
  }

  async openSketch() {
    const path = await open({ title: 'Open a sketch', filters: [{ name: 'Arduino sketch', extensions: ['ino'] }] });
    if (path) await backend.openSketch(path).then((s) => this.add(s)).catch((e) => this.fail(e));
  }

  async newSketch() {
    const path = await save({ title: 'New sketch', defaultPath: 'my-sketch' });
    if (path) await backend.newSketch(path).then((s) => this.add(s)).catch((e) => this.fail(e));
  }

  async openExample() {
    await backend.openExample().then((s) => this.add(s)).catch((e) => this.fail(e));
  }

  /** Takes a sketch out of the sidebar. Its files stay where they are. */
  async forget() {
    if (this.spaces.length < 2 || this.phase) return this.say('This is the only open sketch.');
    await this.saveAll();
    this.release();
    this.spaces.splice(this.at, 1);
    this.at = Math.min(this.at, this.spaces.length - 1);
    this.marks = [];
    this.open.to(0);
    this.remember();
    await this.refreshBoards();
    this.ready();
  }

  pickFile(name: string) {
    if (this.space) this.space.file = name;
    this.remember();
  }

  mainText(s: Space): string {
    return s.sketch.files[0]?.text ?? '';
  }

  edited(space: Space, name: string, text: string) {
    const file = space.sketch.files.find((f) => f.name === name);
    if (!file || file.text === text) return;
    file.text = text;
    this.edits++;
    if (this.marks.length) this.marks = [];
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

  // ---- building and uploading

  private work(s: Space, fqbn: string): Work {
    return { sketch: s.sketch.folder, fqbn, files: Object.fromEntries(s.sketch.files.map((f) => [f.name, f.text])) };
  }

  private async buildQuietly() {
    const s = this.space;
    const fqbn = this.board?.fqbn;
    if (!s || !fqbn || this.phase || !this.buildable.has(fqbn)) return;
    const edits = this.edits;
    try {
      await backend.compile(this.work(s, fqbn), true, () => {});
    } catch (e) {
      // Half-typed code is wrong most of the time, so a quiet build only marks the line.
      if (this.edits === edits && this.space === s && !this.phase) this.mark(s, problem(e));
    }
  }

  private mark(s: Space, p: Problem) {
    const folder = s.sketch.folder.replaceAll('\\', '/');
    this.marks = p.diagnostics.map((d) => {
      const path = d.file.replaceAll('\\', '/');
      const file = path.startsWith(`${folder}/`) ? path.slice(folder.length + 1) : path;
      return { ...d, file };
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

  async run(mode: 'run' | 'verify' | 'upload' = 'run') {
    const s = this.space;
    const board = this.board;
    if (!s || this.phase) return;
    if (!board) return this.ready();
    if (!board.fqbn) return void (this.bar = 'kinds');
    this.verifyOnly = mode === 'verify';
    this.rewind = this.hold = null;
    this.marks = [];
    this.progress = 0;
    this.phase = 'Compiling';
    this.say(`Compiling for ${board.name}`);
    clearTimeout(this.buildTimer);
    try {
      if (!(await this.saveAll())) return;
      let note = '';
      try {
        const compiled = await backend.compile(this.work(s, board.fqbn), false, this.step);
        this.buildable.add(board.fqbn);
        const flash = compiled?.sections[0];
        if (flash) note = `${flash.size.toLocaleString('en')} bytes, ${Math.round((100 * flash.size) / flash.max)}% of flash`;
      } catch (e) {
        const p = problem(e);
        if (!(board.simulated && p.missing && mode !== 'verify')) return this.refuse(s, p, mode);
        note = `Your code was not compiled: ${p.missing === 'compiler' ? 'arduino-cli is not installed' : 'support for the Uno is not installed'}.`;
      }
      if (mode === 'verify') return this.say(`Compiled: ${note || 'done'}.`);
      if (!(await this.connect())) return;
      const done = board.simulated ? await backend.simulate(this.step) : await backend.upload(this.work(s, board.fqbn), this.step);
      this.say(this.report(done, board, note));
      // The upload is over: the button is free again while the panel grows out of it.
      this.phase = null;
      if (mode === 'run') await this.reveal(s);
    } catch (e) {
      this.fail(e, { label: 'Try again', run: () => void this.run(mode) });
    } finally {
      this.phase = null;
      this.progress = 0;
      this.remember();
    }
  }

  private async reveal(s: Space) {
    s.tool = s.live ?? (s.open && s.tool !== 'pins' && s.tool !== 'output' ? s.tool : 'serial');
    const closed = !s.open;
    s.open = true;
    if (closed) await this.morph();
  }

  private report(u: Uploaded, board: Board, note: string): string {
    if (u.simulated) return `Simulated. The board plays a radar demo, whatever the sketch says. ${note.startsWith('Your') ? note : ''}`.trim();
    const wrote = u.written === null ? '' : u.written < u.size ? ` Wrote only the ${(u.written / 1024).toFixed(1)} KB that changed.` : '';
    const repaired = u.repaired ? ' The board held a different program than expected; that was corrected.' : '';
    return `Uploaded and verified in ${u.seconds.toFixed(1)} s.${wrote}${repaired} Reading ${board.port} at ${this.baud} baud.`;
  }

  /** The build failed: point at the line, or offer what is missing. */
  private refuse(s: Space, p: Problem, mode: 'run' | 'verify' | 'upload') {
    this.mark(s, p);
    const not = mode === 'verify' ? 'Did not compile.' : 'Not uploaded.';
    const output = p.output ? { label: 'Compiler output', run: () => this.show('output') } : null;
    const first = this.marks.find((m) => m.error);
    if (first && s.sketch.files.some((f) => f.name === first.file)) {
      s.file = first.file;
      const where = first.file === s.sketch.files[0]!.name ? '' : ` of ${first.file}`;
      return this.say(`${not} Line ${first.line}${where} has an error.`, output);
    }
    if (first) return this.say(`${not} ${first.message}, in ${first.file.split('/').pop()}.`, output);
    if (p.missing === 'platform') return this.say(p.message, { label: 'Install it', run: () => void this.install(mode) });
    this.fail(p, p.missing === 'compiler' ? { label: 'Try again', run: () => void this.run(mode) } : output);
  }

  private async install(mode: 'run' | 'verify' | 'upload') {
    const board = this.board;
    if (!board?.fqbn || this.phase) return;
    const yes = await ask(`Download and install support for ${board.name}? The ESP32 package is several hundred megabytes; the Uno's is much smaller.`, { title: 'Install board support' });
    if (!yes) return;
    this.phase = 'Installing';
    this.verifyOnly = true;
    try {
      await backend.install(board.fqbn, (i) => {
        this.progress = i.total ? i.done / i.total : this.progress;
        this.say(i.total ? `${i.label}, ${(i.done / 1e6).toFixed(0)} of ${(i.total / 1e6).toFixed(0)} MB` : i.label);
      });
    } catch (e) {
      return this.fail(e, { label: 'Try again', run: () => void this.install(mode) });
    } finally {
      this.phase = null;
      this.progress = 0;
    }
    await delay(0);
    await this.run(mode);
  }

  async rollBack(id: number) {
    const s = this.space;
    const board = this.board;
    if (!s || !board?.fqbn || this.phase) return;
    this.verifyOnly = false;
    this.phase = 'Connecting';
    try {
      if (!(await this.connect())) return;
      const done = await backend.rollBack(this.work(s, board.fqbn), id, this.step);
      this.say(`Went back to an earlier upload. ${this.report(done, board, '')} Your code here is unchanged.`);
    } catch (e) {
      this.fail(e);
    } finally {
      this.phase = null;
      this.progress = 0;
    }
  }
}

export const app = new App();
