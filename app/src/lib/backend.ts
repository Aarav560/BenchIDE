// The only file that talks to Rust. The types mirror app/src-tauri/src.
import { Channel, invoke } from '@tauri-apps/api/core';

export type Format = 'radar' | 'radar-decimal' | 'csv' | 'labels' | 'json-lines';
export interface SourceFile { name: string; text: string }
export interface Sketch { folder: string; name: string; files: SourceFile[] }
export interface Board { port: string; fqbn: string | null; name: string; simulated: boolean }
export interface Diagnostic { error: boolean; message: string; file: string; line: number; column: number }
export interface Problem { message: string; fix: string | null; diagnostics: Diagnostic[]; output: string; missing: 'compiler' | 'platform' | null }
export interface Work { sketch: string; fqbn: string; files: Record<string, string> }
export interface Step { phase: string; part: number }
export interface Section { name: string; size: number; max: number }
export interface Compiled { sections: Section[]; warnings: Diagnostic[]; reused: boolean }
export interface Uploaded { board: string; size: number; written: number | null; repaired: number; seconds: number; simulated: boolean }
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

function channel<T>(onmessage: (message: T) => void): Channel<T> {
  const c = new Channel<T>();
  c.onmessage = onmessage;
  return c;
}

export const backend = {
  hello: () => invoke<{ ui: unknown; known: [string, string][] }>('hello'),
  remember: (ui: unknown) => invoke<void>('remember', { ui }),
  boards: () => invoke<Board[]>('boards'),
  pickBoard: (port: string, fqbn: string) => invoke<void>('pick_board', { port, fqbn }),
  openSketch: (path: string) => invoke<Sketch>('open_sketch', { path }),
  openExample: () => invoke<Sketch>('open_example'),
  newSketch: (path: string) => invoke<Sketch>('new_sketch', { path }),
  saveFile: (folder: string, name: string, text: string) => invoke<void>('save_file', { folder, name, text }),
  connect: (port: string, source: string, format: Format | null, on: (b: Batch) => void) =>
    invoke<number>('connect', { port, source, format, onBatch: channel(on) }),
  disconnect: () => invoke<void>('disconnect'),
  send: (text: string) => invoke<void>('send', { text }),
  compile: (work: Work, background: boolean, on: (s: Step) => void) =>
    invoke<Compiled | null>('compile', { work, background, onStep: channel(on) }),
  upload: (work: Work, on: (s: Step) => void) => invoke<Uploaded>('upload', { work, onStep: channel(on) }),
  simulate: (on: (s: Step) => void) => invoke<Uploaded>('simulate', { onStep: channel(on) }),
  install: (fqbn: string, on: (i: Install) => void) => invoke<void>('install', { fqbn, onStep: channel(on) }),
  builds: (sketch: string) => invoke<Build[]>('builds', { sketch }),
  rollBack: (work: Work, id: number, on: (s: Step) => void) =>
    invoke<Uploaded>('roll_back', { work, id, onStep: channel(on) }),
};

/** Rust sends a Problem; anything else is a bug on our side, shown as it is. */
export function problem(e: unknown): Problem {
  if (typeof e === 'object' && e !== null && 'message' in e && 'diagnostics' in e) return e as Problem;
  return { message: e instanceof Error ? e.message : String(e), fix: null, diagnostics: [], output: '', missing: null };
}
