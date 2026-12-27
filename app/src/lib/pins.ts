export interface Pin { pin: string; use: string }

/** Reads which pins a sketch uses. Only what the code says plainly: numbers and named constants. */
export function pinsOf(source: string): Pin[] {
  const code = source.replace(/\/\*[\s\S]*?\*\/|\/\/.*/g, '');
  const names = new Map<string, string>();
  for (const m of code.matchAll(/#define\s+(\w+)\s+(A?\d+)\b/g)) names.set(m[1]!, m[2]!);
  for (const m of code.matchAll(/\b(?:int|byte|uint8_t|short|auto)\s+((?:\w+\s*=\s*A?\d+\s*,?\s*)+);/g))
    for (const one of m[1]!.matchAll(/(\w+)\s*=\s*(A?\d+)/g)) names.set(one[1]!, one[2]!);

  const used = new Map<string, string>();
  const add = (word: string, fallback: string) => {
    const pin = names.get(word) ?? (/^A?\d+$/.test(word) ? word : null);
    if (pin && !used.has(pin)) used.set(pin, names.has(word) ? word : fallback);
  };
  for (const m of code.matchAll(/\bpinMode\s*\(\s*(\w+)\s*,\s*(\w+)/g))
    add(m[1]!, m[2]!.startsWith('INPUT') ? 'Input' : 'Output');
  for (const m of code.matchAll(/\b(digital|analog)(Read|Write)\s*\(\s*(\w+)/g))
    add(m[3]!, m[2] === 'Read' ? 'Input' : 'Output');
  for (const m of code.matchAll(/\b(\w+)\s*\.\s*attach\s*\(\s*(\w+)/g)) add(m[2]!, m[1]!);
  const order = (p: string) => (p.startsWith('A') ? 100 + Number(p.slice(1)) : Number(p));
  return [...used].map(([pin, use]) => ({ pin, use })).sort((a, b) => order(a.pin) - order(b.pin));
}

export const usesSerial = (source: string) => /\bSerial\s*\.\s*begin\s*\(/.test(source);
