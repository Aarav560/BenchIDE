// The example modules. Each is made of the same pieces as one's own, and has a sketch in src-tauri/examples-sketches.
import { piece, type Piece } from './module';

export interface Example { id: string; name: string; about: string; sketch: string; parts: string[]; note?: string; pieces: Piece[] }

const at = { low: '0', high: '100', unit: '%' };
export const EXAMPLES: Example[] = [
  {
    id: 'sonar-radar', name: 'Sonar radar', sketch: 'radar', about: 'Sweeps a distance sensor on a servo and draws what it sees.',
    parts: ['HC-SR04 distance sensor: Trig to pin 10, Echo to pin 11', 'Small servo: signal to pin 12'], note: 'Uses the Servo library. For an ESP32, use the ESP32Servo library and other pins.',
    pieces: [piece('radar', { reach: '40' }), piece('number', { label: 'Distance', field: 'distance', unit: 'cm' }), piece('light', { label: 'Something is close', field: 'distance', when: 'below', limit: '20' })],
  },
  {
    id: 'room-monitor', name: 'Room monitor', sketch: 'room-monitor', about: 'Temperature and brightness, with a line for the last 20 seconds.',
    parts: ['TMP36 temperature sensor: middle pin to A0', 'Light sensor to A1, with 10 kΩ from A1 to GND'],
    pieces: [piece('number'), piece('light', { label: 'Too warm', limit: '27' }), piece('chart', { label: 'Temperature', field: 'temperature', unit: '°C' }), piece('bar', { label: 'Brightness', field: 'light', wide: true, ...at })],
  },
  {
    id: 'parking-sensor', name: 'Parking sensor', sketch: 'parking-sensor', about: 'How far to the wall, and when to stop.',
    parts: ['HC-SR04 distance sensor: Trig to pin 5, Echo to pin 6'], note: 'On an ESP32, Echo goes to pin 18 through a voltage divider, because it gives 5 V.',
    pieces: [piece('gauge', { label: 'Distance', field: 'distance', unit: 'cm', low: '0', high: '200' }), piece('light', { label: 'Stop', field: 'distance', when: 'below', limit: '15' }), piece('chart', { label: 'Approach', field: 'distance', unit: 'cm', low: '0', high: '200' })],
  },
  {
    id: 'plant-watering', name: 'Plant watering', sketch: 'plant-watering', about: 'Watches the soil, and runs a pump when you press a button.',
    parts: ['Soil moisture sensor: signal to A0', 'Relay or MOSFET for the pump: signal to pin 7', 'A separate power supply for the pump'],
    pieces: [piece('gauge', { label: 'Soil moisture', field: 'moisture', ...at }), piece('light', { label: 'Needs water', field: 'moisture', when: 'below', limit: '30' }), piece('chart', { label: 'Moisture', field: 'moisture', ...at }), piece('light', { label: 'Pump is running', field: 'pump', limit: '0' }), piece('button', { label: 'Water now', text: 'water' }), piece('button', { label: 'Stop', text: 'stop' })],
  },
  {
    id: 'colour-lamp', name: 'Colour lamp', sketch: 'colour-lamp', about: 'Mixes the colour of an RGB LED with three sliders.',
    parts: ['RGB LED with a common cathode: red, green and blue to pins 9, 10 and 11, each through 220 Ω'],
    pieces: [piece('switch'), ...['Red', 'Green', 'Blue'].map((label) => piece('slider', { label, text: `${label.toLowerCase()} {}` }))],
  },
  {
    id: 'motor-control', name: 'Motor control', sketch: 'motor-control', about: 'Forward, back and stop for a DC motor, with a speed slider.',
    parts: ['L298N or similar motor driver: IN1 to pin 7, IN2 to pin 8, ENA to pin 9', 'A separate power supply for the motor'],
    pieces: [piece('gauge', { label: 'Speed', field: 'speed', unit: '%', low: '-100', high: '100', wide: true }), piece('button', { label: 'Back', text: 'back' }), piece('button', { label: 'Stop', text: 'stop' }), piece('button', { label: 'Forward', text: 'forward' }), piece('slider', { label: 'Speed', high: '100' })],
  },
  {
    id: 'joystick', name: 'Joystick', sketch: 'joystick', about: 'Both axes and the button of a joystick.',
    parts: ['Joystick: VRx to A0, VRy to A1, SW to pin 2'],
    pieces: [piece('gauge', { label: 'Left and right', field: 'x', low: '-100', high: '100' }), piece('gauge', { label: 'Up and down', field: 'y', low: '-100', high: '100' }), piece('light', { label: 'Pressed', field: 'pressed', limit: '0', wide: true }), piece('chart', { label: 'Left and right', field: 'x', low: '-100', high: '100' })],
  },
  {
    id: 'knob', name: 'Knob', sketch: 'knob', about: 'The simplest one: turn a knob and watch the value.',
    parts: ['Potentiometer: outer pins to 5V and GND, middle pin to A0'],
    pieces: [piece('gauge', { label: 'Knob', field: 'knob', wide: true, ...at }), piece('chart', { label: 'Knob', field: 'knob', ...at })],
  },
];
