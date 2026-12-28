import type { BoardMap, BoardPin } from './backend';

export interface Pin { pin: string; use: string; notes: string[] }

/** What a chip's pins cannot do, or do on the side. From the makers' data sheets and programming guides. */
export interface Chip {
  flash?: number[];
  boot?: number[];
  inputOnly?: number[];
  usb?: number[];
  serial?: [receive: number, send: number];
  /** The pins with PWM, for when the board's package is not there to ask. */
  pwm?: number[];
  /** Pins of the second converter, which Wi-Fi uses. */
  adc2?: number[];
  highest: number;
  /** Numbers below the highest that no pin has. */
  missing?: number[];
}
const span = (a: number, b: number) => Array.from({ length: b - a + 1 }, (_, i) => a + i);
const AVR: Chip = { serial: [0, 1], pwm: [3, 5, 6, 9, 10, 11], highest: 19 };
/** By processor. */
const CHIPS: Record<string, Chip> = {
  atmega328p: AVR,
  atmega2560: { serial: [0, 1], pwm: [...span(2, 13), 44, 45, 46], highest: 69 },
  esp8266: { flash: span(6, 11), boot: [0, 2, 15], serial: [3, 1], highest: 17 },
  esp32: { flash: span(6, 11), boot: [0, 2, 5, 12, 15], inputOnly: span(34, 39), serial: [3, 1], adc2: [0, 2, 4, 12, 13, 14, 15, 25, 26, 27], highest: 39, missing: [20, 24, ...span(28, 31)] },
  esp32s2: { flash: span(26, 32), boot: [0, 45, 46], inputOnly: [46], usb: [19, 20], serial: [44, 43], adc2: span(11, 20), highest: 46, missing: span(22, 25) },
  esp32s3: { flash: span(26, 32), boot: [0, 3, 45, 46], usb: [19, 20], serial: [44, 43], adc2: span(11, 20), highest: 48, missing: span(22, 25) },
  esp32c2: { flash: span(12, 17), boot: [8, 9], serial: [19, 20], highest: 20 },
  esp32c3: { flash: span(12, 17), boot: [2, 8, 9], usb: [18, 19], serial: [20, 21], highest: 21 },
  esp32c5: { flash: span(16, 22), boot: [27, 28], usb: [13, 14], serial: [12, 11], highest: 28 },
  esp32c6: { flash: span(24, 30), boot: [4, 5, 8, 9, 15], usb: [12, 13], serial: [17, 16], highest: 30 },
  esp32c61: { flash: [...span(14, 17), ...span(19, 21)], boot: [8, 9], usb: [12, 13], serial: [10, 11], highest: 29 },
  esp32h2: { flash: span(15, 21), boot: [8, 9], usb: [26, 27], serial: [23, 24], highest: 27 },
  esp32p4: { boot: [35, 36], usb: [24, 25], serial: [38, 37], highest: 54 },
};
/** The processors of the common boards, for when the package is not installed. */
const BOARDS: Record<string, string> = { uno: 'atmega328p', nano: 'atmega328p', mega: 'atmega2560' };
/** On AVR the pins' numbers are the package's choice. These facts hold for Arduino's own. */
export function chipOf(fqbn: string | null | undefined, map?: BoardMap | null): Chip | undefined {
  const [maker, , id = ''] = fqbn?.split(':') ?? [];
  const chip = map?.chip || BOARDS[id] || id;
  return chip.startsWith('atmega') && maker !== 'arduino' ? undefined : CHIPS[chip];
}

const CHIP_NAMES: [RegExp, string][] = [[/^atmega/, 'ATmega'], [/^attiny/, 'ATtiny'], [/^at90/, 'AT90'], [/^esp32(?=.)/, 'ESP32-'], [/^cortex-/, 'Cortex-'], [/^imxrt/, 'i.MX RT']];
/** As its maker writes it. */
export function chipName(chip: string): string {
  for (const [is, say] of CHIP_NAMES) if (is.test(chip)) return say + chip.replace(is, '').toUpperCase().replace('PLUS', '+');
  return chip.toUpperCase();
}
export const isPort = (label: string) => /^P[A-Z]\d+$/.test(label);

export const order = (p: string) => (p.startsWith('A') ? 100 + Number(p.slice(1)) : Number(p));

/** The pin that a number or name in a sketch means on this board. */
export function pinNamed(map: BoardMap | null | undefined, word: string): BoardPin | undefined {
  if (/^\d+$/.test(word)) return map?.pins.find((p) => p.number === Number(word));
  return map?.pins.find((p) => p.label === word) ?? map?.pins.find((p) => p.names.includes(word));
}

/** What to know about a pin before something is wired to it. */
export function limits(chip: Chip | undefined, n: number, fqbn = ''): string[] {
  const notes: string[] = [];
  if (chip?.flash?.includes(n)) notes.push('Connected to the flash chip. Using it stops the board');
  if (chip === CHIPS.esp32s3 && n >= 33 && n <= 37 && /PSRAM=opi/.test(fqbn)) notes.push('Connected to the memory chip, as set under “PSRAM”');
  if (chip?.boot?.includes(n)) notes.push('Read while the board starts. What is wired to it can keep the board from starting');
  if (chip?.usb?.includes(n)) notes.push('Used by the USB connection');
  return notes;
}
export const onlyInput = (chip: Chip | undefined, n: number) => !!chip?.inputOnly?.includes(n);

const ROLES: [RegExp, string][] = [[/^LED_BUILTIN$/, 'LED'], [/^RGB_BUILTIN$/, 'Color LED'], [/^(SDA|SCL|MOSI|MISO|SCK|SS|TX|RX)\d?$/, ''], [/^DAC\d*$/, ''], [/^A\d+$/, ''], [/^D\d+$/, '']];
/** What a pin is also known for, the most useful first. */
export function roles(pin: BoardPin): string[] {
  const all = ROLES.flatMap(([is, say]) => pin.names.filter((n) => is.test(n)).map((n) => say || n));
  // Beside the port's name, the number that sketches use.
  return [...new Set(isPort(pin.label) ? [String(pin.number), ...all] : all)].filter((n) => n !== `D${pin.label}`);
}

/** Reads which pins a sketch uses. Only what the code says plainly: numbers and named constants. */
export function pinsOf(source: string, fqbn?: string | null, map?: BoardMap | null): Pin[] {
  const code = source.replace(/\/\*[\s\S]*?\*\/|\/\/.*/g, '');
  const names = new Map<string, string>();
  /** `D4`, `PA5` and `LED_BUILTIN` mean something only to a board whose pins are known. */
  const known = (word: string) => /^A?\d+$/.test(word) || !!pinNamed(map, word);
  const name = (name: string, value: string) => { if (known(value)) names.set(name, value); };
  for (const m of code.matchAll(/#define\s+(\w+)\s+\(?(\w+)\b/g)) name(m[1]!, m[2]!);
  for (const m of code.matchAll(/\b(?:int|byte|uint8_t|short|auto|gpio_num_t|pin_size_t)\s+((?:\w+\s*=\s*\w+\s*,?\s*)+);/g))
    for (const one of m[1]!.matchAll(/(\w+)\s*=\s*(\w+)/g)) name(one[1]!, one[2]!);

  interface Use { labels: Set<string>; out: boolean; in: boolean; pwm: boolean; analog: boolean }
  const used = new Map<string, Use>();
  const add = (word: string, fallback: string, how: Partial<Use> = {}) => {
    const said = names.get(word) ?? (known(word) ? word : null);
    if (!said) return;
    const pin = pinNamed(map, said)?.label ?? said;
    const use = used.get(pin) ?? { labels: new Set(), out: false, in: false, pwm: false, analog: false };
    if (names.has(word)) use.labels.add(word);
    else if (!use.labels.size) use.labels.add(fallback);
    for (const k of ['out', 'in', 'pwm', 'analog'] as const) use[k] ||= !!how[k];
    used.set(pin, use);
  };
  for (const m of code.matchAll(/\bpinMode\s*\(\s*(\w+)\s*,\s*(\w+)/g)) {
    const input = m[2]!.startsWith('INPUT');
    add(m[1]!, input ? 'Input' : 'Output', input ? { in: true } : { out: true });
  }
  for (const m of code.matchAll(/\b(digital|analog)(Read|Write)\s*\(\s*(\w+)/g)) {
    const read = m[2] === 'Read';
    add(m[3]!, read ? 'Input' : 'Output', { analog: m[1] === 'analog' && read, pwm: m[1] === 'analog' && !read, out: !read });
  }
  for (const m of code.matchAll(/\b(\w+)\s*\.\s*attach\s*\(\s*(\w+)/g)) add(m[2]!, m[1]!, { out: true });

  const chip = chipOf(fqbn, map);
  const pwm = map?.pins.some((p) => p.pwm);
  const serial = usesSerial(code);
  const wifi = /#include\s*<(WiFi|WiFiManager|esp_now|WebServer|HTTPClient)\.h>/.test(code);
  const servo = /#include\s*<Servo\.h>/.test(code);
  const result = [...used].map(([pin, use]): Pin => {
    const notes: string[] = [];
    const there = pinNamed(map, pin);
    const n = there?.number ?? (pin.startsWith('A') ? -1 : Number(pin));
    if (use.labels.size > 1) notes.push(`${[...use.labels].join(' and ')} share this pin`);
    if (map?.complete ? !there : chip && (n > chip.highest || chip.missing?.includes(n))) notes.push('This board has no such pin');
    notes.push(...limits(chip, n, fqbn!));
    if (onlyInput(chip, n) && use.out) notes.push('This pin can only be an input');
    if (serial && chip?.serial?.includes(n)) notes.push('Used by Serial');
    if (use.pwm && (pwm ? there && !there.pwm : n >= 0 && chip?.pwm && !chip.pwm.includes(n))) notes.push('analogWrite only switches this pin fully on or off');
    if (chip === AVR && servo && use.pwm && (n === 9 || n === 10)) notes.push('The Servo library turns analogWrite off on this pin');
    if (wifi && use.analog && chip?.adc2?.includes(n)) notes.push('analogRead does not work here while Wi-Fi is on');
    return { pin, use: [...use.labels].join(', '), notes };
  });
  return sorted(result, map);
}

/** In the board's order. */
export function sorted(pins: Pin[], map?: BoardMap | null): Pin[] {
  const at = (p: string) => pinNamed(map, p)?.number ?? order(p);
  return pins.sort((a, b) => at(a.pin) - at(b.pin));
}

export const usesSerial = (source: string) => /\bSerial\s*\.\s*begin\s*\(/.test(source);

export const HELPER = 'bench_pins.h';

/** A file for the sketch that reports the levels of its pins. Added only when the user asks for it. */
export function helper(pins: Pin[]): string {
  const list = (analog: boolean) => pins.map((p) => p.pin).filter((p) => /^A\d/.test(p) === analog);
  const report = (name: string, read: string, p: string[]) => p.length
    ? `  static const uint8_t ${name}[] = {${p.join(', ')}};\n  static const char *const ${name}Names[] = {${p.map((n) => `"${n}"`).join(', ')}};\n  for (uint8_t i = 0; i < ${p.length}; i++) {\n    Serial.print(${name}Names[i]);\n    Serial.print('=');\n    Serial.print(${read}(${name}[i]));\n    Serial.print(' ');\n  }\n` : '';
  return `// Added by BenchIDE to show live pin levels. It costs a little memory and time.
// Delete this file, its #include and benchPins() to remove it.
#pragma once
#include <Arduino.h>

// Call this in loop(). It prints one line, at most ten times a second.
inline void benchPins() {
  static unsigned long last = 0;
  if (millis() - last < 100) return;
  last = millis();
  Serial.print("\\n~pins ");
${report('digital', 'digitalRead', list(false))}${report('analog', 'analogRead', list(true))}  Serial.println();
}
`;
}

/** The main file with the helper put to use, or null when loop() cannot be found. */
export function withHelper(source: string): string | null {
  const loop = /(\bvoid\s+loop\s*\([^)]*\)\s*\{)/;
  if (!loop.test(source)) return null;
  const called = /\bbenchPins\s*\(/.test(source) ? source : source.replace(loop, '$1\n  benchPins();');
  return called.includes(`"${HELPER}"`) ? called : `#include "${HELPER}"\n${called}`;
}
