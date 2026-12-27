// Loads the panel that this page belongs to.

// The frame's policy already keeps panels away from the app's own interface. On Windows its scripts are put into every
// frame, so they are taken out as well, before the panel's code runs.
for (const name of ['__TAURI_INTERNALS__', '__TAURI__', '__TAURI_INVOKE_KEY__', 'ipc', 'chrome'])
  try {
    delete window[name];
    Object.defineProperty(window, name, { value: undefined, configurable: false, writable: false });
  } catch {}

const report = (e) => parent.postMessage({ do: 'error', text: String(e?.message ?? e).slice(0, 500) }, '*');
addEventListener('error', (e) => report(e.message));
addEventListener('unhandledrejection', (e) => report(e.reason));
// These two shortcuts of the window also work while a panel has the focus.
addEventListener('keydown', (e) => {
  if ((e.ctrlKey || e.metaKey) && !e.altKey && ['k', 'b'].includes(e.key)) {
    e.preventDefault();
    parent.postMessage({ do: 'key', key: e.key }, '*');
  }
});
const id = location.pathname.split('/')[1];
Promise.all([import('/shared/panel.js'), import(`/${id}/panel.js`)])
  .then(([{ panel }, m]) => m.default(panel))
  .then(() => parent.postMessage({ do: 'ready' }, '*'), report);
