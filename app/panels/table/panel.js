export default function (panel) {
  const { el, short } = panel;
  const body = el('tbody');
  const head = el('tr', {}, ...['Name', 'Now', 'Lowest', 'Highest', 'Average'].map((t) => el('th', {}, t)));
  const style = el('style', {}, `table { width: 100%; border-collapse: collapse; font-variant-numeric: tabular-nums; }
    th { color: var(--soft); font-weight: 400; position: sticky; top: 0; background: var(--card); }
    th, td { height: 36px; text-align: right; padding: 0 0 0 12px; border-bottom: 1px solid var(--line); } td { color: var(--soft); }
    :is(th, td):first-child { text-align: left; padding: 0; } td:first-child { color: var(--ink); } td:nth-child(2) { color: var(--ink); font-weight: 600; font-size: 16px; }`);
  const empty = el('p', { className: 'empty' }, 'Waiting for numbers. Print them as “name:value”.');
  const reset = el('button', { style: 'margin: 12px 0', onclick: () => forget() }, 'Start again');
  panel.root.append(style, el('div', { style: 'height:100%;overflow:auto;scrollbar-width:none' }, el('table', {}, el('thead', {}, head), body), reset), empty);
  const rows = new Map();
  let changed = false;
  const forget = () => { rows.clear(); body.replaceChildren(); };
  panel.on('clear', forget);
  panel.on('readings', (readings) => {
    empty.style.display = 'none';
    changed = true;
    for (const { fields } of readings)
      for (const [name, v] of Object.entries(fields)) {
        let r = rows.get(name);
        if (!r) {
          if (rows.size >= 200) continue;
          const cells = ['', '', '', '', ''].map(() => el('td'));
          cells[0].textContent = name;
          body.append(el('tr', {}, ...cells));
          rows.set(name, (r = { cells, low: v, high: v, sum: 0, count: 0, now: v }));
        }
        Object.assign(r, { now: v, low: Math.min(r.low, v), high: Math.max(r.high, v), sum: r.sum + v, count: r.count + 1 });
      }
  });
  // Ten times a second is as fast as anyone can read.
  setInterval(() => {
    if (!changed) return;
    changed = false;
    for (const { cells, now, low, high, sum, count } of rows.values())
      [now, low, high, sum / count].forEach((v, i) => (cells[i + 1].textContent = short(v)));
  }, 100);
}
