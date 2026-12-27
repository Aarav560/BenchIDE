export default function (panel) {
  const { el, short } = panel;
  const canvas = el('canvas', { style: 'position:absolute;left:18px;top:0;cursor:crosshair' });
  const scale = el('div', { style: 'position:absolute;left:18px;right:18px;bottom:14px;display:flex;justify-content:space-between;color:var(--soft);font-variant-numeric:tabular-nums' });
  const [low, point, high] = ['', '', ''].map((t) => scale.appendChild(el('span', {}, t)));
  const empty = el('p', { className: 'empty' }, 'Waiting for a grid. Print one line with a number for each cell, separated by commas.');
  panel.root.append(canvas, scale, empty);
  let grid = [];
  let range = null;
  let hover = null;
  canvas.onpointermove = (e) => (hover = [e.offsetX, e.offsetY]);
  canvas.onpointerleave = () => (hover = null);
  panel.on('readings', (readings) => {
    grid = Object.values(readings.at(-1).fields);
    empty.style.display = 'none';
  });
  panel.on('clear', () => (range = null));

  panel.frame((_, dt) => {
    if (!grid.length) return;
    const columns = Math.max(1, Math.round(Number(panel.settings.columns)) || Math.ceil(Math.sqrt(grid.length)));
    const rows = Math.ceil(grid.length / columns);
    let [min, max] = [Infinity, -Infinity];
    for (const v of grid) [min, max] = [Math.min(min, v), Math.max(max, v)];
    if (max - min < 1e-9) max = min + 1;
    const k = panel.reduced || !range ? 1 : 1 - Math.exp(-dt / 200);
    range = range ? [range[0] + (min - range[0]) * k, range[1] + (max - range[1]) * k] : [min, max];
    const [W, H] = [innerWidth - 36, innerHeight - 44];
    const cell = Math.min(W / columns, H / rows);
    const [w, h] = [cell * columns, cell * rows];
    canvas.style.left = `${18 + (W - w) / 2}px`;
    const at = (x, y) => grid[Math.min(rows - 1, y) * columns + Math.min(columns - 1, x)] ?? min;
    const span = range[1] - range[0];
    panel.dots(canvas, w, h, (x, y, cw, ch) => {
      // Blends neighbouring cells, so that a small sensor still gives a picture.
      const [fx, fy] = [Math.max(0, ((x + 0.5) / cw) * columns - 0.5), Math.max(0, ((y + 0.5) / ch) * rows - 0.5)];
      const [ix, iy] = [fx | 0, fy | 0];
      const [tx, ty] = [fx - ix, fy - iy];
      const v = (at(ix, iy) * (1 - tx) + at(ix + 1, iy) * tx) * (1 - ty) + (at(ix, iy + 1) * (1 - tx) + at(ix + 1, iy + 1) * tx) * ty;
      return 2 * Math.min(1, Math.max(0, (v - range[0]) / span)) ** 1.15;
    });
    low.textContent = `Darkest is ${short(min)}`;
    high.textContent = `Brightest is ${short(max)}`;
    point.textContent = hover ? short(at(Math.floor(hover[0] / cell), Math.floor(hover[1] / cell))) : '';
  });
}
