import { look } from './look';

export type Rgb = [number, number, number];

/** The 8x8 Bayer matrix, as thresholds between 0 and 1. */
export const BAYER = (() => {
  let m = [0];
  for (let n = 1; n < 8; n *= 2) {
    const next: number[] = [];
    for (let y = 0; y < n * 2; y++)
      for (let x = 0; x < n * 2; x++)
        next.push(4 * m[(y % n) * n + (x % n)]! + [0, 2, 3, 1][Number(y >= n) * 2 + Number(x >= n)]!);
    m = next;
  }
  return Float32Array.from(m, (v) => (v + 0.5) / 64);
})();

interface Surface { w: number; h: number; g: CanvasRenderingContext2D; image: ImageData; pixels: Uint32Array }
const surfaces = new WeakMap<HTMLCanvasElement, Surface>();

/** Size of one dot in CSS pixels. */
export const CELL = 2;

/**
 * Fills a canvas with dots. `level` gives the density at a cell: 0 to 1 is a share of tinted dots,
 * 1 to 2 mixes in the colour of text. The canvas is stretched without smoothing, so CSS needs `image-rendering: pixelated`.
 */
export function dither(
  canvas: HTMLCanvasElement,
  width: number,
  height: number,
  rgb: Rgb,
  level: (x: number, y: number, i: number, w: number, h: number) => number,
) {
  const w = Math.max(1, Math.ceil(width / CELL));
  const h = Math.max(1, Math.ceil(height / CELL));
  let s = surfaces.get(canvas);
  if (!s || s.w !== w || s.h !== h) {
    canvas.width = w;
    canvas.height = h;
    canvas.style.width = `${w * CELL}px`;
    canvas.style.height = `${h * CELL}px`;
    const g = canvas.getContext('2d')!;
    const image = g.createImageData(w, h);
    s = { w, h, g, image, pixels: new Uint32Array(image.data.buffer) };
    surfaces.set(canvas, s);
  }
  // Little-endian, so the bytes land as red, green, blue, opaque.
  const colour = (c: Rgb) => ((255 << 24) | (c[2] << 16) | (c[1] << 8) | c[0]) >>> 0;
  const [tint, ink] = [colour(rgb), colour(look.ink)];
  for (let y = 0, i = 0; y < h; y++)
    for (let x = 0; x < w; x++, i++) {
      const v = level(x, y, i, w, h);
      const b = BAYER[(y & 7) * 8 + (x & 7)]!;
      s.pixels[i] = v > 1 ? (v - 1 > b ? ink : tint) : v > b ? tint : 0;
    }
  s.g.putImageData(s.image, 0, 0);
}

/** Makes a canvas as sharp as the screen and clears it. */
export function sharp(canvas: HTMLCanvasElement) {
  const r = devicePixelRatio || 1;
  const w = canvas.clientWidth;
  const h = canvas.clientHeight;
  if (canvas.width !== Math.round(w * r) || canvas.height !== Math.round(h * r)) {
    canvas.width = Math.round(w * r);
    canvas.height = Math.round(h * r);
  }
  const g = canvas.getContext('2d')!;
  g.setTransform(r, 0, 0, r, 0, 0);
  g.clearRect(0, 0, w, h);
  return { g, w, h };
}
