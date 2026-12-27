<script lang="ts">
  import { onMount } from 'svelte';
  import * as monaco from 'monaco-editor/editor/editor.api.js';
  import 'monaco-editor/features/register.all.js';
  import 'monaco-editor/languages/definitions/cpp/register.js';
  import EditorWorker from 'monaco-editor/editor/editor.worker.js?worker';
  import { app, type Space } from '../lib/app.svelte';
  import type { Rgb } from '../lib/dither';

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
      model = monaco.editor.createModel(text, /\.(md|txt)$/.test(name) ? 'plaintext' : 'cpp');
      model.updateOptions({ tabSize: 2, insertSpaces: true });
      const kept = model;
      model.onDidChangeContent(() => {
        const owner = app.spaces.find((o) => o.sketch.folder === s.sketch.folder);
        if (owner) app.edited(owner, name, kept.getValue());
      });
      models.set(key(s, name), model);
    }
    return model;
  }

  function theme(tint: Rgb) {
    const hex = tint.map((c) => c.toString(16).padStart(2, '0')).join('');
    monaco.editor.defineTheme('bench', {
      base: 'vs-dark', inherit: true,
      rules: [
        { token: '', foreground: 'd5d5d9' }, { token: 'keyword', foreground: 'ffffff', fontStyle: 'bold' },
        { token: 'string', foreground: hex }, { token: 'number', foreground: hex },
        { token: 'comment', foreground: '808087' }, { token: 'delimiter', foreground: 'a0a0a6' },
      ],
      colors: {
        'editor.background': '#0d0d0e', 'editor.foreground': '#d5d5d9', 'editorLineNumber.foreground': '#66666d', 'editorLineNumber.activeForeground': '#a0a0a6',
        'editorCursor.foreground': `#${hex}`, 'editor.selectionBackground': '#ffffff2e', 'editor.inactiveSelectionBackground': '#ffffff18', 'editor.lineHighlightBackground': '#ffffff08',
        'editorWidget.background': '#1b1b1d', 'editorWidget.border': '#ffffff1a', 'editorSuggestWidget.background': '#1b1b1d', 'editorSuggestWidget.selectedBackground': '#ffffff1a',
        'editorHoverWidget.background': '#1b1b1d', 'input.background': '#0d0d0e', focusBorder: `#${hex}`, 'editorError.foreground': '#ff6f61', 'editorWarning.foreground': '#e0b05a',
        'editorIndentGuide.background1': '#ffffff10', 'editorIndentGuide.activeBackground1': '#ffffff28', 'scrollbarSlider.background': '#ffffff1c', 'scrollbarSlider.hoverBackground': '#ffffff30',
        'editorBracketHighlight.foreground1': '#a0a0a6', 'editorBracketHighlight.foreground2': '#a0a0a6', 'editorBracketHighlight.foreground3': '#a0a0a6',
      },
    });
  }

  onMount(() => {
    theme(app.tint);
    const e = monaco.editor.create(box, {
      model: null, theme: 'bench', automaticLayout: true, ariaLabel: 'Sketch',
      fontFamily: '"Geist Mono Variable", Consolas, monospace', fontSize: 13.5, lineHeight: 21, fontLigatures: false,
      padding: { top: 16, bottom: 40 }, minimap: { enabled: false }, lineNumbersMinChars: 3, lineDecorationsWidth: 14, glyphMargin: false, folding: false,
      overviewRulerLanes: 0, hideCursorInOverviewRuler: true, overviewRulerBorder: false, scrollBeyondLastLine: false, renderLineHighlightOnlyWhenFocus: true,
      scrollbar: { verticalScrollbarSize: 10, horizontalScrollbarSize: 10, useShadows: false }, bracketPairColorization: { enabled: false },
      stickyScroll: { enabled: false }, fixedOverflowWidgets: true, matchBrackets: 'near', unicodeHighlight: { ambiguousCharacters: true },
    });
    e.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () => void app.run());
    e.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyK, () => (app.bar = 'commands'));
    editor = e;
    app.reload = (s, name, text) => {
      const model = models.get(key(s, name));
      // An edit rather than a new text, so that undo still works.
      if (model && model.getValue() !== text) model.pushEditOperations([], [{ range: model.getFullModelRange(), text }], () => null);
    };
    // Widths measured before the font has loaded would put the cursor in the wrong place.
    void document.fonts.load('13.5px "Geist Mono Variable"').then(() => monaco.editor.remeasureFonts());
    return () => {
      e.dispose();
      for (const m of models.values()) m.dispose();
    };
  });

  let current: string | null = null;
  $effect(() => {
    const s = app.space;
    if (!editor || !s) return;
    const next = key(s, s.file);
    if (next === current) return;
    if (current) views.set(current, editor.saveViewState());
    current = next;
    editor.setModel(modelOf(s, s.file));
    const view = views.get(next);
    if (view) editor.restoreViewState(view);
  });

  $effect(() => {
    theme(app.tint);
    if (editor) monaco.editor.setTheme('bench');
  });

  // Errors slide in at the line they belong to.
  $effect(() => {
    const s = app.space;
    const e = editor;
    if (!e || !s) return;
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
    e.revealLineInCenterIfOutsideViewport(errors[0]!.line, app.reduced ? 1 : 0);
    return () => {
      bands.clear();
      for (const p of pills) e.removeContentWidget(p);
    };
  });
</script>

<div id="ed" bind:this={box}></div>

<style>
  #ed { height: 100%; user-select: text; }
  #ed :global(.errband) { background: #ff6f6120; }
  #ed :global(.errpill) { padding-left: 22px; pointer-events: none; }
  #ed :global(.errpill span) { display: block; height: 21px; padding: 0 9px; border-radius: 7px; background: var(--err); color: var(--errink); font: 500 13px/21px var(--ui); white-space: nowrap; animation: slide .38s cubic-bezier(.2, 1.25, .4, 1); }
  @keyframes -global-slide { from { opacity: 0; transform: translateX(70px); } }
  #ed :global(.monaco-editor) { outline: none; --vscode-editorStickyScroll-shadow: transparent; }
</style>
