import type { Batch, Reading } from './backend';

/** How long readings are kept: the timeline shows twelve seconds, and rewinding needs a sweep before that. */
const KEEP = 24_000;
const TEXT = 60_000;

/** Serial data of the open board. Plain fields, read by the draw loop on every frame. */
export class Stream {
  readings: Reading[] = [];
  text = '';
  bad = 0;
  lost = 0;
  total = 0;
  /** Changes with every batch, so views know when to redraw. */
  version = 0;
  private offset = Infinity;

  add(batch: Batch, now: number) {
    this.version++;
    this.text += batch.text;
    if (this.text.length > TEXT * 1.5) this.text = this.text.slice(-TEXT);
    this.bad = batch.bad;
    this.lost = batch.lost;
    this.total += batch.readings.length;
    // The board's clock starts at zero. The smallest delay seen is the closest match to ours.
    for (const r of batch.readings) this.offset = Math.min(this.offset, now - r.t);
    for (const r of batch.readings) this.readings.push({ t: r.t + this.offset, fields: r.fields });
    const old = this.readings.findIndex((r) => r.t > now - KEEP);
    if (old > 500) this.readings.splice(0, old);
  }

  clear() {
    this.readings = [];
    this.text = '';
    this.bad = this.lost = this.total = 0;
    this.offset = Infinity;
    this.version++;
  }
}

export interface Echo { angle: number; distance: number; age: number }
export interface Sweep { echoes: Echo[]; head: number | null; way: number }

/** How long an echo stays on the radar after the beam has passed. */
const FADE = 9800;

/** The latest echo at each angle as it was at time `t`. Serves now, Hold and rewinding alike. */
export function sweep(readings: Reading[], t: number): Sweep {
  const seen = new Map<number, Echo>();
  const last: { angle: number; t: number }[] = [];
  for (let i = readings.length - 1; i >= 0; i--) {
    const r = readings[i]!;
    if (r.t > t) continue;
    if (t - r.t > FADE) break;
    const angle = Math.round(r.fields[0]?.value ?? NaN);
    const distance = r.fields[1]?.value ?? NaN;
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
