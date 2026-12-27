// The built-in radar is part of the app. This one is a panel, and uses nothing that a panel of yours could not use.
export default function (panel) {
  const field = panel.el('canvas', { style: 'position:absolute;left:0;top:0' });
  const lines = panel.el('canvas', { style: 'position:absolute;left:0;top:0;width:100%;height:100%' });
  const nearest = panel.el('div', { style: 'position:absolute;left:18px;top:0;font-size:26px;font-weight:600' }, 'Waiting');
  panel.root.append(field, lines, nearest);

  /** The newest echo at each degree: its distance and when it came in. */
  const echoes = new Map();
  let beam = null;

  panel.on('readings', (readings) => {
    for (const { t, in: { angle, distance } } of readings) {
      if (!(angle >= 0 && angle <= 180)) continue;
      echoes.set(Math.round(angle), { distance, t });
      beam = angle;
    }
  });
  panel.on('clear', () => { echoes.clear(); beam = null; });

  panel.frame((now) => {
    const { g, w, h } = panel.sharp(lines);
    const range = panel.settings.range || 40;
    const [cx, cy, R] = [w / 2, h - 26, Math.min(w / 2 - 18, h - 40)];
    if (R < 20) return;

    // Each dot asks how far the sensor could see in its direction.
    panel.dots(field, w, h, (x, y) => {
      const [dx, dy] = [x * 2 - cx, cy - y * 2];
      const r = Math.hypot(dx, dy) / R;
      if (r > 1 || dy < 0) return 0;
      const angle = Math.round((Math.atan2(dy, dx) * 180) / Math.PI);
      const echo = echoes.get(angle) ?? echoes.get(angle - 1) ?? echoes.get(angle + 1);
      if (!echo) return 0;
      const fresh = Math.exp(-(now - echo.t) / 900);
      const d = echo.distance > 0 ? echo.distance / range : 2;
      if (r < d) return 0.08 + 0.3 * fresh * r;
      return r < d + 0.05 ? 1.5 : 0;
    });

    g.strokeStyle = panel.ink(0.2);
    g.fillStyle = panel.ink(0.65);
    g.font = '13px "Inter Variable"';
    g.textAlign = 'center';
    for (let i = 1; i <= 4; i++) {
      g.beginPath();
      g.arc(cx, cy, (R * i) / 4, -Math.PI, 0);
      g.stroke();
      g.fillText(panel.short((range * i) / 4), cx + (R * i) / 4, cy + 18);
    }
    if (beam === null) return;
    g.strokeStyle = panel.ink();
    g.beginPath();
    g.moveTo(cx, cy);
    g.lineTo(cx + Math.cos((beam * Math.PI) / 180) * R, cy - Math.sin((beam * Math.PI) / 180) * R);
    g.stroke();

    const seen = [...echoes.values()].map((e) => e.distance).filter((d) => d > 0 && d <= range);
    nearest.textContent = seen.length ? `${panel.short(Math.min(...seen))} cm` : 'Clear';
  });
}
