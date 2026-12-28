import { existsSync, readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import { EXAMPLES } from '../src/lib/gallery';
import { cleanFont, compose, contrast, SETS, THEMES, toHex, toRgb } from '../src/lib/look';
import { settle, shift } from '../src/lib/marks';
import { clean, inputsOf, trouble } from '../src/lib/module';

const said = (line: number, column: number, message = "expected ';' before '}' token") => ({ file: 'a.ino', line, column, message, error: true });

test('a forgotten semicolon is shown where it is missing', () => {
  const text = 'int led = 13\n\nvoid setup() {\n  delay(30)  // wait; a bit\n\n  // more\n}\n#define A 1\nint b;\n';
  expect(settle(said(3, 1, "expected ',' or ';' before 'void'"), text)).toMatchObject({ line: 1, column: 13, message: 'A ; is missing at the end of this line' });
  expect(settle(said(7, 1), text)).toMatchObject({ line: 4, column: 12 });
  expect(settle(said(7, 1, 'expected ‘;’ before ‘}’ token'), text).line).toBe(4);
  // Newer compilers name the right line, as something stands before the place they name.
  expect(settle(said(4, 12), text)).toEqual(said(4, 12));
  expect(settle(said(9, 1), text).line).toBe(9);
  expect(settle(said(7, 1, "expected ')' before '}' token"), text).line).toBe(7);
  expect(settle(said(4, 1), 'a "//" b\n/* x\n y */\n}').line).toBe(4);
  expect(settle(said(2, 1), 'print("a // b")\n}').column).toBe(16);
  expect(settle(said(99, 1), text).line).toBe(99);
});

test('marks move along with the text, and go when their line changes', () => {
  const marks = [said(3, 1), said(9, 1), { ...said(3, 1), file: 'b.h' }];
  expect(shift(marks, 'a.ino', [{ from: 3, to: 3, lines: 0 }]).map((m) => [m.file, m.line])).toEqual([['a.ino', 9], ['b.h', 3]]);
  expect(shift(marks, 'a.ino', [{ from: 1, to: 1, lines: 2 }, { from: 5, to: 7, lines: 0 }]).map((m) => m.line)).toEqual([5, 9, 3]);
  expect(shift(marks, 'a.ino', [])).toEqual(marks);
});

test('own colours: only real ones count, and the rest stays readable', () => {
  const wish = { theme: 'black' as const, custom: {}, codeFont: '', uiFont: '' };
  expect(compose(wish)).toMatchObject({ ink: THEMES.black.ink, soft: THEMES.black.soft, dark: true });
  expect(compose({ ...wish, custom: { ink: 'red; x', card: '#12' } as never }).ink).toEqual(THEMES.black.ink);
  const pale = compose({ ...wish, custom: { card: '#fff8e0', back: '#ffe9a8' } });
  expect(pale.dark).toBe(false);
  for (const c of [pale.ink, pale.code, pale.soft, pale.tints[0]!]) expect(contrast(c, pale.card)).toBeGreaterThan(4);
  expect(toHex(toRgb('#0aF3c9')!)).toBe('#0af3c9');
  expect(contrast([255, 255, 255], [0, 0, 0])).toBeCloseTo(21);
  expect(compose({ ...wish, theme: 'gone' as never, custom: undefined as never }).ink).toEqual(THEMES.black.ink);
});

test('every ready set can be read', () => {
  for (const s of SETS) {
    const c = compose({ theme: s.theme, custom: s.custom, codeFont: '', uiFont: '' });
    for (const [part, colour] of Object.entries({ ink: c.ink, code: c.code, soft: c.soft, tint: c.tints[0]!, ...c.syntax })) expect(contrast(colour, c.card), `${s.name}: ${part}`).toBeGreaterThan(4);
  }
});

test('a font is a name and nothing else', () => {
  expect(cleanFont('Cascadia Code')).toBe('Cascadia Code');
  for (const bad of ['a"; } body { display: none', 'x, y', '', 'url(x)', 4, null]) expect(cleanFont(bad)).toBe('');
});

test('every example module is complete and fits its sketch', () => {
  expect(new Set(EXAMPLES.map((e) => e.id)).size).toBe(EXAMPLES.length);
  for (const e of EXAMPLES) {
    const file = `src-tauri/examples-sketches/${e.sketch}/${e.sketch}.ino`;
    expect(existsSync(file), file).toBe(true);
    const source = readFileSync(file, 'utf8');
    expect(trouble(e.name, clean(e.pieces)), e.name).toBeFalsy();
    if (e.sketch !== 'radar') {
      for (const field of new Set(inputsOf(e.pieces).map((i) => i.id))) expect(source, `${e.name}: ${field}`).toContain(`${field}:`);
      for (const p of clean(e.pieces)) if (p.kind === 'button') expect(source).toContain(`"${p.text}"`);
    }
  }
});
