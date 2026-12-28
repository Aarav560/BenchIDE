const TILE = 256;
const MOST = 20000;
export default function (panel) {
  const { el } = panel;
  const canvas = el('canvas', { style: 'position:absolute;left:0;top:0;width:100%;height:100%;cursor:grab;touch-action:none' });
  const where = el('span', { style: 'font-variant-numeric:tabular-nums' });
  const follow = el('button', { onclick: () => (free = null) }, 'Follow');
  const zoom = (by) => () => (z = Math.min(18, Math.max(2, z + by)));
  const foot = el('div', { style: 'position:absolute;left:18px;right:18px;bottom:14px;display:flex;gap:6px;align-items:center' },
    where, el('span', { style: 'margin-left:auto' }), follow, el('button', { onclick: zoom(-1), ariaLabel: 'Zoom out' }, '−'), el('button', { onclick: zoom(1), ariaLabel: 'Zoom in' }, '+'));
  const credit = el('span', { style: 'position:absolute;right:18px;top:4px;color:var(--soft);font-size:11.5px' }, '© OpenStreetMap contributors');
  const empty = el('p', { className: 'empty' }, 'Waiting for latitude and longitude.');
  panel.root.append(canvas, foot, credit, empty);

  let z = 16;
  let free = null; // the centre, once the user has moved the map
  const way = [];
  const tiles = new Map();
  let trouble = '';

  /** Position on a flat world that is one unit wide. */
  const flat = (lat, lon) => {
    const s = Math.sin((lat * Math.PI) / 180);
    return [lon / 360 + 0.5, 0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)];
  };
  panel.on('readings', (readings) => {
    for (const { in: { lat, lon } } of readings) {
      // Receivers report 0, 0 until they have a fix.
      if (!(Math.abs(lat) < 85) || !(Math.abs(lon) <= 180) || (lat === 0 && lon === 0)) continue;
      way.push(flat(lat, lon));
      where.textContent = `${lat.toFixed(5)}, ${lon.toFixed(5)}`;
      empty.style.display = 'none';
    }
    if (way.length > MOST) way.splice(0, way.length - MOST);
  });
  panel.on('clear', () => (way.length = 0));

  function tile(z, x, y) {
    const key = `${z}/${x}/${y}`;
    if (!tiles.has(key)) {
      if (tiles.size > 300) tiles.delete(tiles.keys().next().value);
      tiles.set(key, null);
      panel.tile(z, x, y).then((t) => { tiles.set(key, t); trouble = ''; }, (e) => { trouble = e.message; setTimeout(() => tiles.delete(key), 20000); });
    }
    return tiles.get(key);
  }

  canvas.onpointerdown = (e) => {
    canvas.setPointerCapture(e.pointerId);
    const from = free ?? way.at(-1);
    if (!from) return;
    canvas.onpointermove = (m) => (free = [from[0] - (m.clientX - e.clientX) / TILE / 2 ** z, from[1] - (m.clientY - e.clientY) / TILE / 2 ** z]);
    canvas.onpointerup = canvas.onpointercancel = () => (canvas.onpointermove = null);
  };
  let turned = 0;
  canvas.addEventListener('wheel', (e) => {
    turned += e.deltaY;
    if (Math.abs(turned) > 60) { zoom(-Math.sign(turned))(); turned = 0; }
  }, { passive: true });

  panel.frame(() => {
    const { g, w, h } = panel.sharp(canvas);
    const centre = free ?? way.at(-1);
    follow.className = free ? '' : 'on';
    if (!centre) return;
    const size = TILE * 2 ** z;
    const [left, top] = [centre[0] * size - w / 2, centre[1] * size - h / 2];
    // The map is white; on a dark theme it is turned over and dimmed.
    g.filter = panel.text[0] > 128 ? 'invert(1) hue-rotate(180deg) grayscale(.75) brightness(.8)' : 'grayscale(.4)';
    for (let x = Math.floor(left / TILE); x * TILE < left + w; x++)
      for (let y = Math.max(0, Math.floor(top / TILE)); y * TILE < top + h && y < 2 ** z; y++) {
        const image = tile(z, ((x % 2 ** z) + 2 ** z) % 2 ** z, y);
        if (image) g.drawImage(image, Math.round(x * TILE - left), Math.round(y * TILE - top), TILE, TILE);
      }
    g.filter = 'none';
    const tint = `rgb(${panel.tint})`;
    g.strokeStyle = tint;
    g.lineWidth = 3;
    g.lineJoin = g.lineCap = 'round';
    g.beginPath();
    way.forEach(([x, y], i) => (i ? g.lineTo(x * size - left, y * size - top) : g.moveTo(x * size - left, y * size - top)));
    g.stroke();
    const last = way.at(-1);
    if (last) {
      g.fillStyle = panel.ink();
      g.beginPath();
      g.arc(last[0] * size - left, last[1] * size - top, 6, 0, 7);
      g.fill();
    }
    if (trouble) {
      g.fillStyle = panel.ink(0.65);
      g.font = `13px ${getComputedStyle(document.body).fontFamily}`;
      g.fillText(trouble, 18, 16);
    }
  });
}
