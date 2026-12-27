import type { Batch, PanelInput, Reading } from './backend';

/** How long readings are kept: the timeline shows twelve seconds, and rewinding needs a sweep before that. */
const KEEP = 24_000;

/** Lines kept for reading back and searching. */
const LINES = 20_000;
/** A line without an end would grow for ever. */
const LONGEST = 4000;
/** Lines of the pin helper start like this. They are not shown and not data. */
const PINS = '~pins ';

export interface Line { t: number; text: string }

/** Serial data of one port. Plain fields, read by the draw loops on every frame. */
export class Stream {
  readings: Reading[] = [];
  lines: Line[] = [];
  /** The line that is still arriving. */
  partial = '';
  bad = 0;
  lost = 0;
  total = 0;
  /** Levels from the pin helper, by pin. */
  pins = new Map<string, number>();
  /** Changes with every batch, so views know when to redraw. */
  version = 0;
  /** Panels in frames get their data pushed, on the window's clock. Null means that everything before is void. */
  listeners = new Set<(readings: Reading[] | null, text: string) => void>();
  private offset = Infinity;

  add(batch: Batch, now: number) {
    this.version++;
    if (batch.text) this.read(batch.text, now);
    this.bad = batch.bad;
    this.lost = batch.lost;
    this.total += batch.readings.length;
    // The board's clock starts at zero. The smallest delay seen is the closest match to ours.
    for (const r of batch.readings) this.offset = Math.min(this.offset, now - r.t);
    const fresh = batch.readings.map((r) => ({ t: r.t + this.offset, fields: r.fields }));
    this.readings.push(...fresh);
    const old = this.readings.findIndex((r) => r.t > now - KEEP);
    if (old > 500) this.readings.splice(0, old);
    for (const f of this.listeners) f(fresh, batch.text);
  }

  private read(text: string, now: number) {
    const parts = (this.partial + text).split('\n');
    this.partial = parts.pop()!;
    while (this.partial.length > LONGEST) {
      parts.push(this.partial.slice(0, LONGEST));
      this.partial = this.partial.slice(LONGEST);
    }
    for (const part of parts) {
      const line = part.endsWith('\r') ? part.slice(0, -1) : part;
      if (line.startsWith(PINS)) {
        for (const [, pin, level] of line.matchAll(/(A?\d+)=(\d+)/g)) this.pins.set(pin!, Number(level));
      } else this.lines.push({ t: now, text: line });
    }
    if (this.lines.length > LINES * 1.2) this.lines.splice(0, this.lines.length - LINES);
  }

  /** The newest text, for the crash decoder and for an assistant. */
  tail(lines: number): string {
    return [...this.lines.slice(-lines).map((l) => l.text), ...(this.partial ? [this.partial] : [])].join('\n');
  }

  clear() {
    this.readings = [];
    this.lines = [];
    this.partial = '';
    this.pins.clear();
    this.bad = this.lost = this.total = 0;
    this.offset = Infinity;
    this.version++;
    for (const f of this.listeners) f(null, '');
  }
}

/** Which field of the data is which input: chosen by hand, then by name, then by place. */
export function match(inputs: PanelInput[], names: string[], chosen: Record<string, string> = {}): Record<string, string> {
  const found: Record<string, string> = {};
  const free = () => names.filter((n) => !Object.values(found).includes(n));
  for (const { id } of inputs) if (chosen[id] && names.includes(chosen[id])) found[id] = chosen[id];
  for (const { id, matches } of inputs)
    found[id] ??= free().find((n) => matches.some((m) => n.toLowerCase().split('.').pop() === m.toLowerCase()))!;
  // Columns without names are taken in order. Named ones that fit nothing are left to the user.
  if (names.every((n) => /^value\d+$/.test(n))) for (const { id } of inputs) found[id] ??= free()[0]!;
  for (const id of Object.keys(found)) if (!found[id]) delete found[id];
  return found;
}

export interface Echo { angle: number; distance: number; age: number }
export interface Sweep { echoes: Echo[]; head: number | null; way: number }

/** How long an echo stays on the radar after the beam has passed. */
const FADE = 9800;

/** A field by its name, or by its place when no name is given. */
export const valueOf = (r: Reading, name: string | undefined, place: number) =>
  (name === undefined ? r.fields[place] : r.fields.find((f) => f.name === name))?.value ?? NaN;

/** The latest echo at each angle as it was at time `t`. Serves now, Hold and rewinding alike. */
export function sweep(readings: Reading[], t: number, names: [string?, string?] = []): Sweep {
  const seen = new Map<number, Echo>();
  const last: { angle: number; t: number }[] = [];
  for (let i = readings.length - 1; i >= 0; i--) {
    const r = readings[i]!;
    if (r.t > t) continue;
    if (t - r.t > FADE) break;
    const angle = Math.round(valueOf(r, names[0], 0));
    const distance = valueOf(r, names[1], 1);
    if (!(angle >= 0 && angle <= 180) || Number.isNaN(distance)) continue;
    if (last.length < 9) last.push({ angle, t: r.t });
    if (!seen.has(angle)) seen.set(angle, { angle, distance, age: (t - r.t) / 1000 });
  }
  const [head, before] = last;
  if (!head) return { echoes: [], head: null, way: 1 };
  const way = before ? Math.sign(head.angle - before.angle) || 1 : 1;
  const step = before ? Math.min(20, Math.abs(head.angle - before.angle)) : 0;
  const pace = (head.t - last.at(-1)!.t) / Math.max(1, last.length - 1) || Infinity;
  // Move the beam on between readings, but never far past the last one.
  const beam = Math.min(180, Math.max(0, head.angle + way * step * Math.min(1.2, (t - head.t) / pace)));
  return { echoes: [...seen.values()], head: beam, way };
}

export interface Nearest { distance: number; angle: number }

/** The closest echo in range. Its angle is the middle of the object it belongs to. */
export function nearest(echoes: Echo[], range: number): Nearest | null {
  let best: Echo | null = null;
  // Most sketches report 0 when no echo came back.
  for (const e of echoes) if (e.distance > 0 && e.distance <= range && (!best || e.distance < best.distance)) best = e;
  if (!best) return null;
  const { angle, distance } = best;
  const same = echoes.filter((e) => Math.abs(e.angle - angle) < 14 && Math.abs(e.distance - distance) < 5);
  return { distance, angle: same.reduce((sum, e) => sum + e.angle, 0) / same.length };
}
