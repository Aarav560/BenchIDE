import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import type { Batch, Reading } from '../src/lib/backend';
import { BAYER } from '../src/lib/dither';
import { pinsOf, usesSerial } from '../src/lib/pins';
import { nearest, Stream, sweep } from '../src/lib/stream';

const reading = (t: number, angle: number, distance: number): Reading => ({
  t, fields: [{ name: 'angle', value: angle }, { name: 'distance', value: distance }],
});
const batch = (readings: Reading[]): Batch => ({ text: 'x', readings, format: null, unclear: [], bad: 0, lost: 0, state: null });

test('the dither matrix holds every threshold once', () => {
  expect(new Set(BAYER).size).toBe(64);
  expect(BAYER.reduce((a, b) => a + b) / 64).toBeCloseTo(0.5);
});

test('the bundled radar sketch has its pins named', () => {
  const source = readFileSync('src-tauri/examples-sketches/radar/radar.ino', 'utf8');
  expect(pinsOf(source)).toEqual([
    { pin: '10', use: 'trigPin' }, { pin: '11', use: 'echoPin' }, { pin: '12', use: 'myServo' },
  ]);
  expect(usesSerial(source)).toBe(true);
});

test('pins: defines, analog, lists and comments', () => {
  const source = `#define LED 13\nint a = 4, b = 5;\n// pinMode(9, OUTPUT);\npinMode(LED, OUTPUT); pinMode(b, INPUT_PULLUP); analogRead(A0); digitalWrite(i, HIGH);`;
  expect(pinsOf(source)).toEqual([{ pin: '5', use: 'b' }, { pin: '13', use: 'LED' }, { pin: 'A0', use: 'Input' }]);
});

test('the sweep keeps the newest echo at each angle and moves the beam between readings', () => {
  const s = sweep([reading(0, 10, 5), reading(30, 11, 50), reading(60, 12, 20), reading(90, 11, 30), reading(200, 90, 1)], 105);
  expect(s.way).toBe(-1);
  expect(s.head).toBeCloseTo(10.5);
  expect(s.echoes.find((e) => e.angle === 11)?.distance).toBe(30);
  expect(s.echoes.some((e) => e.angle === 90)).toBe(false);
  expect(sweep([], 0).head).toBeNull();
  expect(sweep([reading(0, 999, 5)], 1).head).toBeNull();
});

test('the nearest object ignores missing echoes and those out of range', () => {
  const s = sweep([reading(0, 20, 0), reading(1, 50, 12), reading(2, 52, 12), reading(3, 90, 70)], 4);
  expect(nearest(s.echoes, 40)).toEqual({ distance: 12, angle: 51 });
  expect(nearest(s.echoes, 5)).toBeNull();
});

test('the stream keeps its order and its size', () => {
  const s = new Stream();
  for (let i = 0; i < 4000; i++) s.add(batch([reading(i * 20, 1, 1)]), i * 20 + 5 + (i % 3));
  expect(s.readings.every((r, i, all) => !i || all[i - 1]!.t <= r.t)).toBe(true);
  expect(s.readings.length).toBeLessThan(2000);
  expect(s.total).toBe(4000);
  s.clear();
  expect(s.readings).toEqual([]);
});
