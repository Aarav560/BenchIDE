// Answers an assistant that reaches the app through the Model Context Protocol. Rust passes its calls on.
// What changes the board or the computer is done only after a yes in this window.
import { app, type Question } from './app.svelte';
import { backend, problem, type Call } from './backend';
import { pinsOf } from './pins';

const MOST = 60_000;
const fine = new Set<string>();
/** The end matters most: the newest data and the last errors. */
const cut = (text: string) => (text.length > MOST ? `(shortened)\n${text.slice(-MOST)}` : text);
const show = (v: unknown) => JSON.stringify(v, null, 1);

async function allowed(what: string, question: Pick<Question, 'title' | 'detail'>): Promise<void> {
  if (fine.has(what)) return;
  const ALWAYS = 'Allow until I close the app';
  const choice = await app.ask({ ...question, text: 'An AI assistant on this computer asks for this.', choices: ['Allow once', ALWAYS, 'Refuse'] });
  if (choice === ALWAYS) fine.add(what);
  else if (choice !== 'Allow once') throw new Error('The user refused.');
}

const errors = () => (app.marks.length ? app.marks.map((m) => `${m.file}:${m.line}:${m.column}: ${m.error ? 'error' : 'warning'}: ${m.message}`).join('\n') : app.output || 'The last build had no errors.');

/** Libraries for the headers that the last build did not find. */
async function suggestions() {
  const { headers } = app.absent;
  if (!headers.length) return '';
  const found = await backend.findHeaders(headers, app.fqbn ?? '').catch(() => []);
  return found.map((f) => `\n${f.header}: ${f.libraries.length ? `${f.sure ? 'provided by' : 'libraries with a similar name:'} ${f.libraries.slice(0, 4).map((p) => p.id).join(', ')}` : 'no library in the list has it'}`).join('');
}

const tools: Record<string, (a: Record<string, unknown>) => unknown> = {
  read_project: () => {
    const { sketch, file, pinned } = app.space!;
    return show({ folder: sketch.folder, name: sketch.name, open_file: file, board: app.board?.name ?? null, fqbn: app.fqbn, port: app.board?.away ? null : (app.board?.port ?? null), pinned_versions: pinned ? app.lock : null, files: sketch.files });
  },
  list_boards: () => show(app.boards.map((b) => ({ ...b, in_use: b.port === app.space!.port }))),
  get_errors: errors,
  compile: async () => {
    if (app.phase) throw new Error('The app is busy with another build or upload. Try again shortly.');
    return (await app.run('verify')) ? app.status : `${app.status}\n${errors()}${await suggestions()}`;
  },
  upload: async () => {
    const board = app.board;
    if (!board || board.away) throw new Error('No board is connected.');
    await allowed('upload', { title: `Upload “${app.space!.sketch.name}” to ${board.name}?`, detail: board.port });
    if (app.phase) throw new Error('The app is busy with another build or upload. Try again shortly.');
    if (!(await app.run('upload'))) throw new Error(`${app.status}\n${errors()}`);
    return app.status;
  },
  read_serial: ({ lines }) => {
    if (!app.wire.connected) return 'Serial is not connected. The user can open it in the app.';
    return app.wire.stream.tail(Math.min(500, Math.max(1, Number(lines) || 100))) || 'Nothing has arrived yet.';
  },
  send_serial: async ({ text }) => {
    const sent = String(text).slice(0, 2000);
    const { port, connected } = app.wire;
    if (!connected) throw new Error('Serial is not connected.');
    await allowed('send', { title: `Send this to the board on ${port}?`, detail: JSON.stringify(sent) });
    await backend.send(port, sent);
    return 'Sent.';
  },
  get_pins: () => show(pinsOf(app.space!.sketch.files.map((f) => f.text).join('\n'), app.fqbn, app.map)),
  decode_crash: async () => {
    const { wire, space, fqbn } = app;
    const crash = wire.crash ?? (fqbn && (await backend.decodeCrash(space!.sketch.folder, fqbn, wire.port, wire.stream.tail(300))));
    return crash ? show(crash) : 'No crash in the serial data.';
  },
  search_libraries: async ({ words }) => show((await backend.libraries(String(words ?? ''), app.fqbn ?? '')).slice(0, 25).map(({ versions, size: _, ...p }) => ({ ...p, versions: versions.slice(0, 5) }))),
  install_library: async ({ name, version }) => {
    const id = String(name);
    const wanted = version ? String(version) : (await backend.libraries(id, app.fqbn ?? '')).find((p) => p.id === id)?.versions[0];
    if (!wanted) throw new Error(`There is no library with the exact name ${id}.`);
    const needs = await backend.dependencies(id, wanted);
    await allowed('install', { title: `Install the library ${id} ${wanted}?`, detail: needs.filter((d) => d.name !== id).map((d) => `Also ${d.name} ${d.needed}`).join('\n') || undefined });
    if (!(await app.task('Installing', (on) => backend.change({ do: 'addLibrary', id, version: wanted }, on)))) throw new Error(app.status);
    app.installed++;
    app.say(`${id} ${wanted} is installed.`);
    return app.status;
  },
  create_panel: async ({ id, name, code }) => {
    const folder = await backend.writePanel(String(id), String(name), String(code));
    await app.refreshPanels();
    app.say(`The assistant created the module “${String(name).slice(0, 60)}”.`, { label: 'Open it', run: () => app.show(`ext:${id}`) });
    return `Created in ${folder}. The user can open it in the app. Edit panel.js there; an open panel reloads by itself.`;
  },
};

export async function answer({ id, tool, arguments: given }: Call) {
  try {
    const text = await tools[tool]!(given ?? {});
    await backend.answerAssistant(id, true, cut(String(text)));
  } catch (e) {
    const p = problem(e);
    await backend.answerAssistant(id, false, cut([p.message, p.fix, p.output].filter(Boolean).join('\n'))).catch(() => {});
  }
}
/** Switching the assistant off also takes back what was allowed for the session. */
export const forget = () => fine.clear();
