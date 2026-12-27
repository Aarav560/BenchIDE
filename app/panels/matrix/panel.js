export default function (panel) {
  const { el } = panel;
  const canvas = el('canvas', { style: 'position:absolute;left:18px;top:0;width:calc(100% - 36px);height:calc(100% - 18px)' });
  const empty = el('p', { className: 'empty' }, 'Waiting for a frame. Print one line with a number for each LED, separated by commas.');
  panel.root.append(canvas, empty);
  let frame = [];
  let peak = 1;
  const glow = [];
  panel.on('readings', (readings) => {
    frame = Object.values(readings.at(-1).fields);
    peak = Math.max(peak, ...frame);
    empty.style.display = 'none';
  });
  panel.on('clear', () => (peak = 1));

  panel.frame((_, dt) => {
    const { g, w, h } = panel.sharp(canvas);
    if (!frame.length) return;
    const columns = Math.max(1, Math.round(Number(panel.settings.columns)) || Math.ceil(Math.sqrt(frame.length)));
    const rows = Math.ceil(frame.length / columns);
    const cell = Math.min(w / columns, h / rows);
    const [left, top] = [(w - cell * columns) / 2, (h - cell * rows) / 2];
    const full = Number(panel.settings.bright) || peak;
    const k = panel.reduced ? 1 : 1 - Math.exp(-dt / 30);
    frame.forEach((v, i) => {
      glow[i] = (glow[i] ?? 0) + (Math.min(1, Math.max(0, v / full)) - (glow[i] ?? 0)) * k;
      const y = Math.floor(i / columns);
      const x = panel.settings.zigzag && y % 2 ? columns - 1 - (i % columns) : i % columns;
      const [cx, cy] = [left + (x + 0.5) * cell, top + (y + 0.5) * cell];
      const on = glow[i];
      g.fillStyle = panel.ink(0.05);
      g.beginPath();
      g.arc(cx, cy, cell * 0.36, 0, 7);
      g.fill();
      if (on < 0.01) return;
      const [r, gr, b] = panel.tint.map((c, i) => Math.round(c + (panel.text[i] - c) * on ** 3 * 0.8));
      g.fillStyle = `rgb(${r} ${gr} ${b} / ${on})`;
      g.beginPath();
      g.arc(cx, cy, cell * 0.36, 0, 7);
      g.fill();
    });
  });
}
