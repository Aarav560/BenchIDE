// The module creator: what a module can be put together from, and how that becomes a panel. Drawn by panels/shared/pieces.js.
import type { PanelInfo, PanelInput } from './backend';

export type Kind = 'number' | 'gauge' | 'bar' | 'chart' | 'radar' | 'light' | 'button' | 'slider' | 'switch' | 'text';
export type Piece = { kind: Kind; label: string; wide?: boolean } & Partial<Record<Part, string>>;
type Part = 'field' | 'field2' | 'unit' | 'low' | 'high' | 'reach' | 'when' | 'limit' | 'text' | 'on' | 'off';

/** What can be set for a piece: the key, its name, and whether it is the name of a value, a number or text. */
type Setting = [key: Part, name: string, type: 'value' | 'number' | 'text' | 'when', hint?: string];
const VALUE: Setting = ['field', 'Value', 'value'];
const UNIT: Setting = ['unit', 'Unit', 'text', 'cm'];
const RANGE: Setting[] = [['low', 'From', 'number'], ['high', 'To', 'number']];

interface About { name: string; about: string; start: Omit<Piece, 'kind'>; settings: Setting[]; sends?: true; full?: true }
export const KINDS: Record<Kind, About> = {
  number: { name: 'Number', about: 'The newest value, large', start: { label: 'Temperature', field: 'temperature', unit: '°C' }, settings: [VALUE, UNIT] },
  gauge: { name: 'Gauge', about: 'A dial between two limits', start: { label: 'Speed', field: 'speed', unit: '', low: '0', high: '100' }, settings: [VALUE, UNIT, ...RANGE] },
  bar: { name: 'Bar', about: 'How full, from left to right', start: { label: 'Battery', field: 'battery', unit: '%', low: '0', high: '100' }, settings: [VALUE, UNIT, ...RANGE] },
  chart: { name: 'Chart', about: 'The last 20 seconds as a line', start: { label: 'Light', field: 'light', unit: '', low: '', high: '' }, settings: [VALUE, UNIT, ['low', 'From', 'number', 'Auto'], ['high', 'To', 'number', 'Auto']], full: true },
  radar: { name: 'Radar', about: 'Distances around a turning sensor', start: { label: 'Sonar', field: 'angle', field2: 'distance', unit: 'cm', low: '0', high: '180', reach: '100' }, settings: [['field', 'Angle', 'value'], ['field2', 'Distance', 'value'], ['low', 'From degree', 'number'], ['high', 'To degree', 'number'], ['reach', 'Range', 'number'], UNIT], full: true },
  light: { name: 'Light', about: 'On when a value passes a limit', start: { label: 'Too hot', field: 'temperature', when: 'above', limit: '30' }, settings: [VALUE, ['when', 'On when it is', 'when'], ['limit', 'Limit', 'number']] },
  button: { name: 'Button', about: 'Sends a text to the board', start: { label: 'Start', text: 'start' }, settings: [['text', 'Sends', 'text']], sends: true },
  slider: { name: 'Slider', about: 'Sends a number to the board', start: { label: 'Speed', text: 'speed {}', low: '0', high: '255' }, settings: [['text', 'Sends, {} is the number', 'text'], ...RANGE], sends: true, full: true },
  switch: { name: 'Switch', about: 'Sends one text for on, one for off', start: { label: 'Lamp', on: 'lamp 1', off: 'lamp 0' }, settings: [['on', 'On sends', 'text'], ['off', 'Off sends', 'text']], sends: true },
  text: { name: 'Heading', about: 'A title above other pieces', start: { label: 'Motors' }, settings: [], full: true },
};
export const MOST = 40;

export const piece = (kind: Kind, more: Partial<Piece> = {}): Piece => ({ kind, ...KINDS[kind].start, ...more });

/** Whole modules to start from. */
export const STARTS: { name: string; pieces: () => Piece[] }[] = [
  { name: 'Radar', pieces: () => [piece('radar'), piece('number', { label: 'Distance', field: 'distance', unit: 'cm' }), piece('light', { label: 'Something is close', field: 'distance', when: 'below', limit: '20' })] },
  { name: 'Weather station', pieces: () => [piece('number'), piece('number', { label: 'Humidity', field: 'humidity', unit: '%' }), piece('chart', { label: 'Temperature', field: 'temperature', unit: '°C' }), piece('bar', { label: 'Humidity', field: 'humidity' })] },
  { name: 'Robot control', pieces: () => [piece('button', { label: 'Forward', text: 'forward' }), piece('button', { label: 'Stop', text: 'stop' }), piece('button', { label: 'Back', text: 'back' }), piece('slider'), piece('switch'), piece('bar')] },
];
/** One piece for each value that the board sends. */
export const fromFields = (fields: string[]) => fields.slice(0, 12).map((field) => piece('chart', { label: field, field, unit: '' }));

/** Keeps only what a piece can have. The list may come from somebody else's file. */
export function clean(list: unknown): Piece[] {
  if (!Array.isArray(list)) return [];
  return list.slice(0, MOST).flatMap((given: unknown) => {
    const p = (given ?? {}) as Record<string, unknown>;
    if (typeof p.kind !== 'string' || !Object.hasOwn(KINDS, p.kind)) return [];
    const kind = p.kind as Kind;
    const text = (v: unknown, other = '') => (typeof v === 'string' || typeof v === 'number' ? String(v).slice(0, 200) : other);
    const out: Piece = { kind, label: text(p.label) };
    for (const [key] of KINDS[kind].settings) out[key] = text(p[key], KINDS[kind].start[key] ?? '');
    if (p.wide === true) out.wide = true;
    return [out];
  });
}

/** The values that the pieces show. They can be tied to other names later, as with any panel. */
export function inputsOf(pieces: Piece[]): PanelInput[] {
  const names = pieces.flatMap((p) => KINDS[p.kind].settings.filter(([, , type]) => type === 'value').map(([key]) => (p[key] ?? '').trim())).filter(Boolean);
  return [...new Set(names)].map((n) => ({ id: n, name: n, matches: [n], optional: false }));
}

/** What is still missing before it can be saved, if anything. */
export function trouble(name: string, pieces: Piece[]): string | null {
  if (!name.trim()) return 'Give the module a name.';
  if (!idOf(name)) return 'The name needs at least one letter from a to z.';
  if (!pieces.length) return 'Add at least one piece.';
  for (const p of pieces) {
    const about = KINDS[p.kind];
    const which = `${about.name} “${p.label}”`;
    if (!p.label.trim()) return `A ${about.name.toLowerCase()} has no label.`;
    for (const [key, title, type, hint] of about.settings) {
      const v = (p[key] ?? '').trim();
      if (type === 'value' && !v) return `${which}: choose the value it shows.`;
      if (type === 'number' && (v ? Number.isNaN(Number(v)) : hint !== 'Auto')) return `${which}: “${title}” needs a number.`;
    }
    if (p.low?.trim() && p.high?.trim() && Number(p.low) >= Number(p.high)) return `${which}: “To” has to be larger than “From”.`;
  }
  return null;
}

/** The name of its folder. */
export const idOf = (name: string) =>
  name.normalize('NFKD').toLowerCase().replace(/[\u0300-\u036f]/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^[^a-z]+|-+$/g, '').slice(0, 40).replace(/-+$/, '');

export const tidy = (pieces: Piece[]): Piece[] => clean(pieces).map((p) => {
  for (const key of ['label', 'field', 'field2', 'low', 'high', 'reach', 'limit'] as const) if (p[key] !== undefined) p[key] = p[key]!.trim();
  return p;
});

export function manifestOf(id: string, name: string, version: string, given: Piece[]) {
  const pieces = tidy(given);
  const kinds = [...new Set(pieces.map((p) => KINDS[p.kind].name.toLowerCase()))];
  return {
    id, name: name.trim(), version, about: `Made with the module creator: ${new Intl.ListFormat('en').format(kinds)}.`,
    inputs: inputsOf(pieces), settings: [], permissions: pieces.some((p) => KINDS[p.kind].sends) ? ['send'] : [], pieces,
  };
}

/** The preview is a panel like any other, in the same closed-off frame. It draws these pieces instead of its own. */
export const previewOf = (pieces: Piece[], pretend: boolean): PanelInfo => ({
  id: 'maker', name: 'Preview', version: '1', about: '', inputs: inputsOf(pieces), permissions: [], built_in: true, allowed: [], folder: null,
  settings: [{ id: 'pieces', name: '', value: JSON.stringify(clean(pieces)) }, { id: 'pretend', name: '', value: pretend }],
});

/** The module's own file. JSON is also JavaScript, so nothing in a label can become code. */
export const codeOf = (pieces: Piece[]) => `// Made with the module creator. Edit it there, or change this file by hand: see docs/PANELS.md for what it can do.
import { run } from '/shared/pieces.js';

const pieces = ${JSON.stringify(tidy(pieces), null, 2)};

export default (panel) => run(panel, pieces);
`;
