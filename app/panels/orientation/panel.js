const RAD = Math.PI / 180;
export default function (panel) {
  const { el } = panel;
  const canvas = el('canvas', { style: 'position:absolute;left:0;top:0;width:100%;height:100%' });
  const numbers = el('div', { style: 'position:absolute;left:18px;right:18px;bottom:14px;display:flex;gap:26px;font-variant-numeric:tabular-nums' });
  const empty = el('p', { className: 'empty' }, 'Waiting for roll and pitch, in degrees.');
  panel.root.append(canvas, numbers, empty);
  const cells = ['Roll', 'Pitch', 'Yaw'].map((name) => {
    const b = el('b', { style: 'font-weight:600' }, '–');
    numbers.append(el('span', { style: 'color:var(--soft)' }, `${name} `, b));
    return b;
  });
  let want = null;
  const at = [0, 0, 0];
  panel.on('readings', (readings) => {
    const { roll, pitch, yaw } = readings.at(-1).in;
    if (roll === undefined || pitch === undefined) return;
    want = [roll, pitch, yaw ?? 0];
    empty.style.display = 'none';
    want.forEach((v, i) => (cells[i].textContent = i === 2 && yaw === undefined ? '–' : `${Math.round(v)}°`));
  });

  // A board: the box, then its connector and chip on top. x is forward, y left, z up.
  const box = (x0, x1, y0, y1, z0, z1, shade) => {
    const p = [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]];
    return [[4, 5, 6, 7], [3, 2, 1, 0], [0, 1, 5, 4], [2, 3, 7, 6], [1, 2, 6, 5], [3, 0, 4, 7]].map((f) => ({ points: f.map((i) => p[i]), shade }));
  };
  const faces = [...box(-1.4, 1.4, -1, 1, -0.07, 0.07, 1), ...box(-1.6, -0.9, 0.25, 0.75, 0.07, 0.36, 0.55), ...box(-0.3, 0.9, -0.55, -0.15, 0.07, 0.22, 0.35)];

  function turn([x, y, z]) {
    const [r, p, w] = at.map((v) => v * RAD);
    [y, z] = [y * Math.cos(r) - z * Math.sin(r), y * Math.sin(r) + z * Math.cos(r)];
    [x, z] = [x * Math.cos(p) + z * Math.sin(p), -x * Math.sin(p) + z * Math.cos(p)];
    return [x * Math.cos(w) - y * Math.sin(w), x * Math.sin(w) + y * Math.cos(w), z];
  }
  // Seen from behind and above, so that forward points into the picture.
  const TILT = 28 * RAD;
  const SIDE = -28 * RAD;
  const look = ([x, y, z]) => {
    [x, y] = [x * Math.cos(SIDE) - y * Math.sin(SIDE), x * Math.sin(SIDE) + y * Math.cos(SIDE)];
    return { x: -y, y: -(z * Math.cos(TILT) + x * Math.sin(TILT)), depth: x * Math.cos(TILT) - z * Math.sin(TILT) };
  };

  panel.frame((_, dt) => {
    const { g, w, h } = panel.sharp(canvas);
    const k = panel.reduced ? 1 : 1 - Math.exp(-dt / 60);
    // The short way round, so that 359 to 1 is a small step.
    if (want) want.forEach((v, i) => (at[i] += (((v - at[i] + 540) % 360 + 360) % 360 - 180) * k));
    const size = Math.min(w / 4.2, (h - 40) / 3.4);
    const place = (p) => { const q = look(p); const s = size * (6 / (6 + q.depth)); return [w / 2 + q.x * s, (h - 30) / 2 + q.y * s, q.depth]; };
    g.lineJoin = 'round';
    g.strokeStyle = panel.ink(0.09);
    g.beginPath();
    for (let i = -3; i <= 3; i++)
      for (const [a, b] of [[[i, -3, -1.3], [i, 3, -1.3]], [[-3, i, -1.3], [3, i, -1.3]]]) {
        g.moveTo(...place(a).slice(0, 2));
        g.lineTo(...place(b).slice(0, 2));
      }
    g.stroke();
    const ready = faces.map(({ points, shade }) => {
      const p = points.map((q) => place(turn(q)));
      const area = p.reduce((sum, a, i) => { const b = p[(i + 1) % 4]; return sum + a[0] * b[1] - b[0] * a[1]; }, 0);
      const [a, b, c] = points.map(turn);
      const u = [0, 1, 2].map((i) => b[i] - a[i]);
      const v = [0, 1, 2].map((i) => c[i] - a[i]);
      const n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
      const light = Math.max(0, (n[2] * 0.85 - n[0] * 0.4 + n[1] * 0.2) / Math.hypot(...n));
      return { p, shown: area < 0, light: (0.24 + 0.76 * light) * shade, depth: p.reduce((s, q) => s + q[2], 0) / 4, body: shade === 1 };
    });
    ready.sort((a, b) => Number(b.body) - Number(a.body) || b.depth - a.depth);
    const up = turn([0, 0, 1]);
    const top = look(up).depth < 0;
    for (const f of top ? ready : ready.reverse()) {
      if (!f.shown) continue;
      g.fillStyle = `rgb(${panel.tint.map((c) => Math.round(c * f.light))})`;
      g.strokeStyle = '#0006';
      g.beginPath();
      f.p.forEach((q, i) => (i ? g.lineTo(q[0], q[1]) : g.moveTo(q[0], q[1])));
      g.closePath();
      g.fill();
      g.stroke();
    }
  });
}
