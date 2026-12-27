import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import type { Batch, Reading } from '../src/lib/backend';
import { BAYER } from '../src/lib/dither';
import { helper, pinsOf, usesSerial, withHelper } from '../src/lib/pins';
import { match, nearest, Stream, sweep } from '../src/lib/stream';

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
    { pin: '10', use: 'trigPin', notes: [] }, { pin: '11', use: 'echoPin', notes: [] }, { pin: '12', use: 'myServo', notes: [] },
  ]);
  expect(usesSerial(source)).toBe(true);
});

test('pins: defines, analog, lists and comments', () => {
  const source = `#define LED 13\nint a = 4, b = 5;\n// pinMode(9, OUTPUT);\npinMode(LED, OUTPUT); pinMode(b, INPUT_PULLUP); analogRead(A0); digitalWrite(i, HIGH);`;
  expect(pinsOf(source).map((p) => [p.pin, p.use])).toEqual([['5', 'b'], ['13', 'LED'], ['A0', 'Input']]);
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

test('pins: what the board cannot do', () => {
  const notes = (source: string, fqbn: string) => Object.fromEntries(pinsOf(source, fqbn).map((p) => [p.pin, p.notes.join('; ')]));
  const uno = notes('#include <Servo.h>\nvoid setup(){Serial.begin(9600); pinMode(1, OUTPUT); analogWrite(9, 3); analogWrite(4, 3); digitalWrite(8, HIGH);}', 'arduino:avr:uno');
  expect(uno[1]).toMatch(/Serial/);
  expect(uno[4]).toMatch(/fully on or off/);
  expect(uno[8]).toBe('');
  expect(uno[9]).toMatch(/Servo library/);
  const esp = notes('#include <WiFi.h>\nvoid setup(){pinMode(6, OUTPUT); pinMode(34, OUTPUT); pinMode(12, INPUT); analogRead(25); pinMode(45, INPUT);}', 'esp32:esp32:esp32:FlashSize=4M');
  expect(esp[6]).toMatch(/flash/);
  expect(esp[34]).toMatch(/only be an input/);
  expect(esp[12]).toMatch(/starts/);
  expect(esp[25]).toMatch(/Wi-Fi/);
  expect(esp[45]).toMatch(/no such pin/);
  expect(notes('pinMode(9, INPUT);', 'esp32:esp32:esp32c3')[9]).toMatch(/starts/);
  expect(notes('pinMode(24, INPUT);', 'esp32:esp32:esp32')[24]).toMatch(/no such pin/);
  // Eight-line memory takes five more pins of an S3, and only then.
  expect(notes('pinMode(35, INPUT);', 'esp32:esp32:esp32s3:PSRAM=opi')[35]).toMatch(/memory chip/);
  expect(notes('pinMode(35, INPUT);', 'esp32:esp32:esp32s3')[35]).toBe('');
  // Bluetooth leaves the converter alone. Wi-Fi does not.
  expect(notes('#include <BluetoothSerial.h>\nint x = analogRead(25);', 'esp32:esp32:esp32')[25]).toBe('');
  // An unknown board gets no guesses.
  expect(notes('pinMode(6, OUTPUT);', 'maker:chip:odd')[6]).toBe('');
});

test('the pin helper is added once and only where loop() is', () => {
  const once = withHelper('void setup() {}\nvoid loop() {\n  x();\n}\n')!;
  expect(once).toMatch(/^#include "bench_pins.h"\n/);
  expect(once).toMatch(/void loop\(\) \{\n  benchPins\(\);/);
  expect(withHelper(once)).toBe(once);
  expect(withHelper('int main() {}')).toBeNull();
  expect(helper([{ pin: '13', use: 'LED', notes: [] }, { pin: 'A0', use: '', notes: [] }])).toMatch(/digital\[\] = \{13\}[\s\S]*analog\[\] = \{A0\}/);
});

test('the stream splits lines wherever the bytes were cut and hides the pin helper', () => {
  const s = new Stream();
  const add = (text: string) => s.add({ ...batch([]), text }, 10);
  add('he'); add('llo\r'); add('\nwor');
  expect(s.lines.map((l) => l.text)).toEqual(['hello']);
  add('ld\n~pins 13=1 A0=512 \nend');
  expect(s.lines.map((l) => l.text)).toEqual(['hello', 'world']);
  expect([...s.pins]).toEqual([['13', 1], ['A0', 512]]);
  expect(s.tail(1)).toBe('world\nend');
  add('x'.repeat(100_000));
  expect(s.partial.length).toBeLessThanOrEqual(4000);
});

test('inputs are matched by hand, then by name, then by place', () => {
  const inputs = [{ id: 'lat', name: '', matches: ['lat'], optional: false }, { id: 'lon', name: '', matches: ['lon', 'lng'], optional: false }];
  expect(match(inputs, ['speed', 'gps.lng', 'Lat'])).toEqual({ lat: 'Lat', lon: 'gps.lng' });
  expect(match(inputs, ['speed', 'lng', 'lat'], { lat: 'speed' })).toEqual({ lat: 'speed', lon: 'lng' });
  expect(match(inputs, ['value1', 'value2', 'value3'])).toEqual({ lat: 'value1', lon: 'value2' });
  expect(match(inputs, ['a', 'b'])).toEqual({});
});
