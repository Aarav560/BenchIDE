// A small still picture of a module, in the same dots as the views. Drawn once: a page of moving previews would cost a process each.
import { dither, type Rgb } from './dither';
import type { Kind, Piece } from './module';

type Shape = (x: number, y: number, w: number, h: number) => number;
/** Segments of the digits 2 and 4: top, upper left, upper right, middle, lower left, lower right, bottom. */
const DIGITS = ['1011101', '0111010'];
const digit = (d: string, x: number, y: number, w: number, h: number) => {
  if (x < 0 || x >= w || y < 0 || y >= h) return false;
  const t = h > 14 ? 3 : 2, m = Math.floor((h - t) / 2);
  const row = y < t ? 0 : y >= m && y < m + t ? 3 : y >= h - t ? 6 : -1;
  const side = x < t ? 0 : x >= w - t ? 1 : -1;
  return (row >= 0 && d[row] === '1') || (side >= 0 && d[(y < m + t / 2 ? 1 : 4) + side] === '1');
};
const pill = (x: number, y: number, w: number, h: number) => {
  const r = h / 2;
  return Math.hypot(Math.max(r - x - 0.5, x + 0.5 - (w - r), 0), y + 0.5 - r) < r;
};

const SHAPES: Record<Kind, Shape> = {
  radar(x, y, w, h) {
    const R = Math.min(w / 2, h) - 1;
    const [dx, dy] = [x + 0.5 - w / 2, h - y - 0.5];
    const r = Math.hypot(dx, dy) / R, a = Math.atan2(dy, dx);
    if (r > 1) return 0;
    const d = 0.6 + 0.22 * Math.sin(a * 5) - 0.12 * Math.cos(a * 9);
    if (Math.abs(r - 0.98) * R < 0.8) return 0.5;
    return r < d ? 0.1 + 0.4 * r * (1 - Math.abs(a - 1.9) / 3) : r < d + 0.06 ? 1.6 : 0;
  },
  chart(x, y, w, h) {
    const line = h * (0.45 + 0.28 * Math.sin((x / w) * 7 + 0.6) + 0.1 * Math.sin((x / w) * 19));
    return Math.abs(y - line) < 1.3 ? 1.8 : y > line ? 0.5 * (1 - (y - line) / h) : 0;
  },
  gauge(x, y, w, h) {
    const R = Math.min(w / 2, h) - 1;
    const [dx, dy] = [x + 0.5 - w / 2, h - y - 0.5];
    const r = Math.hypot(dx, dy) / R, a = 1 - Math.atan2(dy, dx) / Math.PI;
    if (r > 1 || r < 0.66) return 0;
    return Math.abs(a - 0.64) * R * 3 < 1.6 ? 2 : a < 0.64 ? 0.3 + a : 0.12;
  },
  bar: (x, y, w, h) => (Math.abs(y - h / 2) > 4 ? 0 : x / w < 0.68 ? 0.35 + 0.65 * (x / w) : 0.12),
  number(x, y, _w, h) {
    const tall = Math.min(19, h - 4), wide = Math.round(tall * 0.58), top = y - Math.floor((h - tall) / 2);
    return digit(DIGITS[0]!, x, top, wide, tall) || digit(DIGITS[1]!, x - wide - 3, top, wide, tall) ? 1.9 : 0;
  },
  light: (x, y, w, h) => { const r = Math.hypot(x + 0.5 - w / 2, y + 0.5 - h / 2); return r < 5 ? 1 : r < 8 ? 0.3 : 0; },
  button: (x, y, w, h) => (pill(x, y - (h / 2 - 5), w, 10) ? 0.36 : 0),
  slider: (x, y, w, h) => (Math.hypot(x - w * 0.62, y + 0.5 - h / 2) < 4 ? 2 : Math.abs(y + 0.5 - h / 2) < 1 ? (x < w * 0.62 ? 1 : 0.25) : 0),
  switch: (x, y, w, h) => { const l = x - (w / 2 - 9), t = y - (h / 2 - 5); return !pill(l, t, 18, 10) ? 0 : Math.hypot(l + 0.5 - 13, t + 0.5 - 5) < 3.4 ? 2 : 0.7; },
  text: () => 0,
};
const LARGE: Kind[] = ['radar', 'chart', 'gauge'];

export function thumb(canvas: HTMLCanvasElement, width: number, height: number, tint: Rgb, pieces: Piece[]) {
  const seen = pieces.filter((p) => p.kind !== 'text');
  const main = LARGE.map((k) => seen.find((p) => p.kind === k)).find(Boolean);
  const rest = seen.filter((p) => p !== main).slice(0, 3);
  dither(canvas, width, height, tint, (x, y, _i, w, h) => {
    const wide = !main ? 0 : rest.length ? Math.floor(w * 0.62) : w;
    if (main && x < wide - 4) return SHAPES[main.kind](x, y, wide - 4, h);
    if (x < wide + 4 || !rest.length) return 0;
    const each = Math.floor(h / rest.length), n = Math.min(rest.length - 1, Math.floor(y / each));
    return SHAPES[rest[n]!.kind](x - wide - 4, y - n * each, w - wide - 4, each);
  });
}
