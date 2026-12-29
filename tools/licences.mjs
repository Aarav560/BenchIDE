// Collects the licence of everything that is built into the app or comes with it: app/src/licences.json for the window
// and target/tools/LICENCES.txt for the installer, which runs this. By hand: `node tools/licences.mjs`.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const FILE = /^(licen[cs]e|copying|notice|unlicense|copyright|thirdpartynotices)/i;

const texts = [];
/** The number of a text. The same text is kept once, however its lines end. */
function add(text) {
  const clean = text.replace(/\r\n?/g, '\n').replace(/[ \t]+$/gm, '').replace(/^\n+|\s+$/g, '');
  const at = texts.indexOf(clean);
  return at >= 0 ? at : texts.push(clean) - 1;
}
function filesOf(folder) {
  const found = readdirSync(folder, { withFileTypes: true }).filter((f) => FILE.test(f.name)).sort((a, b) => (a.name < b.name ? -1 : 1));
  return found.flatMap((f) => (f.isDirectory() ? filesOf(`${folder}/${f.name}`) : [readFileSync(`${folder}/${f.name}`, 'utf8')]));
}
const mit = (who) => `MIT License

Copyright (c) ${who}

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`;
const extra = (name) => readFileSync(`${root}tools/licences/${name}.txt`, 'utf8');

/** Everything that Cargo links into the Windows program. Tools of the build itself are left out. */
function crates() {
  const all = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-gnu'], { cwd: root, maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] }));
  const packages = new Map(all.packages.map((p) => [p.id, p]));
  const nodes = new Map(all.resolve.nodes.map((n) => [n.id, n]));
  const own = new Set(all.workspace_members);
  const seen = new Set();
  const todo = [...own];
  while (todo.length) {
    const id = todo.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    todo.push(...nodes.get(id).deps.filter((d) => d.dep_kinds.some((k) => k.kind === null)).map((d) => d.pkg));
  }
  const direct = new Set([...own].flatMap((id) => nodes.get(id).deps.map((d) => d.pkg)));
  // Some leave their licence out of what they publish. Another package with the same text stands in for it.
  const standIn = (p) => {
    const words = p.license ?? '';
    const who = p.authors.map((a) => a.replace(/\s*<.*?>/, '')).join(', ') || `the authors of ${p.name}`;
    if (/\bMIT\b/.test(words)) return [mit(who)];
    const like = [...seen].map((id) => packages.get(id)).find((o) => o.id !== p.id && o.license === words && filesOf(dirname(o.manifest_path)).length);
    if (!like) throw new Error(`${p.name} ${p.version} (${words}) comes without its licence. Add it to tools/licences.`);
    return [`Copyright (c) ${who}\n`, ...filesOf(dirname(like.manifest_path))];
  };
  return [...seen].filter((id) => !own.has(id)).map((id) => packages.get(id)).map((p) => {
    const found = filesOf(dirname(p.manifest_path));
    return {
      name: p.name, version: p.version, licence: (p.license ?? 'see the text').replaceAll('/', ' OR ').replace(/ +/g, ' '), kind: direct.has(p.id) ? 'direct' : 'indirect',
      source: p.repository ?? `https://crates.io/crates/${p.name}/${p.version}`, texts: (found.length ? found : standIn(p)).map(add),
    };
  });
}

/** What Vite puts into the window: our dependencies with all of theirs, and Svelte. */
function modules() {
  const lock = JSON.parse(readFileSync(`${root}app/package-lock.json`, 'utf8')).packages;
  const wanted = Object.keys(lock).filter((path) => path && (!lock[path].dev || path === 'node_modules/svelte') && !path.includes('@types/') && existsSync(`${root}app/${path}`));
  const direct = lock[''].dependencies;
  return wanted.map((path) => {
    const folder = `${root}app/${path}`;
    const p = JSON.parse(readFileSync(`${folder}/package.json`, 'utf8'));
    const found = filesOf(folder);
    const licence = typeof p.license === 'string' ? p.license : 'see the text';
    if (!found.length && !/MIT/.test(licence)) throw new Error(`${p.name} comes without its licence.`);
    const source = (typeof p.repository === 'string' ? p.repository : p.repository?.url ?? `https://www.npmjs.com/package/${p.name}`).replace(/^git\+/, '').replace(/\.git$/, '');
    return { name: p.name, version: p.version, licence, kind: p.name in direct || p.name === 'svelte' ? 'direct' : 'indirect', source, texts: (found.length ? found : [mit(p.author?.name ?? `the authors of ${p.name}`)]).map(add) };
  });
}

const beside = () => [
  { name: 'clangd', version: '14.0.0', licence: 'Apache-2.0 WITH LLVM-exception', source: 'https://github.com/llvm/llvm-project/tree/llvmorg-14.0.0', texts: [extra('clangd')] },
  { name: 'WebView2 loader', version: '', licence: 'BSD-3-Clause', source: 'https://www.nuget.org/packages/Microsoft.Web.WebView2', texts: [extra('webview2')] },
  { name: 'Rust standard library', version: '', licence: 'MIT OR Apache-2.0', source: 'https://github.com/rust-lang/rust', texts: [mit('The Rust Project contributors')] },
  { name: 'MinGW-w64 runtime', version: '', licence: 'several, see the text', source: 'https://www.mingw-w64.org', texts: [extra('mingw-w64')] },
  { name: 'GCC runtime', version: '', licence: 'GPL-3.0-or-later WITH GCC-exception-3.1', source: 'https://gcc.gnu.org', texts: [extra('gcc-exception')] },
].map((p) => ({ ...p, kind: 'beside', texts: p.texts.map(add) }));

export function collect() {
  texts.length = 0;
  const order = ['beside', 'direct', 'indirect'];
  const parts = [...beside(), ...crates(), ...modules()].sort((a, b) => order.indexOf(a.kind) - order.indexOf(b.kind) || (a.name.toLowerCase() < b.name.toLowerCase() ? -1 : 1));
  writeFileSync(`${root}app/src/licences.json`, `${JSON.stringify({ parts, texts }, null, 1)}\n`);
  const line = '='.repeat(80);
  const plain = [
    'BenchIDE contains the work of others. This lists each part with its licence and the place of its source.',
    'BenchIDE itself is under GPL-3.0, in LICENSE.txt.\n',
    ...parts.map((p) => `${[p.name, p.version].filter(Boolean).join(' ')}\n    ${p.licence}\n    ${p.source}\n    Text ${p.texts.map((t) => t + 1).join(', ')}`),
    ...texts.map((t, i) => `\n${line}\nText ${i + 1}\n${line}\n\n${t}`),
  ].join('\n');
  mkdirSync(`${root}target/tools`, { recursive: true });
  const file = `${root}target/tools/LICENCES.txt`;
  // Notepad of older Windows versions needs both characters.
  writeFileSync(file, `${plain}\n`.replaceAll('\n', '\r\n'));
  return { file, parts, texts };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const { parts, texts: all } = collect();
  console.log(`${parts.length} parts, ${all.length} different texts`);
}
