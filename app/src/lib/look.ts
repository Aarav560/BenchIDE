import type { Rgb } from './dither';

export type Theme = 'black' | 'graphite' | 'light';
/** What can have a colour of its own. The first ones are for the window, the others for the code. */
export const PARTS = {
  tint: 'Highlight', back: 'Background', card: 'Editor and pages', ink: 'Text', error: 'Errors',
  code: 'Code', keyword: 'Keywords', type: 'Types', call: 'Functions', constant: 'Constants', string: 'Text in quotes', number: 'Numbers', comment: 'Comments',
} as const;
export type Part = keyof typeof PARTS;
/** Colours as #rrggbb. A part that is not named keeps the colour of the theme. */
export type Custom = Partial<Record<Part, string>>;

interface Base { ink: Rgb; soft: Rgb; dim: Rgb; back: Rgb; card: Rgb; pop: Rgb; code: Rgb; tints: Rgb[] }
interface Colours extends Base { error: Rgb; warn: Rgb; tint: Rgb | null; syntax: Partial<Record<Part, Rgb>>; ui: string; mono: string }

const BRIGHT: Rgb[] = [[169, 188, 255], [255, 190, 150], [150, 226, 190], [232, 170, 240], [240, 216, 140]];
export const THEMES: Record<Theme, Base & { name: string }> = {
  black: { name: 'Black', ink: [242, 242, 243], soft: [160, 160, 166], dim: [128, 128, 135], back: [0, 0, 0], card: [13, 13, 14], pop: [27, 27, 29], code: [213, 213, 217], tints: BRIGHT },
  graphite: { name: 'Graphite', ink: [242, 242, 243], soft: [172, 172, 178], dim: [146, 146, 153], back: [28, 28, 31], card: [38, 38, 42], pop: [54, 54, 59], code: [218, 218, 222], tints: BRIGHT },
  light: {
    name: 'Light', ink: [20, 20, 22], soft: [88, 88, 95], dim: [105, 105, 112], back: [226, 226, 230], card: [252, 252, 253], pop: [255, 255, 255], code: [44, 44, 50],
    tints: [[52, 84, 200], [186, 84, 24], [14, 122, 78], [150, 52, 168], [132, 98, 8]],
  },
};

/** Whole sets to start from. They only fill in the parts below, so every one of them can be changed afterwards. */
export const SETS: { name: string; theme: Theme; custom: Custom }[] = [
  { name: 'Plain', theme: 'black', custom: {} },
  { name: 'Workbench', theme: 'black', custom: { tint: '#5fd0c5', keyword: '#5fd0c5', type: '#5fd0c5', call: '#f0a35e', constant: '#7fb2f0', string: '#a8d08d', number: '#e6cf7a', comment: '#7c8a8a' } },
  { name: 'Violet', theme: 'graphite', custom: { back: '#1b1826', card: '#242033', tint: '#c3a6ff', keyword: '#ff8fc7', type: '#8be0f0', call: '#8fe6a2', constant: '#c3a6ff', string: '#f1e58b', number: '#c3a6ff', comment: '#8b86a8' } },
  { name: 'Amber screen', theme: 'black', custom: { back: '#0a0600', card: '#120b02', ink: '#ffc766', code: '#ffb638', tint: '#ffb638', keyword: '#ffdf9e', type: '#ffdf9e', call: '#ffcb6b', constant: '#ffa51f', string: '#e89b2c', number: '#ffa51f', comment: '#a37333' } },
  { name: 'Paper', theme: 'light', custom: { back: '#e9e2d3', card: '#faf6ec', ink: '#2b2620', code: '#3a342c', tint: '#a4471f', keyword: '#a4471f', type: '#7a5a00', call: '#1f5f8b', constant: '#7b3f98', string: '#3c6e2f', number: '#7b3f98', comment: '#7f7462' } },
];

/** Fonts for code. The first comes with the app; the others are offered when this computer has them. */
export const CODE_FONTS = ['Geist Mono Variable', 'Cascadia Code', 'Cascadia Mono', 'Consolas', 'JetBrains Mono', 'Fira Code', 'Source Code Pro', 'IBM Plex Mono', 'Hack', 'DejaVu Sans Mono', 'Liberation Mono', 'Lucida Console', 'Courier New'];
export const UI_FONTS = ['Inter Variable', 'Segoe UI', 'Calibri', 'Verdana', 'Tahoma', 'Trebuchet MS', 'Arial', 'DejaVu Sans', 'Liberation Sans', 'Georgia', 'Comic Sans MS'];
export const fontName = (font: string) => font.replace(/ Variable$/, '');
/** A font's name ends up in a style, so nothing but a name gets through. */
export const cleanFont = (font: unknown) => (typeof font === 'string' && /^[\p{L}\p{N} ._-]{1,60}$/u.test(font) ? font.trim() : '');

/** Whether this computer has a font: a missing one is as wide as the one that stands in for it. */
export function hasFont(font: string): boolean {
  if (!cleanFont(font)) return false;
  const g = document.createElement('canvas').getContext('2d')!;
  const width = (family: string) => { g.font = `40px ${family}`; return g.measureText('mmMwWil10O@&').width; };
  return ['monospace', 'serif', 'sans-serif'].some((other) => width(`"${font}", ${other}`) !== width(other));
}

export const toRgb = (hex: unknown): Rgb | null => {
  const m = typeof hex === 'string' && /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex);
  return m ? [parseInt(m[1]!, 16), parseInt(m[2]!, 16), parseInt(m[3]!, 16)] : null;
};
export const toHex = (c: Rgb) => `#${c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('')}`;
const mix = (a: Rgb, b: Rgb, share: number) => a.map((v, i) => Math.round(v + (b[i]! - v) * share)) as Rgb;
const light = (c: Rgb) => c.map((v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i]!, 0);
/** How well two colours stand apart: 1 not at all, 21 like black on white. */
export const contrast = (a: Rgb, b: Rgb) => { const [x, y] = [light(a), light(b)].sort((p, q) => q - p) as [number, number]; return (x + 0.05) / (y + 0.05); };
const WHITE: Rgb = [242, 242, 243], BLACK: Rgb = [20, 20, 22];
const onto = (c: Rgb) => (contrast(WHITE, c) >= contrast(BLACK, c) ? WHITE : BLACK);

export interface Wish { theme: Theme; custom: Custom; codeFont: string; uiFont: string }

/** The theme with one's own colours. What was not chosen follows from what was, so that it stays readable. */
export function compose(wish: Wish): Colours & { dark: boolean } {
  const base = THEMES[wish.theme] ?? THEMES.black;
  const own = (part: Part) => toRgb(wish.custom?.[part]);
  const [back, card, tint] = [own('back') ?? base.back, own('card') ?? base.card, own('tint')];
  const dark = contrast(WHITE, card) > contrast(BLACK, card);
  const ink = own('ink') ?? (contrast(base.ink, card) < 4.5 || contrast(base.ink, back) < 3 ? onto(card) : base.ink);
  const same = !own('back') && !own('card') && !own('ink');
  const code = own('code') ?? (own('ink') || contrast(base.code, card) < 4.5 ? mix(ink, card, 0.1) : base.code);
  const syntax: Colours['syntax'] = {};
  for (const part of ['keyword', 'type', 'call', 'constant', 'string', 'number', 'comment'] as const) { const c = own(part); if (c) syntax[part] = c; }
  return {
    ink, back, card, code, tint, syntax, dark,
    soft: same ? base.soft : mix(ink, card, 0.3), dim: same ? base.dim : mix(ink, card, 0.43), pop: same ? base.pop : mix(card, dark ? WHITE : [255, 255, 255], dark ? 0.07 : 0.6),
    tints: tint ? [tint] : dark === (base !== THEMES.light) ? base.tints : dark ? BRIGHT : THEMES.light.tints,
    error: own('error') ?? (dark ? [255, 95, 82] : [205, 40, 28]), warn: dark ? [232, 180, 94] : [150, 96, 10],
    ui: `"${cleanFont(wish.uiFont) || UI_FONTS[0]}", "Segoe UI", sans-serif`, mono: `"${cleanFont(wish.codeFont) || CODE_FONTS[0]}", Consolas, monospace`,
  };
}

/** The colours in use. Read by everything that draws on a canvas. */
export let look: Colours = compose({ theme: 'black', custom: {}, codeFont: '', uiFont: '' });
export let dark = true;

const rgb = (c: Rgb) => c.join(' ');
/** The colour of text and lines, as strong as `alpha`. */
export const ink = (alpha: number) => `rgb(${rgb(look.ink)} / ${alpha})`;
export const soft = () => `rgb(${rgb(look.soft)})`;

/** The same names are used by the panels in frames. */
export function variables(): Record<string, string> {
  return {
    '--a': rgb(look.ink), ...Object.fromEntries((['soft', 'dim', 'back', 'card', 'pop', 'code'] as const).map((k) => [`--${k}`, `rgb(${rgb(look[k])})`])),
    '--scheme': dark ? 'dark' : 'light', '--warn': `rgb(${rgb(look.warn)})`, '--err': `rgb(${rgb(look.error)})`, '--errink': `rgb(${rgb(onto(look.error))})`, '--ui': look.ui, '--mono': look.mono,
  };
}

/** The colours of the code, in one place for the editor and for the sample in the settings. */
export function syntax(tint: Rgb): Record<'keyword' | 'type' | 'call' | 'constant' | 'string' | 'number' | 'comment', Rgb> {
  const s = look.syntax;
  const keyword = s.keyword ?? look.ink;
  return { keyword, type: s.type ?? keyword, call: s.call ?? look.code, constant: s.constant ?? look.code, string: s.string ?? tint, number: s.number ?? tint, comment: s.comment ?? look.dim };
}

export function wear(wish: Wish) {
  const { dark: isDark, ...next } = compose(wish);
  look = next;
  dark = isDark;
  for (const [name, value] of Object.entries(variables())) document.documentElement.style.setProperty(name, value);
}
