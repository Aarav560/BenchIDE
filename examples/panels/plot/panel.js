// Without "inputs" in panel.json, a panel gets every value by its name in `fields`.
export default function (panel) {
  const canvas = panel.el('canvas', { style: 'position:absolute;left:0;top:0;width:100%;height:100%' });
  const names = panel.el('div', { style: 'position:absolute;left:18px;top:0;display:flex;flex-wrap:wrap;gap:2px 14px' });
  panel.root.append(canvas, names);

  let seen = [];
  panel.on('readings', (readings) => {
    seen.push(...readings);
    const { fields } = readings.at(-1);
    names.replaceChildren(...Object.entries(fields).map(([name, value], i) => panel.el('span', { style: `color:${colour(i)}` }, `${name} ${panel.short(value)}`)));
  });
  panel.on('clear', () => { seen = []; names.replaceChildren(); });

  /** The project's own colour first, then others around the wheel. */
  const colour = (i) => (i ? `hsl(${(i * 137) % 360} 70% ${panel.text[0] > 128 ? 70 : 40}%)` : `rgb(${panel.tint})`);

  panel.frame((now) => {
    const { g, w, h } = panel.sharp(canvas);
    const span = (panel.settings.seconds || 12) * 1000;
    const first = seen.findIndex((r) => r.t > now - span);
    if (first > 200) seen.splice(0, first);
    const shown = seen.filter((r) => r.t > now - span);
    const all = shown.flatMap((r) => Object.values(r.fields)).filter(Number.isFinite);
    if (!all.length) return;
    let [low, high] = [all.reduce((a, b) => Math.min(a, b)), all.reduce((a, b) => Math.max(a, b))];
    if (high - low < 1e-9) [low, high] = [low - 1, high + 1];
    const [top, bottom] = [34, h - 20];

    g.font = '13px "Inter Variable"';
    g.fillStyle = panel.ink(0.65);
    g.fillText(panel.short(high), 18, top - 4);
    g.fillText(panel.short(low), 18, bottom + 14);
    g.lineWidth = 2;
    Object.keys(shown.at(-1).fields).forEach((name, i) => {
      g.strokeStyle = colour(i);
      g.beginPath();
      for (const r of shown) g.lineTo(w - ((now - r.t) / span) * w, bottom - ((r.fields[name] - low) / (high - low)) * (bottom - top));
      g.stroke();
    });
  });
}
