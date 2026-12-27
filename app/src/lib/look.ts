import type { Rgb } from './dither';

export type Theme = 'black' | 'graphite' | 'light';
interface Colours { ink: Rgb; soft: Rgb; dim: Rgb; back: Rgb; card: Rgb; pop: Rgb; code: Rgb; tints: Rgb[] }

const BRIGHT: Rgb[] = [[169, 188, 255], [255, 190, 150], [150, 226, 190], [232, 170, 240], [240, 216, 140]];
export const THEMES: Record<Theme, Colours & { name: string }> = {
  black: { name: 'Black', ink: [242, 242, 243], soft: [160, 160, 166], dim: [128, 128, 135], back: [0, 0, 0], card: [13, 13, 14], pop: [27, 27, 29], code: [213, 213, 217], tints: BRIGHT },
  graphite: { name: 'Graphite', ink: [242, 242, 243], soft: [172, 172, 178], dim: [146, 146, 153], back: [28, 28, 31], card: [38, 38, 42], pop: [54, 54, 59], code: [218, 218, 222], tints: BRIGHT },
  light: {
    name: 'Light', ink: [20, 20, 22], soft: [88, 88, 95], dim: [105, 105, 112], back: [226, 226, 230], card: [252, 252, 253], pop: [255, 255, 255], code: [44, 44, 50],
    tints: [[52, 84, 200], [186, 84, 24], [14, 122, 78], [150, 52, 168], [132, 98, 8]],
  },
};

/** The colours in use. Read by everything that draws on a canvas. */
export let look: Colours = THEMES.black;
export let dark = true;

const rgb = (c: Rgb) => c.join(' ');
/** The colour of text and lines, as strong as `alpha`. */
export const ink = (alpha: number) => `rgb(${rgb(look.ink)} / ${alpha})`;
export const soft = () => `rgb(${rgb(look.soft)})`;

/** The same names are used by the panels in frames. */
export function variables(): Record<string, string> {
  return { '--a': rgb(look.ink), ...Object.fromEntries((['soft', 'dim', 'back', 'card', 'pop', 'code'] as const).map((k) => [`--${k}`, `rgb(${rgb(look[k])})`])), '--scheme': dark ? 'dark' : 'light', '--warn': dark ? '#e8b45e' : '#96600a' };
}

export function wear(theme: Theme) {
  look = THEMES[theme] ?? THEMES.black;
  dark = theme !== 'light';
  for (const [name, value] of Object.entries(variables())) document.documentElement.style.setProperty(name, value);
}
