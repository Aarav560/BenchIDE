// Where the pins are on boards whose layout their maker or KiCad's library documents. Everything else about a pin comes
// from the installed board package. A board that is not here is drawn with its pins in number order, and says so.
//
// `left` and `right` go from the top down, seen from above. `name=pin` is a label that the package does not know; `-` is a gap.

export interface Layout { name: string; usb: 'top' | 'bottom'; left: string[]; right: string[]; /** Two rows across the lower edge. */ foot?: [string[], string[]]; about?: string }

const split = (s: string) => s.split(' ');
/** Numbered as on a chip: down the left side and up the right one. */
const dip = (name: string, usb: Layout['usb'], pins: string, about?: string): Layout => {
  const all = split(pins);
  return { name, usb, left: all.slice(0, all.length / 2), right: all.slice(all.length / 2).reverse(), about };
};
const sides = (name: string, usb: Layout['usb'], left: string, right: string, about?: string): Layout => ({ name, usb, left: split(left), right: split(right), about });
const like = (board: string) => `Drawn as ${board}. Other boards with this chip use the same numbers in other places.`;

// Arduino's data sheets and KiCad 9, MCU_Module.
// On the RP2040 Connect the radio chip reads A6 and A7, so its package gives them no number.
const nano = (name: string, corner = 'AREF', second = 'RST', late = 'A4 A5') => dip(name, 'bottom', `1 0 RST GND 2 3 4 5 6 7 8 9 10 11 12 13 3V3 ${corner} A0 A1 A2 A3 ${late} A6 A7 5V ${second} GND VIN`);
/** This package counts the chip's pins, not the board's, so the printed numbers need their D. */
const printed = (l: Layout): Layout => ({ ...l, left: l.left.map((n) => n.replace(/^\d+$/, 'D$&')), right: l.right.map((n) => n.replace(/^\d+$/, 'D$&')) });
const pico = (name: string) => dip(name, 'top', '0 1 GND 2 3 4 5 GND 6 7 8 9 GND 10 11 12 13 GND 14 15 16 17 GND 18 19 20 21 GND 22 RUN 26 27 AGND 28 VREF 3V3 3V3EN GND VSYS VBUS');
const feather = (name: string) => sides(name, 'top', `RST 3V3 AREF GND A0 A1 A2 A3 A4 A5 SCK MOSI MISO RX=0 TX=1 NC`, '- - - - BAT EN USB 13 12 11 10 9 6 5 SCL SDA');
// Seeed Studio's wiki: the same places on every XIAO.
const xiao = sides('XIAO', 'top', 'D0 D1 D2 D3 D4 D5 D6', '5V GND 3V3 D10 D9 D8 D7');
const XIAO_NUMBERS: Layout = { ...xiao, left: split('0 1 2 3 4 5 6'), right: split('5V GND 3V3 10 9 8 7') };
// The NodeMCU 1.0 schematic.
const nodemcu = sides('NodeMCU 1.0', 'bottom', 'A0 RSV RSV SD3=10 SD2=9 SD1=8 CMD=11 SD0=7 CLK=6 GND 3V3 EN RST GND VIN', 'D0 D1 D2 D3 D4 3V3 GND D5 D6 D7 D8 RX=3 TX=1 GND 3V3');
const mini = sides('D1 mini', 'bottom', 'RST A0 D0 D5 D6 D7 D8 3V3', 'TX=1 RX=3 D1 D2 D3 D4 GND 5V');
// Espressif's user guides.
const devkit = {
  esp32: sides('ESP32-DevKitC V4', 'bottom', '3V3 EN VP=36 VN=39 34 35 32 33 25 26 27 14 12 GND 13 D2=9 D3=10 CMD=11 5V', 'GND 23 22 TX RX 21 GND 19 18 5 17 16 4 0 2 15 D1=8 D0=7 CLK=6', like('Espressif’s ESP32-DevKitC V4')),
  esp32s2: sides('ESP32-S2-DevKitC-1', 'bottom', '3V3 3V3 RST 4 5 6 7 15 16 17 18 8 3 46 9 10 11 12 13 14 5V GND', 'GND TX RX 1 2 42 41 40 39 38 37 36 35 0 45 34 33 21 20 19 GND GND', like('Espressif’s ESP32-S2-DevKitC-1')),
  esp32s3: sides('ESP32-S3-DevKitC-1', 'bottom', '3V3 3V3 RST 4 5 6 7 15 16 17 18 8 3 46 9 10 11 12 13 14 5V GND', 'GND TX=43 RX=44 1 2 42 41 40 39 38 37 36 35 0 45 48 47 21 20 19 GND GND', like('Espressif’s ESP32-S3-DevKitC-1')),
  esp32c3: sides('ESP32-C3-DevKitM-1', 'bottom', 'GND 3V3 3V3 2 3 GND RST GND 0 1 10 GND 5V 5V GND', 'GND TX=21 RX=20 GND 9 8 GND 7 6 5 4 GND 18 19 GND', like('Espressif’s ESP32-C3-DevKitM-1')),
  esp32c6: sides('ESP32-C6-DevKitC-1', 'bottom', '3V3 RST 4 5 6 7 0 1 8 10 11 2 3 5V GND NC', 'GND TX=16 RX=17 15 23 22 21 20 19 18 9 GND 13 12 GND NC', like('Espressif’s ESP32-C6-DevKitC-1')),
  esp32h2: sides('ESP32-H2-DevKitM-1', 'bottom', '3V3 RST 0 1 2 3 N=13 N=14 4 5 NC VBAT GND 5V GND', 'GND TX=24 RX=23 10 11 25 12 8 22 GND 9 GND 27 26 GND', like('Espressif’s ESP32-H2-DevKitM-1')),
};
const huzzah32 = sides('HUZZAH32', 'top', 'RST 3V3 NC GND A0 A1 A2 A3 A4 A5 SCK MOSI MISO RX TX 21', '- - - - BAT EN USB 13 12 27 33 15 32 14 SCL SDA');
// PJRC's pinout card.
const teensy40 = sides('Teensy 4.0', 'top', 'GND 0 1 2 3 4 5 6 7 8 9 10 11 12', 'VIN GND 3V3 23 22 21 20 19 18 17 16 15 14 13');
const teensy41 = sides('Teensy 4.1', 'top', `${teensy40.left.join(' ')} 3V3 24 25 26 27 28 29 30 31 32`, `${teensy40.right.join(' ')} GND 41 40 39 38 37 36 35 34 33`);

// Arduino's data sheet of the Mega, turned so that its USB socket is at the top.
const mega: Layout = {
  ...sides('Mega 2560', 'top', 'NC IOREF RST 3V3 5V GND GND VIN - A0 A1 A2 A3 A4 A5 A6 A7 - A8 A9 A10 A11 A12 A13 A14 A15 -', 'SCL SDA AREF GND 13 12 11 10 9 8 - 7 6 5 4 3 2 1 0 - 14 15 16 17 18 19 20 21'),
  foot: [split('GND 52 50 48 46 44 42 40 38 36 34 32 30 28 26 24 22 5V'), split('GND 53 51 49 47 45 43 41 39 37 35 33 31 29 27 25 23 5V')],
};

const LAYOUTS: Record<string, Layout> = {
  'arduino:avr:mega': mega, 'arduino:avr:megaADK': mega, 'arduino:avr:nano': nano('Nano'), 'arduino:megaavr:nona4809': nano('Nano Every'),
  'arduino:mbed_nano:nanorp2040connect': nano('Nano RP2040 Connect', 'REF', 'REC', 'A4=SDA A5=SCL'), 'rp2040:rp2040:arduino_nano_connect': printed(nano('Nano RP2040 Connect', 'REF', 'REC', 'A4=SDA A5=SCL')),
  'rp2040:rp2040:rpipico': pico('Pico'), 'rp2040:rp2040:rpipicow': pico('Pico W'), 'arduino:mbed_rp2040:pico': pico('Pico'),
  'rp2040:rp2040:rpipico2': pico('Pico 2'), 'rp2040:rp2040:rpipico2w': pico('Pico 2 W'),
  'adafruit:avr:feather32u4': feather('Feather 32u4'), 'adafruit:samd:adafruit_feather_m0': feather('Feather M0'),
  'esp32:esp32:featheresp32': huzzah32,
  'esp32:esp32:XIAO_ESP32C3': xiao, 'esp32:esp32:XIAO_ESP32C5': xiao, 'esp32:esp32:XIAO_ESP32C6': xiao, 'esp32:esp32:XIAO_ESP32S3': xiao,
  'rp2040:rp2040:seeed_xiao_rp2040': xiao, 'rp2040:rp2040:seeed_xiao_rp2350': xiao, 'Seeeduino:samd:seeed_XIAO_m0': XIAO_NUMBERS,
  'esp8266:esp8266:nodemcuv2': nodemcu, 'esp8266:esp8266:d1_mini': mini, 'esp8266:esp8266:d1_mini_clone': mini, 'esp8266:esp8266:d1_mini_lite': mini, 'esp8266:esp8266:d1_mini_pro': mini,
  ...Object.fromEntries(Object.entries(devkit).map(([chip, l]) => [`esp32:esp32:${chip}`, l])),
  'esp32:esp32:esp32da': devkit.esp32,
  'teensy:avr:teensy40': teensy40, 'teensy:avr:teensy41': teensy41,
};
/** Boards in the shape of the Arduino Uno, with what is printed on them. */
const SHIELDS: Record<string, string> = {
  'arduino:avr:uno': 'UNO', 'arduino:avr:leonardo': 'LEONARDO',
  'arduino:renesas_uno:minima': 'UNO R4', 'arduino:renesas_uno:unor4wifi': 'UNO R4', 'arduino:megaavr:uno2018': 'UNO WiFi',
};

const plain = (fqbn: string | null | undefined) => fqbn?.split(':').slice(0, 3).join(':') ?? '';
export const layoutOf = (fqbn: string | null | undefined): Layout | undefined => LAYOUTS[plain(fqbn)];
export const shieldOf = (fqbn: string | null | undefined): string | undefined => SHIELDS[plain(fqbn)];
/** Every board with a drawing of its own. */
export const drawn = [...Object.keys(LAYOUTS), ...Object.keys(SHIELDS)];
