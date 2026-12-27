<script lang="ts">
  import { onMount } from 'svelte';
  import * as monaco from 'monaco-editor/editor/editor.api.js';
  import 'monaco-editor/features/register.all.js';
  import 'monaco-editor/languages/definitions/cpp/register.js';
  import EditorWorker from 'monaco-editor/editor/editor.worker.js?worker';
  import { untrack } from 'svelte';
  import { app, type Space } from '../lib/app.svelte';
  import { backend } from '../lib/backend';
  import type { Rgb } from '../lib/dither';
  import { language } from '../lib/language';
  import { dark, look } from '../lib/look';
  import Icon from './Icon.svelte';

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
      model.onDidChangeContent(() => {
        const owner = app.spaces.find((o) => o.sketch.folder === s.sketch.folder);
        if (owner) app.edited(owner, name, kept.getValue());
      });
      models.set(key(s, name), model);
      language.add(model);
    }
    return model;
  }

  function theme(tint: Rgb) {
    const hex = (c: Rgb, alpha = 1) => `#${[...c, Math.round(alpha * 255)].map((v) => v.toString(16).padStart(2, '0')).join('')}`;
    const ink = (alpha: number) => hex(look.ink, alpha);
    const [soft, dim, card, pop, code] = [look.soft, look.dim, look.card, look.pop, look.code].map((c) => hex(c).slice(0, 7)) as [string, string, string, string, string];
    const main = hex(tint).slice(0, 7);
    monaco.editor.defineTheme('bench', {
      base: dark ? 'vs-dark' : 'vs', inherit: true,
      rules: [
        { token: '', foreground: code }, { token: 'keyword', foreground: hex(look.ink).slice(0, 7), fontStyle: 'bold' },
        { token: 'string', foreground: main }, { token: 'number', foreground: main },
        { token: 'comment', foreground: dim }, { token: 'delimiter', foreground: soft },
      ],
      colors: {
        'editor.background': card, 'editor.foreground': code, 'editorLineNumber.foreground': ink(0.36), 'editorLineNumber.activeForeground': soft,
        'editorCursor.foreground': main, 'editor.selectionBackground': ink(0.18), 'editor.inactiveSelectionBackground': ink(0.09), 'editor.lineHighlightBackground': ink(0.03),
        'editorWidget.background': pop, 'editorWidget.border': ink(0.1), 'editorSuggestWidget.background': pop, 'editorSuggestWidget.selectedBackground': ink(0.1),
        'editorSuggestWidget.highlightForeground': main, 'editorSuggestWidget.focusHighlightForeground': main, 'editorSuggestWidget.selectedForeground': ink(1),
        'editorHoverWidget.background': pop, 'input.background': card, focusBorder: main, 'editorError.foreground': '#ff6f61', 'editorWarning.foreground': '#e0b05a',
        'editorIndentGuide.background1': ink(0.06), 'editorIndentGuide.activeBackground1': ink(0.16), 'scrollbarSlider.background': ink(0.11), 'scrollbarSlider.hoverBackground': ink(0.19),
        'editorBracketHighlight.foreground1': soft, 'editorBracketHighlight.foreground2': soft, 'editorBracketHighlight.foreground3': soft,
      },
    });
  }

  onMount(() => {
    theme(app.tint);
    const e = monaco.editor.create(box, {
      model: null, theme: 'bench', automaticLayout: true, ariaLabel: 'Sketch',
      fontFamily: '"Geist Mono Variable", Consolas, monospace', fontSize: app.prefs.font, lineHeight: 1.56, fontLigatures: false,
      padding: { top: 16, bottom: 40 }, minimap: { enabled: false }, lineNumbersMinChars: 3, lineDecorationsWidth: 14, glyphMargin: false, folding: false,
      overviewRulerLanes: 0, hideCursorInOverviewRuler: true, overviewRulerBorder: false, scrollBeyondLastLine: false, renderLineHighlightOnlyWhenFocus: true,
      scrollbar: { verticalScrollbarSize: 10, horizontalScrollbarSize: 10, useShadows: false }, bracketPairColorization: { enabled: false },
      stickyScroll: { enabled: false }, fixedOverflowWidgets: true, matchBrackets: 'near', unicodeHighlight: { ambiguousCharacters: true },
    });
    const { KeyMod: Mod, KeyCode: Key } = monaco;
    e.addCommand(Mod.CtrlCmd | Key.Enter, () => void app.run());
    e.addCommand(Mod.CtrlCmd | Key.KeyK, () => (app.bar = 'commands'));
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
    // Widths measured before the font has loaded would put the cursor in the wrong place.
    void document.fonts.load('13.5px "Geist Mono Variable"').then(() => monaco.editor.remeasureFonts());
    return () => {
      e.dispose();
      for (const m of models.values()) m.dispose();
    };
  });

  $effect(() => editor?.updateOptions({ fontSize: app.prefs.font }));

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
    void app.prefs.theme;
    theme(app.tint);
    if (editor) monaco.editor.setTheme('bench');
  });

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
    if (!errors.length) return;
    const bands = e.createDecorationsCollection(errors.map((m) => ({ range: new monaco.Range(m.line, 1, m.line, 1), options: { isWholeLine: true, className: 'errband' } })));
    const pills = errors.map((m, i): monaco.editor.IContentWidget => {
      const node = document.createElement('div');
      node.className = 'errpill';
      const text = document.createElement('span'); // compiler text is data, so never markup
      text.textContent = m.message;
      node.append(text);
      return {
        getId: () => `error-${i}`, getDomNode: () => node, suppressMouseDown: true,
        getPosition: () => ({ position: { lineNumber: m.line, column: model.getLineMaxColumn(m.line) }, preference: [monaco.editor.ContentWidgetPositionPreference.EXACT] }),
      };
    });
    for (const p of pills) e.addContentWidget(p);
    e.revealLineInCenterIfOutsideViewport(errors[0]!.line, app.prefs.reduced ? 1 : 0);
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
  #ed :global(.errband) { background: #ff6f6120; }
  #ed :global(.errpill) { padding-left: 22px; pointer-events: none; }
  #ed :global(.errpill span) { display: block; height: 21px; padding: 0 9px; border-radius: 7px; background: var(--err); color: var(--errink); font: 500 13px/21px var(--ui); white-space: nowrap; animation: slide .38s cubic-bezier(.2, 1.25, .4, 1); }
  @keyframes -global-slide { from { opacity: 0; transform: translateX(70px); } }
  #ed :global(.monaco-editor) { outline: none; --vscode-editorStickyScroll-shadow: transparent; }
</style>
