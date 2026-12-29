<script lang="ts">
  import { onMount } from 'svelte';
  import * as monaco from 'monaco-editor/editor/editor.api.js';
  import 'monaco-editor/features/register.all.js';
  import EditorWorker from 'monaco-editor/editor/editor.worker.js?worker';
  import { untrack } from 'svelte';
  import { app, type Space } from '../lib/app.svelte';
  import { backend } from '../lib/backend';
  import type { Rgb } from '../lib/dither';
  import { language } from '../lib/language';
  import { cpp } from '../lib/cpp';
  import { dark, look, syntax, THEMES } from '../lib/look';
  import Icon from './Icon.svelte';

  cpp();
  self.MonacoEnvironment = { getWorker: () => new EditorWorker() };

  let box: HTMLElement;
  let editor = $state.raw<monaco.editor.IStandaloneCodeEditor>();
  const models = new Map<string, monaco.editor.ITextModel>();
  const views = new Map<string, monaco.editor.ICodeEditorViewState | null>();
  const key = (s: Space, name: string) => `${s.sketch.folder}/${name}`;

  function modelOf(s: Space, name: string): monaco.editor.ITextModel {
    let model = models.get(key(s, name));
    if (!model) {
      const text = s.sketch.files.find((f) => f.name === name)?.text ?? '';
      model = monaco.editor.createModel(text, /\.(md|txt|ya?ml)$/.test(name) ? 'plaintext' : 'cpp', monaco.Uri.file(key(s, name)));
      model.updateOptions({ tabSize: 2, insertSpaces: true });
      const kept = model;
      model.onDidChangeContent((e) => {
        const owner = app.spaces.find((o) => o.sketch.folder === s.sketch.folder);
        if (owner) app.edited(owner, name, kept.getValue(), e.changes.map((c) => ({ from: c.range.startLineNumber, to: c.range.endLineNumber, lines: c.text.split('\n').length - 1 })));
      });
      models.set(key(s, name), model);
      language.add(model);
    }
    return model;
  }

  function theme(tint: Rgb, thick: boolean, pairs: boolean) {
    const hex = (c: Rgb, alpha = 1) => `#${[...c, Math.round(alpha * 255)].map((v) => v.toString(16).padStart(2, '0')).join('')}`;
    const ink = (alpha: number) => hex(look.ink, alpha);
    const [soft, card, pop, code] = [look.soft, look.card, look.pop, look.code].map((c) => hex(c).slice(0, 7)) as [string, string, string, string];
    const main = hex(tint).slice(0, 7);
    const words = Object.fromEntries(Object.entries(syntax(tint)).map(([k, c]) => [k, hex(c).slice(0, 7)])) as Record<keyof ReturnType<typeof syntax>, string>;
    const bold = thick ? 'bold' : '';
    const [error, warn] = [hex(look.error), hex(look.warn)];
    monaco.editor.defineTheme('bench', {
      base: dark ? 'vs-dark' : 'vs', inherit: true,
      rules: [
        { token: '', foreground: code }, { token: 'keyword', foreground: words.keyword, fontStyle: bold }, { token: 'keyword.type', foreground: words.type, fontStyle: bold },
        { token: 'function', foreground: words.call }, { token: 'constant', foreground: words.constant }, { token: 'string', foreground: words.string }, { token: 'number', foreground: words.number },
        { token: 'comment', foreground: words.comment }, { token: 'delimiter', foreground: soft },
      ],
      colors: {
        'editor.background': card, 'editor.foreground': code, 'editorLineNumber.foreground': ink(0.36), 'editorLineNumber.activeForeground': soft,
        'editorCursor.foreground': main, 'editor.selectionBackground': ink(0.18), 'editor.inactiveSelectionBackground': ink(0.09), 'editor.lineHighlightBackground': ink(0.03),
        'editorWidget.background': pop, 'editorWidget.border': ink(0.1), 'editorSuggestWidget.background': pop, 'editorSuggestWidget.selectedBackground': ink(0.1),
        'editorSuggestWidget.highlightForeground': main, 'editorSuggestWidget.focusHighlightForeground': main, 'editorSuggestWidget.selectedForeground': ink(1),
        'editorHoverWidget.background': pop, 'input.background': card, focusBorder: main, 'editorError.foreground': error, 'editorWarning.foreground': warn, 'minimap.errorHighlight': error, 'minimap.warningHighlight': warn, 'editorOverviewRuler.errorForeground': error, 'editorOverviewRuler.warningForeground': warn,
        'editorIndentGuide.background1': ink(0.06), 'editorIndentGuide.activeBackground1': ink(0.16), 'scrollbarSlider.background': ink(0.11), 'scrollbarSlider.hoverBackground': ink(0.19),
        ...Object.fromEntries((pairs ? (dark ? THEMES.black : THEMES.light).tints.slice(1, 4).map((c) => hex(c)) : [soft, soft, soft]).map((c, i) => [`editorBracketHighlight.foreground${i + 1}`, c])),
      },
    });
  }

  onMount(() => {
    theme(app.tint, app.prefs.bold, app.prefs.brackets);
    const e = monaco.editor.create(box, {
      model: null, theme: 'bench', automaticLayout: true, ariaLabel: 'Sketch',
      fontFamily: look.mono, fontSize: app.prefs.font,
      padding: { top: 16, bottom: 40 }, lineNumbersMinChars: 3, lineDecorationsWidth: 14, glyphMargin: false,
      overviewRulerLanes: 2, hideCursorInOverviewRuler: true, overviewRulerBorder: false, scrollBeyondLastLine: false, renderLineHighlightOnlyWhenFocus: true,
      scrollbar: { verticalScrollbarSize: 10, horizontalScrollbarSize: 10, useShadows: false },
      stickyScroll: { enabled: false }, fixedOverflowWidgets: true, matchBrackets: 'near', unicodeHighlight: { ambiguousCharacters: true },
    });
    const { KeyMod: Mod, KeyCode: Key } = monaco;
    e.addCommand(Mod.CtrlCmd | Key.Enter, () => void app.run());
    e.addCommand(Mod.CtrlCmd | Key.KeyK, () => (app.bar = 'commands'));
    const size = (by: number) => app.setPreferences({ font: by ? Math.min(30, Math.max(9, app.prefs.font + by)) : 13.5 });
    for (const k of [Key.Equal, Key.NumpadAdd]) e.addCommand(Mod.CtrlCmd | k, () => size(1));
    for (const k of [Key.Minus, Key.NumpadSubtract]) e.addCommand(Mod.CtrlCmd | k, () => size(-1));
    e.addCommand(Mod.CtrlCmd | Key.Digit0, () => size(0));
    app.format = () => { e.focus(); return e.getAction('editor.action.formatDocument')?.run(); };
    e.addCommand(Mod.CtrlCmd | Key.KeyT, () => void app.format());
    editor = e;
    app.reload = (s, name, text) => {
      const model = models.get(key(s, name));
      // An edit rather than a new text, so that undo still works.
      if (model && model.getValue() !== text) model.pushEditOperations([], [{ range: model.getFullModelRange(), text }], () => null);
    };
    app.jump = (lineNumber, column) => {
      requestAnimationFrame(() => {
        e.setPosition({ lineNumber, column });
        e.revealLineInCenter(lineNumber);
        e.focus();
      });
    };
    language.read = (path) => backend.readSource(path).catch(() => null);
    language.register();
    monaco.editor.registerEditorOpener({
      openCodeEditor(_from, uri, at) {
        const { lineNumber, column } = !at ? { lineNumber: 1, column: 1 } : 'startLineNumber' in at ? { lineNumber: at.startLineNumber, column: at.startColumn } : at;
        void app.goto(uri.fsPath, lineNumber, column);
        return true;
      },
    });
    return () => {
      e.dispose();
      for (const m of models.values()) m.dispose();
    };
  });

  $effect(() => {
    void app.worn;
    const p = app.prefs;
    editor?.updateOptions({
      fontFamily: look.mono, fontSize: p.font, lineHeight: p.spacing, fontLigatures: p.ligatures, wordWrap: p.wrap ? 'on' : 'off', lineNumbers: p.numbers ? 'on' : 'off',
      minimap: { enabled: p.minimap, renderCharacters: false }, folding: p.folding, bracketPairColorization: { enabled: p.brackets },
    });
    // Widths measured before the font has loaded would put the cursor in the wrong place.
    const font = look.mono;
    void document.fonts.load(`${p.font}px ${font}`).then(() => { if (font === look.mono) monaco.editor.remeasureFonts(); });
  });

  // Suggestions need the board's own headers, so they start anew with every board and sketch.
  const folder = $derived(app.space?.sketch.folder);
  $effect(() => {
    void app.installed;
    const [at, fqbn] = [folder, app.fqbn];
    if (!editor || !at) return;
    const wait = setTimeout(() => untrack(() => {
      const s = app.space!;
      void language.start(fqbn, at, s.sketch.files.map((f) => modelOf(s, f.name)));
    }), 400);
    return () => clearTimeout(wait);
  });

  let current: string | null = null;
  $effect(() => {
    const s = app.space;
    if (!editor || !s || app.outside) return;
    const next = key(s, s.file);
    if (next === current) return;
    if (current) views.set(current, editor.saveViewState());
    current = next;
    editor.setModel(modelOf(s, s.file));
    const view = views.get(next);
    if (view) editor.restoreViewState(view);
  });

  // A file of a library or a board: shown, but not to be changed here.
  $effect(() => {
    const o = app.outside;
    if (!editor || !o) return;
    const uri = monaco.Uri.file(o.path);
    current = null;
    editor.setModel(monaco.editor.getModel(uri) ?? monaco.editor.createModel(o.text, 'cpp', uri));
    editor.updateOptions({ readOnly: true });
    app.jump(o.line, 1);
    return () => editor!.updateOptions({ readOnly: false });
  });

  $effect(() => {
    void app.worn;
    theme(app.tint, app.prefs.bold, app.prefs.brackets);
    if (editor) monaco.editor.setTheme('bench');
  });

  let found = 0;
  // Errors slide in at the line they belong to.
  $effect(() => {
    const s = app.space;
    const e = editor;
    if (!e || !s || app.outside) return;
    const model = modelOf(s, s.file);
    const here = app.marks.filter((m) => m.file === s.file && m.line <= model.getLineCount());
    monaco.editor.setModelMarkers(model, 'compiler', here.map((m) => {
      const word = model.getWordAtPosition({ lineNumber: m.line, column: m.column });
      return {
        severity: m.error ? monaco.MarkerSeverity.Error : monaco.MarkerSeverity.Warning, message: m.message,
        startLineNumber: m.line, startColumn: m.column, endLineNumber: m.line, endColumn: word?.endColumn ?? m.column + 1,
      };
    }));
    const errors = here.filter((m, i) => m.error && here.findIndex((o) => o.error && o.line === m.line) === i).slice(0, 8);
    const worst = new Map<number, boolean>();
    for (const m of here) worst.set(m.line, m.error || !!worst.get(m.line));
    const bands = e.createDecorationsCollection([...worst].map(([line, error]) => ({
      range: new monaco.Range(line, 1, line, 1),
      options: {
        isWholeLine: true, className: error ? 'errband' : 'warnband', marginClassName: error ? 'errband edge' : 'warnband', lineNumberClassName: error ? 'errline' : 'warnline',
      },
    })));
    const pills = errors.map((m, i): monaco.editor.IContentWidget => {
      const node = document.createElement('div');
      node.className = 'errpill';
      const text = document.createElement('span'); // compiler text is data, so never markup
      text.textContent = m.message;
      node.append(text);
      if (m.header) {
        const find = document.createElement('button');
        find.textContent = 'Find the library';
        find.onclick = () => (app.page = 'missing');
        node.append(find);
      }
      return {
        getId: () => `error-${i}`, getDomNode: () => node, suppressMouseDown: true,
        getPosition: () => ({ position: { lineNumber: m.line, column: model.getLineMaxColumn(m.line) }, preference: [monaco.editor.ContentWidgetPositionPreference.EXACT] }),
      };
    });
    for (const p of pills) e.addContentWidget(p);
    // Only news moves the view: typing elsewhere must not.
    const first = errors[0];
    if (first && untrack(() => app.found) !== found) {
      found = untrack(() => app.found);
      e.revealLineInCenterIfOutsideViewport(first.line, untrack(() => app.prefs.reduced) ? 1 : 0);
    }
    return () => {
      bands.clear();
      for (const p of pills) e.removeContentWidget(p);
    };
  });
</script>

<div id="ed" class={{ outside: app.outside }} bind:this={box}></div>
{#if app.outside}
  <div id="away"><button class="key" onclick={() => (app.outside = null)}><Icon name="back" />Back to the sketch</button><span title={app.outside.path}>{app.outside.path.split(/[\\/]/).pop()}, read only</span></div>
{/if}

<style>
  #ed { height: 100%; user-select: text; }
  #ed.outside { height: calc(100% - 46px); margin-top: 46px; }
  #away { position: absolute; inset: 0 0 auto; height: 46px; padding: 0 8px; display: flex; align-items: center; gap: 12px; color: var(--soft); border-bottom: 1px solid var(--line); }
  #away button { display: flex; align-items: center; gap: 8px; color: var(--ink); }
  #ed :global(.errband) { background: color-mix(in srgb, var(--err) 26%, transparent); }
  #ed :global(.errband.edge) { box-shadow: inset 3px 0 var(--err); }
  #ed :global(.errline) { color: var(--err) !important; font-weight: 600; }
  #ed :global(.warnband) { background: color-mix(in srgb, var(--warn) 11%, transparent); } #ed :global(.warnline) { color: var(--warn) !important; }
  #ed :global(.errpill) { padding-left: 22px; white-space: nowrap; pointer-events: none; }
  #ed :global(.errpill button) { margin-left: 6px; pointer-events: auto; height: 21px; padding: 0 9px; border: 0; border-radius: 7px; background: var(--lift); color: var(--ink); font: 500 13px/21px var(--ui); white-space: nowrap; cursor: pointer; } #ed :global(.errpill button:hover) { background: var(--line); }
  #ed :global(.errpill span) { display: inline-block; vertical-align: top; height: 21px; padding: 0 9px; border-radius: 7px; background: var(--err); color: var(--errink); font: 500 13px/21px var(--ui); white-space: nowrap; animation: slide .38s cubic-bezier(.2, 1.25, .4, 1); }
  @keyframes -global-slide { from { opacity: 0; transform: translateX(70px); } }
  #ed :global(.monaco-editor) { outline: none; --vscode-editorStickyScroll-shadow: transparent; }
</style>
