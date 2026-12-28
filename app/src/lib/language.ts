// Talks to clangd, which the Rust side runs and tells about sketches, and gives Monaco what it answers:
// completion, hover, signatures, definitions and formatting.
import * as monaco from 'monaco-editor/editor/editor.api.js';
import { backend } from './backend';

interface Position { line: number; character: number }
interface Range { start: Position; end: Position }
interface TextEdit { range: Range; newText: string }
interface Location { uri: string; range: Range; targetUri?: string; targetSelectionRange?: Range }
type Docs = string | { value: string } | undefined;
interface Item {
  label: string; kind?: number; detail?: string; documentation?: Docs; insertText?: string; insertTextFormat?: number;
  filterText?: string; sortText?: string; textEdit?: TextEdit & { insert?: Range }; additionalTextEdits?: TextEdit[];
}
interface Signatures {
  signatures: { label: string; documentation?: Docs; parameters?: { label: string | [number, number]; documentation?: Docs }[] }[];
  activeSignature?: number; activeParameter?: number;
}
type Model = monaco.editor.ITextModel;

const { languages } = monaco;
const K = languages.CompletionItemKind;
/** The protocol's kinds, 1 to 25. */
const KINDS = [
  K.Text, K.Method, K.Function, K.Constructor, K.Field, K.Variable, K.Class, K.Interface, K.Module, K.Property, K.Unit, K.Value, K.Enum,
  K.Keyword, K.Snippet, K.Color, K.File, K.Reference, K.Folder, K.EnumMember, K.Constant, K.Struct, K.Event, K.Operator, K.TypeParameter,
];
const area = (r: Range): monaco.IRange => ({
  startLineNumber: r.start.line + 1, startColumn: r.start.character + 1, endLineNumber: r.end.line + 1, endColumn: r.end.character + 1,
});
const place = (p: monaco.IPosition): Position => ({ line: p.lineNumber - 1, character: p.column - 1 });
const edits = (list: TextEdit[] | undefined) => list?.map((e) => ({ range: area(e.range), text: e.newText }));
const text = (d: Docs) => (d === undefined ? undefined : { value: typeof d === 'string' ? d : d.value });

class Language {
  /** Reads a file outside the sketch, so that its definitions can be shown. */
  read: (path: string) => Promise<string | null> = async () => null;
  private ready = false;
  private folder = '';
  private wanted = '';
  private next = 0;
  private waiting = new Map<number, (result: unknown) => void>();
  private open = new Map<Model, { version: number; stop: monaco.IDisposable }>();

  /** Starts the server for a board and a sketch, in place of the one before. */
  async start(fqbn: string | null, folder: string, models: Model[]) {
    const wanted = `${fqbn}|${folder}`;
    if (wanted === this.wanted) return;
    this.wanted = wanted;
    this.stop();
    this.folder = folder;
    if (!fqbn) return;
    try {
      if (!(await backend.startLanguage(fqbn, folder, (m) => this.wanted === wanted && this.hear(m))) || this.wanted !== wanted) return;
      const capabilities = { textDocument: { completion: { completionItem: { snippetSupport: true, documentationFormat: ['markdown', 'plaintext'] } }, hover: { contentFormat: ['markdown'] } } };
      await this.ask('initialize', { processId: null, rootUri: monaco.Uri.file(folder).toString(), capabilities }, true);
      if (this.wanted !== wanted) return;
      this.tell('initialized', {});
      this.ready = true;
      for (const m of models) this.add(m);
    } catch {
      // Without a compiler there are no suggestions. Run says what is missing.
      this.stop();
    }
  }

  private stop() {
    this.ready = false;
    for (const { stop } of this.open.values()) stop.dispose();
    this.open.clear();
    for (const done of this.waiting.values()) done(null);
    this.waiting.clear();
  }

  private mine(model: Model) {
    return this.ready && model.getLanguageId() === 'cpp' && model.uri.toString().startsWith(`${monaco.Uri.file(this.folder)}/`);
  }

  add(model: Model) {
    if (!this.mine(model) || this.open.has(model)) return;
    const uri = model.uri.toString();
    const entry = { version: 1, stop: model.onDidChangeContent((e) => {
      const contentChanges = e.changes.map((c) => ({
        range: { start: { line: c.range.startLineNumber - 1, character: c.range.startColumn - 1 }, end: { line: c.range.endLineNumber - 1, character: c.range.endColumn - 1 } },
        text: c.text,
      }));
      this.tell('textDocument/didChange', { textDocument: { uri, version: ++entry.version }, contentChanges });
    }) };
    this.open.set(model, entry);
    this.tell('textDocument/didOpen', { textDocument: { uri, languageId: 'cpp', version: 1, text: model.getValue() } });
  }

  private write(message: object) {
    return backend.tellLanguage(JSON.stringify({ jsonrpc: '2.0', ...message })).catch(() => { this.ready = false; });
  }
  private tell(method: string, params: object) {
    void this.write({ method, params });
  }
  private ask(method: string, params: object, now = false, token?: monaco.CancellationToken): Promise<unknown> {
    if (!this.ready && !now) return Promise.resolve(null);
    const id = ++this.next;
    return new Promise((done) => {
      const finish = (result: unknown) => { this.waiting.delete(id); done(result); };
      this.waiting.set(id, finish);
      token?.onCancellationRequested(() => { if (this.waiting.has(id)) { this.tell('$/cancelRequest', { id }); finish(null); } });
      void this.write({ id, method, params });
    });
  }

  private hear(raw: string) {
    const m = JSON.parse(raw) as { id?: number; method?: string; result?: unknown };
    if (m.method && m.id !== undefined) void this.write({ id: m.id, result: null });
    else if (m.id !== undefined) this.waiting.get(m.id)?.(m.result ?? null);
  }

  private at(model: Model, position: monaco.IPosition) {
    return { textDocument: { uri: model.uri.toString() }, position: place(position) };
  }

  register() {
    languages.registerCompletionItemProvider('cpp', {
      triggerCharacters: ['.', '>', ':'],
      provideCompletionItems: async (model, position, context, token) => {
        if (!this.mine(model)) return null;
        const word = model.getWordUntilPosition(position);
        const here = new monaco.Range(position.lineNumber, word.startColumn, position.lineNumber, position.column);
        const answer = await this.ask('textDocument/completion', { ...this.at(model, position), context: { triggerKind: context.triggerKind + 1, triggerCharacter: context.triggerCharacter } }, false, token) as Item[] | { items: Item[]; isIncomplete?: boolean } | null;
        const items = Array.isArray(answer) ? answer : (answer?.items ?? []);
        return {
          incomplete: !Array.isArray(answer) && !!answer?.isIncomplete,
          suggestions: items.map((i) => ({
            label: i.label.replace(/^[\s•]+/, ''), kind: KINDS[(i.kind ?? 1) - 1] ?? K.Text, detail: i.detail, documentation: text(i.documentation),
            insertText: i.textEdit?.newText ?? i.insertText ?? i.label.trim(),
            command: /\(/.test(i.textEdit?.newText ?? i.insertText ?? '') ? { id: 'editor.action.triggerParameterHints', title: '' } : undefined,
            insertTextRules: i.insertTextFormat === 2 ? languages.CompletionItemInsertTextRule.InsertAsSnippet : undefined,
            range: i.textEdit ? area(i.textEdit.insert ?? i.textEdit.range) : here,
            filterText: i.filterText, sortText: i.sortText, additionalTextEdits: edits(i.additionalTextEdits),
          })),
        };
      },
    });
    languages.registerHoverProvider('cpp', {
      provideHover: async (model, position, token) => {
        if (!this.mine(model)) return null;
        const h = await this.ask('textDocument/hover', this.at(model, position), false, token) as { contents: Docs | Docs[]; range?: Range } | null;
        if (!h) return null;
        return { contents: [h.contents].flat().map((c) => text(c)!), range: h.range && area(h.range) };
      },
    });
    languages.registerSignatureHelpProvider('cpp', {
      signatureHelpTriggerCharacters: ['(', ','],
      provideSignatureHelp: async (model, position, token) => {
        if (!this.mine(model)) return null;
        const s = await this.ask('textDocument/signatureHelp', this.at(model, position), false, token) as Signatures | null;
        if (!s?.signatures.length) return null;
        const signatures = s.signatures.map((o) => ({ label: o.label, documentation: text(o.documentation), parameters: (o.parameters ?? []).map((p) => ({ label: p.label, documentation: text(p.documentation) })) }));
        return { value: { signatures, activeSignature: s.activeSignature ?? 0, activeParameter: s.activeParameter ?? 0 }, dispose() {} };
      },
    });
    languages.registerDefinitionProvider('cpp', {
      provideDefinition: async (model, position, token) => {
        if (!this.mine(model)) return null;
        const answer = await this.ask('textDocument/definition', this.at(model, position), false, token) as Location | Location[] | null;
        const found = [answer ?? []].flat().map((l) => ({ uri: monaco.Uri.parse(l.targetUri ?? l.uri), range: area(l.targetSelectionRange ?? l.range) }));
        // Monaco shows a definition only when it knows the file.
        for (const { uri } of found) {
          if (monaco.editor.getModel(uri)) continue;
          const source = await this.read(uri.fsPath);
          if (source !== null && !monaco.editor.getModel(uri)) monaco.editor.createModel(source, 'cpp', uri);
        }
        return found.filter(({ uri }) => monaco.editor.getModel(uri));
      },
    });
    languages.registerDocumentFormattingEditProvider('cpp', {
      provideDocumentFormattingEdits: async (model, options, token) => {
        if (!this.mine(model)) return null;
        const list = await this.ask('textDocument/formatting', { textDocument: { uri: model.uri.toString() }, options }, false, token) as TextEdit[] | null;
        return edits(list ?? []);
      },
    });
  }
}

export const language = new Language();
