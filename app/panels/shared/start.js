// Loads the panel that this page belongs to.
import { panel } from '/shared/panel.js';

const report = (e) => parent.postMessage({ do: 'error', text: String(e?.message ?? e).slice(0, 500) }, '*');
addEventListener('error', (e) => report(e.message));
addEventListener('unhandledrejection', (e) => report(e.reason));
// The window knows this key as well, so that its shortcuts work while a panel has the focus.
addEventListener('keydown', (e) => {
  if ((e.ctrlKey || e.metaKey) && !e.altKey && ['k', 'b', 's', 'o', 'n', 'Enter'].includes(e.key)) {
    e.preventDefault();
    parent.postMessage({ do: 'key', key: e.key }, '*');
  }
});
const id = location.pathname.split('/')[1];
import(`/${id}/panel.js`)
  .then((m) => m.default(panel))
  .then(() => parent.postMessage({ do: 'ready' }, '*'), report);
