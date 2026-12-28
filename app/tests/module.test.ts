import { describe, expect, it } from 'vitest';
import { KINDS, STARTS, clean, codeOf, fromFields, idOf, inputsOf, manifestOf, piece, trouble, type Kind } from '../src/lib/module';

describe('modules', () => {
  it('are complete as they start', () => {
    for (const kind of Object.keys(KINDS) as Kind[]) expect(trouble('a', [piece(kind)]), kind).toBeNull();
    for (const s of STARTS) expect(trouble(s.name, s.pieces()), s.name).toBeNull();
    expect(trouble('a', fromFields(['x', 'y']))).toBeNull();
  });

  it('say what is missing', () => {
    expect(trouble(' ', [piece('text')])).toMatch(/name/);
    expect(trouble('Радар', [piece('text')])).toMatch(/letter/);
    expect(trouble('a', [])).toMatch(/at least one piece/);
    expect(trouble('a', [piece('gauge', { field: ' ' })])).toMatch(/choose the value/);
    expect(trouble('a', [piece('gauge', { high: 'x' })])).toMatch(/needs a number/);
    expect(trouble('a', [piece('gauge', { low: '5', high: '5' })])).toMatch(/larger/);
    expect(trouble('a', [piece('chart', { low: '', high: '' })])).toBeNull();
  });

  it('ask for each value once, and to send only when a piece sends', () => {
    const [radar] = STARTS;
    expect(inputsOf(radar!.pieces()).map((i) => i.id)).toEqual(['angle', 'distance']);
    expect(manifestOf('r', 'R', '1.0.0', radar!.pieces()).permissions).toEqual([]);
    expect(manifestOf('r', 'R', '1.0.0', [piece('button')]).permissions).toEqual(['send']);
  });

  it('take nothing strange from a file', () => {
    expect(clean('x')).toEqual([]);
    expect(clean([null, { kind: 'constructor' }, { kind: 'number', label: 'T', field: { a: 1 }, extra: 'x', low: '1' }])).toEqual([{ kind: 'number', label: 'T', field: 'temperature', unit: '°C' }]);
  });

  it('are data, never code', () => {
    const evil = '`; alert(1); "\\\n</script>\u2028';
    const code = codeOf([piece('text', { label: evil })]);
    const list = code.slice(code.indexOf('['), code.lastIndexOf('];') + 1);
    expect(new Function(`return ${list}`)()[0].label).toBe(evil.trim());
  });

  it('get a folder name from their name', () => {
    expect(idOf('Wetter – Küche 2')).toBe('wetter-kuche-2');
    expect(idOf('3D scan!')).toBe('d-scan');
    expect(idOf('x'.repeat(60))).toHaveLength(40);
  });
});
