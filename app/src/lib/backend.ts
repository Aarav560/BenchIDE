// The only file that talks to Rust. The types mirror app/src-tauri/src.
import { Channel, convertFileSrc, invoke } from '@tauri-apps/api/core';

export type Format = 'radar' | 'radar-decimal' | 'csv' | 'labels' | 'json-lines';
export interface SourceFile { name: string; text: string }
export interface Sketch { folder: string; name: string; files: SourceFile[] }
export interface Board { port: string; fqbn: string | null; name: string; simulated: boolean; /** Chosen without being plugged in: code can be checked for it, not uploaded. */ away?: boolean }
export interface Diagnostic { error: boolean; message: string; file: string; line: number; column: number }
export interface Problem { message: string; fix: string | null; diagnostics: Diagnostic[]; output: string; missing: 'platform' | null; /** Headers that no installed library has. */ headers: string[] }
export interface Work { sketch: string; fqbn: string; port: string; speed: number | null; files: Record<string, string>; profile: string | null }
export interface Step { phase: string; part: number }
export interface Section { name: string; size: number; max: number }
export interface Compiled { sections: Section[]; warnings: Diagnostic[]; reused: boolean }
export interface Uploaded { board: string; size: number; written: number | null; repaired: number; seconds: number; baud: number; simulated: boolean }
export interface Install { label: string; done: number; total: number }
export interface Build { id: number; time: number; board: string }
export interface Field { name: string; value: number }
export interface Reading { t: number; fields: Field[] }
export interface Batch {
  text: string;
  readings: Reading[];
  format: [Format, 'radar' | 'plot'] | null;
  unclear: Format[];
  bad: number;
  lost: number;
  state: { is: 'paused' | 'resumed' } | { is: 'closed'; why: string } | null;
}
export interface BoardOption { id: string; label: string; values: [id: string, label: string, selected: boolean][] }
export interface BoardPin { number: number; label: string; names: string[]; pwm: boolean }
/** A board's pins, read from its package. `complete` is false when the package only names some of them. */
export interface BoardMap { chip: string; complete: boolean; pins: BoardPin[] }
export interface BoardDetails { name: string; options: BoardOption[]; programmers: [id: string, name: string][]; map: BoardMap | null }
export interface Package {
  id: string; name: string; author: string; about: string; website: string; installed: string; versions: string[]; fits: boolean; size: number;
}
/** Libraries for a header, the best first. `sure`: they have it; otherwise only their names are alike. `clear`: the first is surely meant. */
export interface Sought { header: string; libraries: Package[]; sure: boolean; clear: boolean; boards: string[] }
export interface Dependency { name: string; needed: string; installed: string }
export interface Example { library: string; name: string; path: string }
export interface Pinned { name: string; version: string; from: string }
export interface Lock { profile: string; fqbn: string; platforms: Pinned[]; libraries: Pinned[] }
export type Change =
  | { do: 'update' } | { do: 'addLibrary' | 'addBoards'; id: string; version: string }
  | { do: 'removeLibrary' | 'removeBoards'; id: string } | { do: 'addFrom'; source: string };
export interface PanelInput { id: string; name: string; matches: string[]; optional: boolean }
export type Value = string | number | boolean;
export interface PanelInfo {
  id: string; name: string; version: string; about: string;
  inputs: PanelInput[]; settings: { id: string; name: string; value: Value }[]; permissions: string[];
  built_in: boolean; allowed: string[]; folder: string | null; pieces?: unknown[];
}
export interface Frame { address: number; function: string; file: string; line: number }
export interface Crash { reason: string; meaning: string; frames: Frame[]; same_program: boolean | null; partial: boolean }
export interface Memory { symbols: { name: string; from: string; flash: number; ram: number }[]; sources: [name: string, flash: number, ram: number][] }
export interface Call { id: number; tool: string; arguments: Record<string, unknown> }
export interface Hello { ui: unknown; known: [string, string][]; warnings: string; board_lists: string[] }

function channel<T>(onmessage: (message: T) => void): Channel<T> {
  const c = new Channel<T>();
  c.onmessage = onmessage;
  return c;
}
type On<T> = (message: T) => void;

export const backend = {
  hello: () => invoke<Hello>('hello'),
  remember: (ui: unknown) => invoke<void>('remember', { ui }),
  setWarnings: (level: string) => invoke<void>('set_warnings', { level }),

  boards: () => invoke<Board[]>('boards'),
  allBoards: () => invoke<[string, string][]>('all_boards'),
  boardDetails: (fqbn: string) => invoke<BoardDetails>('board_details', { fqbn }),
  pickBoard: (port: string, fqbn: string) => invoke<void>('pick_board', { port, fqbn }),

  openSketch: (path: string) => invoke<Sketch>('open_sketch', { path }),
  openExample: (name?: string) => invoke<Sketch>('open_example', { name: name ?? null }),
  newSketch: (path: string) => invoke<Sketch>('new_sketch', { path }),
  splitSketch: (folder: string, name: string) => invoke<Sketch>('split_sketch', { folder, name }),
  adoptSketch: (path: string) => invoke<Sketch>('adopt_sketch', { path }),
  copySketch: (folder: string, path: string) => invoke<Sketch>('copy_sketch', { folder, path }),
  addFile: (folder: string, name: string) => invoke<Sketch>('add_file', { folder, name }),
  saveFile: (folder: string, name: string, text: string) => invoke<void>('save_file', { folder, name, text }),
  saveText: (path: string, text: string) => invoke<void>('save_text', { path, text }),
  readSource: (path: string) => invoke<string>('read_source', { path }),
  examples: (fqbn: string) => invoke<Example[]>('examples', { fqbn }),
  copyExample: (path: string) => invoke<Sketch>('copy_example', { path }),

  connect: (port: string, source: string, speed: number | null, format: Format | null, on: On<Batch>) =>
    invoke<number>('connect', { port, source, speed, format, onBatch: channel(on) }),
  disconnect: (port: string) => invoke<void>('disconnect', { port }),
  send: (port: string, text: string) => invoke<void>('send', { port, text }),
  record: (port: string, path: string) => invoke<void>('record', { port, path }),
  stopRecording: (port: string) => invoke<void>('stop_recording', { port }),
  replay: (path: string) => invoke<string>('replay', { path }),
  decodeCrash: (sketch: string, fqbn: string, port: string, text: string) => invoke<Crash | null>('decode_crash', { sketch, fqbn, port, text }),

  compile: (work: Work, background: boolean, on: On<Step>) => invoke<Compiled | null>('compile', { work, background, onStep: channel(on) }),
  upload: (work: Work, on: On<Step>) => invoke<Uploaded>('upload', { work, onStep: channel(on) }),
  simulate: (port: string, on: On<Step>) => invoke<Uploaded>('simulate', { port, onStep: channel(on) }),
  builds: (sketch: string) => invoke<Build[]>('builds', { sketch }),
  rollBack: (work: Work, id: number, on: On<Step>) => invoke<Uploaded>('roll_back', { work, id, onStep: channel(on) }),
  export: (work: Work) => invoke<string>('export', { work }),
  program: (work: Work, programmer: string) => invoke<void>('program', { work, programmer }),
  burnBootloader: (port: string, fqbn: string, programmer: string) => invoke<void>('burn_bootloader', { port, fqbn, programmer }),
  memory: (work: Work) => invoke<Memory>('memory', { work }),

  install: (fqbn: string, on: On<Install>) => invoke<void>('install', { fqbn, onStep: channel(on) }),
  libraries: (words: string, fqbn: string) => invoke<Package[]>('libraries', { words, fqbn }),
  findHeaders: (headers: string[], fqbn: string) => invoke<Sought[]>('find_headers', { headers, fqbn }),
  boardPackages: (words: string) => invoke<Package[]>('board_packages', { words }),
  dependencies: (name: string, version: string) => invoke<Dependency[]>('dependencies', { name, version }),
  change: (change: Change, on: On<Install>) => invoke<void>('change', { change, onStep: channel(on) }),
  addList: (url: string) => invoke<void>('add_list', { url }),
  pinned: (sketch: string) => invoke<Lock | null>('pinned', { sketch }),
  restore: (sketch: string, profile: string, on: On<Install>) => invoke<void>('restore', { sketch, profile, onStep: channel(on) }),
  pin: (work: Work, on: On<Install>) => invoke<Lock>('pin', { work, onStep: channel(on) }),
  unpin: (sketch: string) => invoke<void>('unpin', { sketch }),

  startLanguage: (fqbn: string, sketch: string, on: On<string>) => invoke<boolean>('start_language', { fqbn, sketch, onMessage: channel(on) }),
  tellLanguage: (message: string) => invoke<void>('tell_language', { message }),

  panels: () => invoke<PanelInfo[]>('panels'),
  addPanel: (path: string) => invoke<string>('add_panel', { path }),
  removePanel: (id: string) => invoke<void>('remove_panel', { id }),
  createPanel: (path: string) => invoke<string>('create_panel', { path }),
  writePanel: (id: string, name: string, code: string) => invoke<string>('write_panel', { id, name, code }),
  /** `example`: the app keeps its files, and deletes them when it is removed. */
  saveModule: (manifest: unknown, code: string, before: string | null, fresh: boolean, example = false) => invoke<boolean>('save_module', { manifest, code, before, fresh, example }),
  /** Whether this copy was installed, and where the app keeps its data. */
  installation: () => invoke<[boolean, string]>('installation'),
  uninstall: () => invoke<void>('uninstall'),
  shareModule: (id: string, path: string) => invoke<void>('share_module', { id, path }),
  claudeDesktop: () => invoke<'missing' | 'off' | 'on'>('claude_desktop'),
  connectClaude: (on: boolean) => invoke<void>('connect_claude', { on }),
  allowPanel: (id: string, permission: string) => invoke<void>('allow_panel', { id, permission }),
  panelStamp: (id: string) => invoke<number>('panel_stamp', { id }),
  libraryPanels: () => invoke<[library: string, folder: string][]>('library_panels'),
  /** Where a panel's page is: `http://panel.localhost/…` on Windows, `panel://localhost/…` elsewhere. */
  panelUrl: (id: string) => `${convertFileSrc('', 'panel')}${id}/`,
  tile: (z: number, x: number, y: number) => invoke<ArrayBuffer>('tile', { z, x, y }),
  popOut: (query: string, title: string) => invoke<void>('pop_out', { query, title }),

  openAssistant: (on: On<Call>) => invoke<void>('open_assistant', { onCall: channel(on) }),
  closeAssistant: () => invoke<void>('close_assistant'),
  answerAssistant: (id: number, ok: boolean, text: string) => invoke<void>('answer_assistant', { id, ok, text }),
  programPath: () => invoke<string>('program_path'),
};

/** Rust sends a Problem; anything else is a bug on our side, shown as it is. */
export function problem(e: unknown): Problem {
  if (typeof e === 'object' && e !== null && 'message' in e && 'diagnostics' in e) return { ...e, headers: (e as Problem).headers ?? [] } as Problem;
  return { message: e instanceof Error ? e.message : String(e), fix: null, diagnostics: [], output: '', missing: null, headers: [] };
}
