const MOST = 12;
export default function (panel) {
  const { el, short } = panel;
  const grid = el('div', { style: 'display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:12px;height:100%;overflow:auto;scrollbar-width:none' });
  const empty = el('p', { className: 'empty' }, 'Waiting for numbers. Print them as “name:value”.');
  panel.root.append(grid, empty);
  const dials = new Map();

  function dial(name) {
    const canvas = el('canvas', { style: 'position:absolute;left:50%;top:0' });
    const value = el('b', { style: 'font-size:26px;font-weight:600;letter-spacing:-.02em;font-variant-numeric:tabular-nums' });
    const range = el('span', { style: 'color:var(--dim);font-size:12.5px;font-variant-numeric:tabular-nums' });
    const box = el('div', { style: 'position:relative;height:150px;display:flex;flex-direction:column;align-items:center;justify-content:flex-end' },
      canvas, value, el('span', { style: 'color:var(--soft)' }, name), range);
    grid.append(box);
    return { canvas, value, range, low: Infinity, high: -Infinity, want: 0, at: 0 };
  }

  panel.on('readings', (readings) => {
    empty.hidden = true;
    empty.style.display = 'none';
    for (const { fields } of readings)
      for (const [name, v] of Object.entries(fields)) {
        if (!dials.has(name) && dials.size >= MOST) continue;
        if (!dials.has(name)) dials.set(name, dial(name));
        const d = dials.get(name);
        d.low = Math.min(d.low, v);
        d.high = Math.max(d.high, v);
        d.want = v;
      }
  });
  panel.on('clear', () => { dials.clear(); grid.replaceChildren(); });

  const limit = (text) => (String(text).trim() === '' ? null : Number(text));
  panel.frame((_, dt) => {
    const k = panel.reduced ? 1 : 1 - Math.exp(-dt / 80);
    for (const d of dials.values()) {
      d.at += (d.want - d.at) * k;
      let [low, high] = [limit(panel.settings.low) ?? Math.min(0, d.low), limit(panel.settings.high) ?? d.high];
      if (!(high > low)) high = low + 1;
      const part = Math.min(1, Math.max(0, (d.at - low) / (high - low)));
      const text = short(d.want);
      if (d.value.textContent !== text) d.value.textContent = text;
      const range = `${short(low)} to ${short(high)}`;
      if (d.range.textContent !== range) d.range.textContent = range;
      const [w, h] = [140, 76];
      d.canvas.style.marginLeft = `${-w / 2}px`;
      panel.dots(d.canvas, w, h, (x, y, W, H) => {
        const [dx, dy] = [x + 0.5 - W / 2, H - y];
        const r = Math.hypot(dx, dy) / H;
        if (r > 0.98 || r < 0.7) return 0;
        const a = 1 - Math.atan2(dy, dx) / Math.PI;
        const gap = Math.abs(a - part) * H * Math.PI;
        return gap < 1.4 ? 2 : a < part ? 0.3 + 0.7 * (a / (part || 1)) ** 2 : 0.09;
      });
    }
  });
}
