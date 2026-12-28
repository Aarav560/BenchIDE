<script lang="ts">
  // Colours, fonts and how the editor behaves. Everything is seen at once, in the sample and in the window itself.
  import { app, PREFERENCES } from '../lib/app.svelte';
  import type { Rgb } from '../lib/dither';
  import { CODE_FONTS, cleanFont, contrast, fontName, hasFont, look, PARTS, SETS, syntax, THEMES, toHex, UI_FONTS, type Part, type Theme } from '../lib/look';
  import Icon from './Icon.svelte';

  const WINDOW: Part[] = ['tint', 'back', 'card', 'ink', 'error'];
  const CODE: Part[] = ['code', 'keyword', 'type', 'call', 'constant', 'string', 'number', 'comment'];
  const SPACINGS = [[1.35, 'Tight'], [1.56, 'Normal'], [1.8, 'Loose']] as const;
  const p = $derived(app.prefs);
  const now = $derived.by(() => {
    void app.worn;
    const all: Record<Part, Rgb> = { tint: app.tint, back: look.back, card: look.card, ink: look.ink, error: look.error, code: look.code, ...syntax(app.tint) };
    return { all, faint: [...CODE, 'ink' as const].filter((k) => contrast(all[k], look.card) < 3), mono: look.mono };
  });
  const css = (part: Part) => `rgb(${now.all[part].join(' ')})`;
  const paint = (part: Part, hex: string) => app.setPreferences({ custom: { ...p.custom, [part]: hex } });
  function reset(part: Part) {
    const { [part]: _, ...custom } = p.custom;
    app.setPreferences({ custom });
  }
  const wears = (s: (typeof SETS)[number]) => s.theme === p.theme && Object.keys(s.custom).length === Object.keys(p.custom).length && Object.entries(s.custom).every(([k, v]) => p.custom[k as Part] === v);
  const changed = $derived((['theme', 'custom', 'codeFont', 'uiFont', 'font', 'spacing', 'bold', 'ligatures'] as const).some((k) => JSON.stringify(p[k]) !== JSON.stringify(PREFERENCES[k])));

  const has = (fonts: string[], own: string) => [...new Set([...fonts.filter((f, i) => !i || hasFont(f)), ...(own ? [own] : [])])];
  let other = $state<'codeFont' | 'uiFont' | null>(null);
  let missing = $state('');
  function font(which: 'codeFont' | 'uiFont', name: string) {
    if (name === '…') return void (other = which);
    app.setPreferences({ [which]: name === (which === 'codeFont' ? CODE_FONTS : UI_FONTS)[0] ? '' : name });
    other = null;
    missing = '';
  }
  function typed(e: SubmitEvent) {
    e.preventDefault();
    const name = cleanFont(new FormData(e.currentTarget as HTMLFormElement).get('font'));
    if (name && hasFont(name)) font(other!, name);
    else missing = 'This computer has no font with that name. Install it first, then write its name as Windows shows it.';
  }
</script>

{#snippet colours(parts: Part[])}
  <div class="colours">
    {#each parts as part (part)}
      <div>
        <label><input type="color" value={toHex(now.all[part])} oninput={(e) => paint(part, e.currentTarget.value)} />{PARTS[part]}</label>
        {#if p.custom[part]}<button class="ic" aria-label="Theme’s own colour for {PARTS[part]}" title="Back to the theme’s own" onclick={() => reset(part)}><Icon name="back" /></button>{/if}
      </div>
    {/each}
  </div>
{/snippet}
{#snippet fonts(which: 'codeFont' | 'uiFont', list: string[], name: string)}
  <label>{name}<select class="field" value={p[which] || list[0]} onchange={(e) => { font(which, e.currentTarget.value); e.currentTarget.value = p[which] || list[0]!; }}>
    {#each has(list, p[which]) as f (f)}<option value={f} style:font-family={`"${f}"`}>{fontName(f)}</option>{/each}<option value="…">Another font…</option>
  </select></label>
  {#if other === which}
    <!-- svelte-ignore a11y_autofocus -->
    <form onsubmit={typed}><input class="field" name="font" autofocus placeholder="Name of an installed font" aria-label="Name of the font" autocomplete="off" spellcheck="false" /><button class="key">Use it</button><button class="key" type="button" onclick={() => { other = null; missing = ''; }}>Cancel</button></form>
    {#if missing}<p role="alert">{missing}</p>{/if}
  {/if}
{/snippet}

<section>
  <div class="top"><h2>Look</h2>{#if changed}<button class="key" onclick={() => app.setPreferences({ theme: 'black', custom: {}, codeFont: '', uiFont: '', font: PREFERENCES.font, spacing: PREFERENCES.spacing, bold: true, ligatures: false })}>Undo all changes</button>{/if}</div>
  <div class="themes" role="group" aria-label="Theme">
    {#each Object.entries(THEMES) as [id, t] (id)}
      <button aria-pressed={p.theme === id && !Object.keys(p.custom).length} onclick={() => app.setPreferences({ theme: id as Theme, custom: {} })}><i style:background={`linear-gradient(90deg, rgb(${t.back}) 34%, rgb(${t.card}) 34%)`}></i>{t.name}</button>
    {/each}
    {#each SETS.slice(1) as s (s.name)}
      {const base = $derived(THEMES[s.theme])}
      <button aria-pressed={wears(s)} onclick={() => app.setPreferences({ theme: s.theme, custom: { ...s.custom } })}><i style:background={`linear-gradient(90deg, ${s.custom.back ?? `rgb(${base.back})`} 34%, ${s.custom.card ?? `rgb(${base.card})`} 34%)`}><b style:background={s.custom.keyword}></b><b style:background={s.custom.call}></b><b style:background={s.custom.string}></b></i>{s.name}</button>
    {/each}
  </div>

  <div class="sample" aria-label="Sample" style:font-family={now.mono} style:font-size="{p.font}px" style:line-height={p.spacing} style:background={css('card')} style:color={css('code')} style:font-variant-ligatures={p.ligatures ? 'normal' : 'none'} style:--k={p.bold ? 700 : 400}
    style:--keyword={css('keyword')} style:--type={css('type')} style:--call={css('call')} style:--constant={css('constant')} style:--string={css('string')} style:--number={css('number')} style:--comment={css('comment')}>
    <div><i class="comment">// Blinks, and says so</i></div>
    <div><i class="keyword">const</i> <i class="type">int</i> led = <i class="number">13</i>;</div>
    <div><i class="type">void</i> <i class="call">loop</i>() {'{'}</div>
    <div>{'  '}<i class="call">digitalWrite</i>(led, <i class="constant">HIGH</i>);</div>
    <div>{'  '}Serial.<i class="call">println</i>(<i class="string">"on"</i>);</div>
    <div class="wrong">{'  '}<i class="call">delay</i>(<i class="number">500</i>)</div>
    <div>{'}'}</div>
  </div>

  <h3>Colours of the window</h3>
  {@render colours(WINDOW)}
  <h3>Colours of the code</h3>
  {@render colours(CODE)}
  {#if now.faint.length}<p role="status">Hard to read on this background: {now.faint.map((k) => PARTS[k].toLowerCase()).join(', ')}.</p>{/if}
  <p>Each sketch has a highlight colour of its own until you choose one here. Modules take on the same colours.</p>

  <h3>Fonts</h3>
  {@render fonts('codeFont', CODE_FONTS, 'Font of the code')}
  <label>Text size in the editor<input class="field" type="number" min="9" max="30" step="0.5" value={p.font} onchange={(e) => app.setPreferences({ font: Math.min(30, Math.max(9, Number(e.currentTarget.value) || PREFERENCES.font)) })} /></label>
  <label>Space between lines<select class="field" value={p.spacing} onchange={(e) => app.setPreferences({ spacing: Number(e.currentTarget.value) })}>{#each SPACINGS as [v, name] (v)}<option value={v}>{name}</option>{/each}</select></label>
  <label>Bold keywords<input type="checkbox" checked={p.bold} onchange={(e) => app.setPreferences({ bold: e.currentTarget.checked })} /></label>
  <label>Join signs such as != and -&gt;, if the font can<input type="checkbox" checked={p.ligatures} onchange={(e) => app.setPreferences({ ligatures: e.currentTarget.checked })} /></label>
  {@render fonts('uiFont', UI_FONTS, 'Font of the window')}
  <label>Reduce animation<input type="checkbox" checked={p.reduced} onchange={(e) => app.setPreferences({ reduced: e.currentTarget.checked })} /></label>
  <label>Load map images from openstreetmap.org<input type="checkbox" checked={p.maps} onchange={(e) => app.setPreferences({ maps: e.currentTarget.checked })} /></label>
</section>

<section>
  <h2>Editor</h2>
  {#each [['numbers', 'Line numbers'], ['wrap', 'Wrap long lines'], ['folding', 'Fold functions and blocks'], ['brackets', 'Colour matching brackets'], ['minimap', 'Overview of the file at the side']] as const as [id, name] (id)}
    <label>{name}<input type="checkbox" checked={p[id]} onchange={(e) => app.setPreferences({ [id]: e.currentTarget.checked })} /></label>
  {/each}
  <p>Ctrl and + or − change the text size, Ctrl and 0 sets it back. Ctrl+/ turns lines into comments, Ctrl+F finds, and F8 goes to the next error.</p>
</section>

<style>
  section { padding: 0 0 26px; } h2 { font-size: 15px; font-weight: 600; padding-bottom: 6px; } h3 { margin: 0; padding: 20px 0 4px; font-size: 13.5px; font-weight: 500; color: var(--soft); }
  .top { display: flex; justify-content: space-between; align-items: center; min-height: 36px; }
  label { display: flex; align-items: center; justify-content: space-between; gap: 20px; min-height: 42px; border-bottom: 1px solid var(--line); } label select { max-width: 60%; }
  input[type='checkbox'] { width: 18px; height: 18px; accent-color: var(--tint); } input[type='number'] { width: 84px; }
  p { padding: 10px 0 0; color: var(--soft); line-height: 1.5; max-width: 60ch; }
  .themes { display: grid; grid-template-columns: repeat(auto-fill, minmax(104px, 1fr)); gap: 8px; padding: 4px 0 14px; }
  .themes button { padding: 6px 6px 8px; border-radius: 12px; background: var(--lift); } .themes [aria-pressed='true'] { box-shadow: 0 0 0 2px var(--tint); }
  .themes i { display: flex; align-items: center; gap: 5px; padding-left: 44%; height: 52px; margin-bottom: 7px; border-radius: 7px; } .themes b { width: 8px; height: 8px; border-radius: 50%; }
  .sample { padding: 14px 0; border-radius: 12px; box-shadow: 0 0 0 1px var(--line); overflow: hidden; } .sample div { padding: 0 18px; white-space: pre; } .sample i { font-style: normal; }
  .sample .wrong { background: color-mix(in srgb, var(--err) 26%, transparent); box-shadow: inset 3px 0 var(--err); }
  .keyword { color: var(--keyword); font-weight: var(--k); } .type { color: var(--type); font-weight: var(--k); } .call { color: var(--call); } .constant { color: var(--constant); } .string { color: var(--string); } .number { color: var(--number); } .comment { color: var(--comment); }
  .colours { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: 0 18px; } .colours div { display: flex; align-items: center; height: 42px; border-bottom: 1px solid var(--line); } .colours label { flex: 1; justify-content: flex-start; gap: 11px; min-height: 0; border: 0; }
  input[type='color'] { flex: none; width: 26px; height: 26px; padding: 0; border: 0; border-radius: 50%; background: none; box-shadow: 0 0 0 1px rgb(var(--a) / .25); overflow: hidden; } input::-webkit-color-swatch-wrapper { padding: 0; } input::-webkit-color-swatch { border: 0; border-radius: 50%; }
  form { display: flex; gap: 6px; padding: 8px 0; border-bottom: 1px solid var(--line); } form input { flex: 1; } form button { height: 34px; }
</style>
