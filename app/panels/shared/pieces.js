// Draws modules made in the module creator: a list of pieces, each tied to a value by its name or sending to the board.
// The kinds and what belongs to each are described in app/src/lib/module.ts.

const WINDOW = 20_000;
const FADE = 1800;
const number = (v, other) => (v === '' || v === null || v === undefined || Number.isNaN(Number(v)) ? other : Number(v));

/** Follows the hand, but at most twenty times a second, and always sends the last value. */
function slowly(f) {
  let timer = 0, next;
  return (v) => {
    next = v;
    timer ||= setTimeout(() => { timer = 0; f(next); }, 50);
  };
}

function kinds(panel) {
  const { el, short } = panel;
  const big = 'font-size:28px;font-weight:600;letter-spacing:-.02em;font-variant-numeric:tabular-nums';
  const soft = 'color:var(--soft);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;max-width:100%';
  const set = (e, text) => { if (e.textContent !== text) e.textContent = text; };
  const withUnit = (v, p) => (v === undefined ? '–' : `${short(v)}${p.unit ? ` ${p.unit}` : ''}`);
  const send = (text) => panel.send(`${text}\n`);
  /** The newest value, and one that glides after it. */
  const follow = (p) => {
    const f = { last: undefined, at: undefined };
    return Object.assign(f, {
      take: (r) => { const v = r.in[p.field]; if (v !== undefined) { f.last = v; f.at ??= v; } },
      clear: () => { f.last = f.at = undefined; },
      glide: (dt) => { if (f.last !== undefined) f.at += (f.last - f.at) * (panel.reduced ? 1 : 1 - Math.exp(-dt / 80)); },
    });
  };
  const share = (v, p) => {
    const [low, high] = [number(p.low, 0), number(p.high, 100)];
    return v === undefined || high === low ? 0 : Math.min(1, Math.max(0, (v - low) / (high - low)));
  };

  return {
    text: (p) => ({ root: el('h2', { style: 'margin:6px 0 0;font-size:15px;font-weight:600' }, p.label) }),

    number(p) {
      const f = follow(p);
      const value = el('b', { style: big });
      return { ...f, root: el('div', { style: 'display:grid;align-content:center;gap:2px;min-height:64px' }, value, el('span', { style: soft }, p.label)), draw: () => set(value, withUnit(f.last, p)) };
    },

    gauge(p) {
      const f = follow(p);
      const canvas = el('canvas', { style: 'position:absolute;left:50%;top:0;margin-left:-70px' });
      const value = el('b', { style: big.replace('28px', '24px') });
      const root = el('div', { style: 'position:relative;height:134px;display:flex;flex-direction:column;align-items:center;justify-content:flex-end' }, canvas, value, el('span', { style: soft }, p.label));
      return { ...f, root, draw(_, dt) {
        f.glide(dt);
        const part = share(f.at, p);
        set(value, withUnit(f.last, p));
        panel.dots(canvas, 140, 76, (x, y, W, H) => {
          const [dx, dy] = [x + 0.5 - W / 2, H - y];
          const r = Math.hypot(dx, dy) / H;
          if (r > 0.98 || r < 0.7) return 0;
          const a = 1 - Math.atan2(dy, dx) / Math.PI;
          if (f.at !== undefined && Math.abs(a - part) * H * Math.PI < 1.4) return 2;
          return a < part ? 0.3 + 0.7 * (a / part) ** 2 : 0.09;
        });
      } };
    },

    bar(p) {
      const f = follow(p);
      const canvas = el('canvas', { style: 'border-radius:6px' });
      const value = el('b', { style: 'font-weight:600;font-variant-numeric:tabular-nums;white-space:nowrap' });
      const track = el('div', { style: 'height:22px;overflow:hidden' }, canvas);
      const root = el('div', { style: 'display:grid;align-content:center;gap:7px;min-height:64px' }, el('div', { style: 'display:flex;justify-content:space-between;gap:10px' }, el('span', { style: soft }, p.label), value), track);
      return { ...f, root, draw(_, dt) {
        f.glide(dt);
        const part = share(f.at, p);
        set(value, withUnit(f.last, p));
        panel.dots(canvas, track.clientWidth, 22, (x, _y, W) => (x / W < part ? 0.35 + 0.65 * (x / W / part) : 0.09));
      } };
    },

    chart(p) {
      let points = [], range = null;
      const canvas = el('canvas');
      const value = el('b', { style: 'font-weight:600;font-variant-numeric:tabular-nums' });
      const limits = el('span', { style: 'color:var(--dim);font-size:12.5px;font-variant-numeric:tabular-nums' });
      const box = el('div', { style: 'height:130px;overflow:hidden' }, canvas);
      const root = el('div', { style: 'display:grid;gap:6px' }, el('div', { style: 'display:flex;gap:10px;align-items:baseline' }, el('span', { style: soft }, p.label), value, el('span', { style: 'flex:1' }), limits), box);
      return {
        root,
        take(r) { const v = r.in[p.field]; if (v !== undefined) points.push([r.t, v]); },
        clear() { points = []; range = null; },
        draw(now) {
          const gone = points.findIndex(([t]) => t >= now - WINDOW);
          // One point from before stays, so that the line starts at the edge.
          if (gone > 1) points.splice(0, gone - 1);
          let [low, high] = [Infinity, -Infinity];
          for (const [, v] of points) { low = Math.min(low, v); high = Math.max(high, v); }
          if (low > high) [low, high] = [0, 1];
          const room = (high - low) * 0.08 || 1;
          [low, high] = [number(p.low, low - room), number(p.high, high + room)];
          // The scale moves softly instead of jumping.
          range = range && !panel.reduced ? range.map((v, i) => v + ([low, high][i] - v) * 0.15) : [low, high];
          const [w, h] = [box.clientWidth, 130];
          const columns = new Float32Array(Math.max(1, Math.ceil(w / 2))).fill(NaN);
          for (let i = 0, x = 0; x < columns.length && points.length; x++) {
            const t = now - WINDOW + ((x + 1) / columns.length) * WINDOW;
            if (t < points[0][0]) continue;
            while (i < points.length - 1 && points[i + 1][0] <= t) i++;
            const [a, b] = [points[i], points[i + 1]];
            const v = b ? a[1] + ((b[1] - a[1]) * (t - a[0])) / (b[0] - a[0] || 1) : a[1];
            columns[x] = 1 - (v - range[0]) / (range[1] - range[0] || 1);
          }
          panel.dots(canvas, w, h, (x, y, _W, H) => {
            const line = columns[x] * (H - 1);
            if (Number.isNaN(line)) return y === H - 1 ? 0.3 : 0;
            const before = Number.isNaN(columns[x - 1] ?? NaN) ? line : columns[x - 1] * (H - 1);
            if (y >= Math.min(line, before) - 0.8 && y <= Math.max(line, before) + 0.8) return 2;
            return y > line ? 0.42 * (1 - (y - line) / H) : 0;
          });
          set(value, withUnit(points.at(-1)?.[1], p));
          set(limits, points.length ? `${short(range[0])} to ${short(range[1])}` : '');
        },
      };
    },

    radar(p) {
      const echoes = new Map();
      let beam = null;
      const field = el('canvas', { style: 'position:absolute;left:0;top:0' });
      const lines = el('canvas', { style: 'position:absolute;left:0;top:0;width:100%;height:100%' });
      const box = el('div', { style: 'position:relative;height:270px;overflow:hidden' }, field, lines, el('span', { style: `position:absolute;left:0;top:0;${soft}` }, p.label));
      const [low, high] = [number(p.low, 0), number(p.high, 180)];
      const full = high - low > 180;
      return {
        root: box,
        take(r) {
          const [angle, distance] = [r.in[p.field], r.in[p.field2]];
          if (angle === undefined) return;
          beam = angle;
          if (distance !== undefined) echoes.set(Math.round(angle), { distance, t: r.t });
        },
        clear() { echoes.clear(); beam = null; },
        draw(now) {
          const { g, w, h } = panel.sharp(lines);
          const reach = number(p.reach, 100) || 100;
          const [cx, cy, R] = full ? [w / 2, h / 2, Math.min(w, h) / 2 - 16] : [w / 2, h - 24, Math.min(w / 2 - 18, h - 36)];
          if (R < 20) return;
          panel.dots(field, w, h, (x, y) => {
            const [dx, dy] = [x * 2 - cx, cy - y * 2];
            const r = Math.hypot(dx, dy) / R;
            if (r > 1 || (!full && dy < 0)) return 0;
            const angle = Math.round((((Math.atan2(dy, dx) * 180) / Math.PI) + 360) % 360);
            const echo = echoes.get(angle) ?? echoes.get(angle - 1) ?? echoes.get(angle + 1);
            if (!echo) return 0;
            const fresh = Math.exp(-(now - echo.t) / FADE);
            const d = echo.distance > 0 ? echo.distance / reach : 2;
            return r < d ? 0.07 + 0.32 * fresh * r : r < d + 0.05 ? 1 + 0.7 * fresh : 0;
          });
          g.strokeStyle = panel.ink(0.2);
          g.fillStyle = panel.ink(0.65);
          g.font = `12.5px ${getComputedStyle(document.body).fontFamily}`;
          g.textAlign = 'center';
          for (let i = 1; i <= 4; i++) {
            g.beginPath();
            g.arc(cx, cy, (R * i) / 4, full ? 0 : -Math.PI, full ? 2 * Math.PI : 0);
            g.stroke();
            g.fillText(`${short((reach * i) / 4)}${i === 4 && p.unit ? ` ${p.unit}` : ''}`, cx + (R * i) / 4 - (i === 4 ? 14 : 0), cy + 17);
          }
          if (beam === null) return;
          const a = (beam * Math.PI) / 180;
          g.strokeStyle = panel.ink();
          g.lineWidth = 1.5;
          g.beginPath();
          g.moveTo(cx, cy);
          g.lineTo(cx + Math.cos(a) * R, cy - Math.sin(a) * R);
          g.stroke();
        },
      };
    },

    light(p) {
      const f = follow(p);
      const lamp = el('i', { style: 'width:18px;height:18px;flex:none;border-radius:50%;transition:background .15s,box-shadow .15s' });
      const root = el('div', { role: 'status', style: 'display:flex;align-items:center;gap:11px;min-height:44px' }, lamp, el('span', { style: soft }, p.label));
      return { ...f, root, draw() {
        const limit = number(p.limit, 0);
        const on = f.last !== undefined && (p.when === 'below' ? f.last < limit : p.when === 'equal' ? f.last === limit : f.last > limit);
        const look = on ? 'on' : 'off';
        if (lamp.dataset.is === look) return;
        lamp.dataset.is = look;
        lamp.style.background = on ? 'var(--tint)' : 'var(--lift)';
        lamp.style.boxShadow = on ? '0 0 0 4px color-mix(in srgb, var(--tint) 25%, transparent)' : 'inset 0 0 0 1px var(--line)';
        root.ariaLabel = `${p.label}: ${look}`;
      } };
    },

    button: (p) => ({ root: el('button', { style: 'height:44px;width:100%;font-weight:500', onclick: () => send(p.text) }, p.label) }),

    slider(p) {
      const [low, high] = [number(p.low, 0), number(p.high, 100)];
      const value = el('b', { style: 'width:52px;text-align:right;font-weight:600;font-variant-numeric:tabular-nums' }, String(low));
      const push = slowly((v) => send(p.text.replaceAll('{}', v)));
      const range = el('input', { type: 'range', min: low, max: high, step: high - low <= 2 ? 0.01 : 1, style: 'flex:1', ariaLabel: p.label, oninput: (e) => { value.textContent = e.target.value; push(e.target.value); } });
      range.value = low;
      return { root: el('label', { style: 'display:flex;align-items:center;gap:12px;min-height:44px' }, el('span', { style: `width:90px;${soft}` }, p.label), range, value) };
    },

    switch(p) {
      let on = false;
      const knob = el('i', { style: 'position:absolute;top:3px;left:3px;width:20px;height:20px;border-radius:50%;background:var(--ink);transition:transform .15s' });
      const toggle = el('button', { role: 'switch', ariaLabel: p.label, ariaChecked: 'false', style: 'position:relative;width:46px;height:26px;padding:0;border-radius:13px;flex:none', onclick: () => {
        on = !on;
        toggle.ariaChecked = String(on);
        toggle.style.background = on ? 'var(--tint)' : '';
        knob.style.background = on ? 'var(--card)' : 'var(--ink)';
        knob.style.transform = on ? 'translateX(20px)' : '';
        send(on ? p.on : p.off);
      } }, knob);
      return { root: el('label', { style: 'display:flex;align-items:center;justify-content:space-between;gap:12px;min-height:44px' }, el('span', { style: soft }, p.label), toggle) };
    },
  };
}

const WIDE = ['text', 'chart', 'radar', 'slider'];

/** Puts the pieces on the page. */
export function build(panel, pieces) {
  const make = kinds(panel);
  const cells = pieces.filter((p) => Object.hasOwn(make, p.kind)).map((p) => {
    const cell = make[p.kind](p);
    if (p.wide || WIDE.includes(p.kind)) cell.root.style.gridColumn = '1 / -1';
    return cell;
  });
  panel.root.replaceChildren(panel.el('div', { style: 'height:100%;overflow:auto;scrollbar-width:none;display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));align-content:start;gap:14px 18px' }, ...cells.map((c) => c.root)));
  return {
    take: (readings) => { for (const r of readings) for (const c of cells) c.take?.(r); },
    clear: () => { for (const c of cells) c.clear?.(); },
    draw: (now, dt) => { for (const c of cells) c.draw?.(now, dt); },
  };
}

/** What the file of a finished module calls. */
export function run(panel, pieces) {
  const made = build(panel, pieces);
  panel.on('readings', made.take);
  panel.on('clear', made.clear);
  panel.frame(made.draw);
}
