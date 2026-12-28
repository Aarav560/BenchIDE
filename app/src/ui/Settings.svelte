<script lang="ts">
  import { app, plain } from '../lib/app.svelte';
  import { backend, type BoardDetails } from '../lib/backend';
  import Icon from './Icon.svelte';
  import Look from './Look.svelte';

  const LEVELS = [['none', 'None'], ['default', 'Default'], ['more', 'More'], ['all', 'All']] as const;
  let details = $state.raw<BoardDetails | null>(null);
  let program = $state('');
  let list = $state('');
  let copied = $state('');
  let here = $state.raw<[boolean, string] | null>(null);
  void backend.installation().then((i) => (here = i)).catch(() => {});
  let desktop = $state<'missing' | 'off' | 'on'>('off');
  const fqbn = $derived(app.board?.fqbn ? plain(app.board.fqbn) : null);
  const chosen = $derived((fqbn && app.space?.options[fqbn]) || {});

  // Some menus depend on what is chosen in others, so the whole name is asked about.
  $effect(() => {
    void app.installed;
    const asked = app.fqbn;
    if (!asked) return void (details = null);
    let stale = false;
    backend.boardDetails(asked).then((d) => { if (!stale) details = d; }, () => { if (!stale) details = null; });
    return () => (stale = true);
  });
  const look = () => backend.claudeDesktop().then((d) => (desktop = d), () => {});
  $effect(() => void look());
  $effect(() => void backend.programPath().then((p) => (program = p)));
  const setup = $derived(JSON.stringify({ mcpServers: { benchide: { command: program, args: ['--mcp'] } } }, null, 2));
  const claude = $derived(`claude mcp add --scope user benchide -- "${program}" --mcp`);

  async function connect(on: boolean) {
    try {
      await backend.connectClaude(on);
      if (on) app.setPreferences({ assistant: true });
      app.say(on ? 'Claude Desktop is connected. Quit it from its icon beside the clock and start it again.' : 'Claude Desktop no longer uses BenchIDE.');
    } catch (e) {
      app.fail(e);
    }
    await look();
  }
  async function warnings(level: string) {
    app.warnings = level;
    await backend.setWarnings(level).catch((e) => app.fail(e));
  }
  async function builder(cli: boolean) {
    app.cliBuilds = cli;
    await backend.setCliBuilds(cli).catch((e) => app.fail(e));
  }
  async function addList(e: Event) {
    e.preventDefault();
    const url = list.trim();
    if (url && (await app.task('Adding', () => backend.addList(url)))) {
      app.boardLists = [...app.boardLists, url];
      list = '';
      app.say('Added. Its boards are under Libraries and boards.');
    }
  }
  function programmer(id: string) {
    if (app.space) app.space.programmer = id;
    app.remember();
  }
  const copy = (text: string) => navigator.clipboard.writeText(text).then(() => { copied = text; setTimeout(() => (copied = ''), 1500); }, (e) => app.fail(e));
</script>

<header><h1>Settings</h1><button class="ic" aria-label="Close settings" onclick={() => (app.page = null)}><Icon name="close" /></button></header>
<div class="rows">
  <section>
    <h2>{details?.name ?? app.board?.name ?? 'Board'}</h2>
    {#if details}
      {#each details.options as o (o.id)}
        {const now = $derived(chosen[o.id] ?? o.values.find((v) => v[2])?.[0] ?? '')}
        <label>{o.label}
          <select value={now} onchange={(e) => app.setOption(o.id, e.currentTarget.value, false)}>{#each o.values as [id, label] (id)}<option value={id}>{label}</option>{/each}</select>
        </label>
      {/each}
      <label>Programmer
        <select value={app.space?.programmer ?? ''} onchange={(e) => programmer(e.currentTarget.value)}>
          <option value="">None, upload over USB</option>{#each details.programmers as [id, name] (id)}<option value={id}>{name}</option>{/each}
        </select>
      </label>
      <p>These belong to the project “{app.space?.sketch.name}”.</p>
    {:else}<p>{app.board ? 'The menus of this board appear once its support is installed. Run offers to do that.' : 'Connect a board to see its menus.'}</p>{/if}
  </section>

  <section>
    <h2>Compiler</h2>
    <label>Warnings<select value={app.warnings} onchange={(e) => warnings(e.currentTarget.value)}>{#each LEVELS as [id, name] (id)}<option value={id}>{name}</option>{/each}</select></label>
    <label>Compile with<select value={app.cliBuilds ? 'cli' : 'own'} onchange={(e) => builder(e.currentTarget.value === 'cli')}><option value="own">BenchIDE</option><option value="cli">arduino-cli</option></select></label>
    <p>Both use the compiler of your board's maker. Pinned projects always use arduino-cli.</p>
  </section>

  <Look />

  <section>
    <h2>Lists of boards</h2>
    <p>Board makers publish their boards in a list with an address that ends in .json.</p>
    {#each app.boardLists as url (url)}<code>{url}</code>{/each}
    <form onsubmit={addList}><input class="field" bind:value={list} type="url" placeholder="https://…/package_index.json" aria-label="Address of a list of boards" /><button class="key" disabled={!list.trim() || !!app.phase}>Add</button></form>
  </section>

  <section>
    <h2>Claude and other assistants</h2>
    <div class="line"><span>Claude Desktop</span>
      {#if desktop === 'on'}<span class="soft">Connected</span><button class="key" onclick={() => connect(false)}>Disconnect</button>
      {:else}<button class="key main" onclick={() => connect(true)}>Connect</button>{/if}</div>
    <p>{desktop === 'on' ? 'If Claude does not list BenchIDE among its tools, quit it from its icon beside the clock and start it again. BenchIDE has to be open.' : desktop === 'missing' ? 'Claude Desktop was not found on this computer. Claude in the browser cannot reach programs on your computer.' : 'Adds BenchIDE to the settings of Claude Desktop. Your other entries stay, and a copy of the old settings is kept.'}</p>
    <label>Let an assistant on this computer use BenchIDE<input type="checkbox" checked={app.prefs.assistant} onchange={(e) => app.setPreferences({ assistant: e.currentTarget.checked })} /></label>
    <p>It can read the open sketch, the errors and the serial data, compile, and create modules. Uploading, sending to the board and installing libraries ask you here first.</p>
    {#if app.prefs.assistant}
      <p>For Claude Code, run this once:</p>
      <code>{claude}<button class="key" onclick={() => copy(claude)}>{copied === claude ? 'Copied' : 'Copy'}</button></code>
      <p>For other assistants that speak the Model Context Protocol:</p>
      <code>{setup}<button class="key" onclick={() => copy(setup)}>{copied === setup ? 'Copied' : 'Copy'}</button></code>
    {/if}
  </section>

  {#if here}
    <section>
      <h2>Uninstall</h2>
      {#if here[0]}
        <div class="line"><span>Remove BenchIDE from this computer</span><button class="key" onclick={() => app.uninstall()}>Uninstall</button></div>
        <p>Windows Settings, Apps and the Start menu lead to the same uninstaller. It keeps your data unless you tick the box to delete it, and copies example sketches and modules to Documents before it does.</p>
      {:else}
        <p>This copy was not installed, so there is nothing to uninstall: close BenchIDE and delete its folder. Disconnect Claude Desktop above first, if it is connected. Settings, example sketches and modules are in this folder; copy what you want to keep before you delete it.</p>
        <code>{here[1]}<button class="key" onclick={() => copy(here![1])}>{copied === here[1] ? 'Copied' : 'Copy'}</button></code>
      {/if}
    </section>
  {/if}
</div>

<style>
  .rows { max-width: 640px; }
  section { padding: 0 0 26px; } h2 { font-size: 15px; font-weight: 600; padding-bottom: 6px; }
  label { display: flex; align-items: center; justify-content: space-between; gap: 20px; min-height: 42px; border-bottom: 1px solid var(--line); }
  label select { max-width: 60%; } input[type='checkbox'] { width: 18px; height: 18px; accent-color: var(--tint); }
  .line { display: flex; align-items: center; gap: 10px; min-height: 42px; border-bottom: 1px solid var(--line); } .line > :first-child { margin-right: auto; } .soft { color: var(--soft); }
  p { padding: 10px 0 0; color: var(--soft); line-height: 1.5; max-width: 60ch; }
  code { position: relative; display: block; margin-top: 8px; padding: 10px 84px 10px 12px; border-radius: 9px; background: var(--lift); font: 12.5px/19px var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  code button { position: absolute; right: 6px; top: 5px; font: 13px var(--ui); }
  form { display: flex; gap: 6px; margin-top: 10px; } form input { flex: 1; } form button { height: 34px; }
</style>
