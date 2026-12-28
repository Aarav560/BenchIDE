import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import type { BoardMap } from '../src/lib/backend';
import { drawn, layoutOf, shieldOf } from '../src/lib/layouts';
import { helper, limits, chipOf, pinNamed, pinsOf, roles } from '../src/lib/pins';

/** Read from the real packages by the test `real_packages` in crates/bench-build/src/pins.rs. */
const maps = JSON.parse(readFileSync('tests/boards.json', 'utf8')) as Record<string, BoardMap>;
const POWER = /^(3V3|5V|3V3EN|GND|AGND|RST|EN|VIN|VSYS|VBUS|VBAT|VREF|AREF|IOREF|REF|REC|RUN|NC|RSV|BAT|USB|-)$/;

test('every label on a drawn board is a pin of that board', () => {
  for (const fqbn of drawn) {
    const map = maps[fqbn];
    expect(map, fqbn).toBeDefined();
    if (shieldOf(fqbn)) {
      const wanted = [...Array(14).keys()].map(String).concat(['A0', 'A5']);
      expect(wanted.filter((w) => !pinNamed(map, w)), fqbn).toEqual([]);
      continue;
    }
    const { left, right, foot } = layoutOf(fqbn)!;
    const labels = [...left, ...right, ...(foot?.flat() ?? [])].filter((l) => !POWER.test(l)).map((l) => l.split('=')[1] ?? l);
    expect(labels.filter((l) => !pinNamed(map, l) && !(/connect/.test(fqbn) && /^A[67]$/.test(l))), fqbn).toEqual([]);
    const numbers = labels.flatMap((l) => pinNamed(map, l)?.number ?? []);
    // The Mega has its I2C pins at two places.
    if (!foot) expect(numbers.filter((n, i) => numbers.indexOf(n) !== i), `${fqbn}: twice`).toEqual([]);
  }
});

test('names in a sketch are found on the board', () => {
  const pins = (source: string, fqbn: string) => pinsOf(source, fqbn, maps[fqbn]).map((p) => [p.pin, p.use, ...p.notes.map((n) => n.slice(0, 26))]);
  expect(pins('const int relay = D1;\npinMode(relay, OUTPUT); pinMode(LED_BUILTIN, OUTPUT); pinMode(D3, INPUT);', 'esp8266:esp8266:nodemcuv2'))
    .toEqual([['0', 'Input', 'Read while the board start'], ['2', 'Output', 'Read while the board start'], ['5', 'relay']]);
  expect(pins('#define COIL PB5\npinMode(COIL, OUTPUT); digitalWrite(13, HIGH); pinMode(PC13, INPUT);', 'STMicroelectronics:stm32:Nucleo_64').map((p) => p[0])).toContain('PB5');
  // The same pin under two names is one pin.
  expect(pins('pinMode(14, INPUT); analogRead(A0);', 'arduino:avr:uno')).toEqual([['A0', 'Input']]);
  expect(pins('pinMode(75, INPUT);', 'arduino:avr:mega')[0]![2]).toMatch(/no such pin/);
  expect(pins('analogWrite(4, 9); analogWrite(44, 9); analogWrite(22, 9);', 'arduino:avr:mega').map((p) => p.length)).toEqual([2, 3, 2]);
  expect(pinsOf('pinMode(mystery, OUTPUT); int a = other;', 'arduino:avr:uno', maps['arduino:avr:uno'])).toEqual([]);
});

test('a pin is described by what it is also known for', () => {
  const uno = maps['arduino:avr:uno']!;
  expect(roles(pinNamed(uno, '13')!)).toContain('LED');
  expect(roles(pinNamed(uno, 'A4')!)).toEqual(['SDA']);
  expect(limits(chipOf('esp32:esp32:esp32', maps['esp32:esp32:esp32']), 6)[0]).toMatch(/flash/);
  expect(limits(chipOf('arduino:avr:uno', uno), 6)).toEqual([]);
  expect(helper(pinsOf('pinMode(PB5, OUTPUT);', '', maps['STMicroelectronics:stm32:Nucleo_64']))).toMatch(/digital\[\] = \{PB5\}/);
});
