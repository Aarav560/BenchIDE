// Draws the app icon: the dithered radar at 64x64, scaled up without smoothing.
// Usage: node tools/icon.mjs out.png, then `npx tauri icon out.png` in app/.
import { writeFileSync } from 'node:fs';
import { deflateSync, crc32 } from 'node:zlib';

let bayer = [[0]];
for (let n = 1; n < 8; n *= 2) {
  bayer = Array.from({ length: 2 * n }, (_, y) =>
    Array.from({ length: 2 * n }, (_, x) => 4 * bayer[y % n][x % n] + [0, 2, 3, 1][(y >= n) * 2 + (x >= n)]));
}

const N = 64, SCALE = 16, SIZE = N * SCALE;
function pixel(x, y) {
  const dx = Math.max(12 - x, 0, x - (N - 13)), dy = Math.max(12 - y, 0, y - (N - 13));
  if (Math.hypot(dx, dy) > 12.5) return [0, 0, 0, 0];
  const r = Math.hypot(x - 31.5, 46 - y) / 27, a = Math.atan2(46 - y, x - 31.5) * 180 / Math.PI;
  if (y > 46 || r > 1) return [0, 0, 0, 255];
  const echo = a > 38 && a < 80;
  if (echo && r > 0.72) return r < 0.84 ? [255, 255, 255, 255] : [0, 0, 0, 255];
  const level = 0.12 + 0.75 * r * Math.max(0, 1 - Math.abs(a - 55) / 90);
  return level > (bayer[y % 8][x % 8] + 0.5) / 64 ? [169, 188, 255, 255] : [0, 0, 0, 255];
}

const rows = [];
for (let y = 0; y < N; y++) {
  const line = Buffer.from([0, ...Array.from({ length: SIZE }, (_, x) => pixel(x / SCALE | 0, y)).flat()]);
  for (let i = 0; i < SCALE; i++) rows.push(line);
}
function chunk(type, data) {
  const body = Buffer.concat([Buffer.from(type), data]), out = Buffer.alloc(body.length + 8);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc32(body), body.length + 4);
  return out;
}
const head = Buffer.alloc(13);
head.writeUInt32BE(SIZE, 0);
head.writeUInt32BE(SIZE, 4);
head.set([8, 6, 0, 0, 0], 8);
writeFileSync(process.argv[2], Buffer.concat([
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
  chunk('IHDR', head), chunk('IDAT', deflateSync(Buffer.concat(rows))), chunk('IEND', Buffer.alloc(0)),
]));
