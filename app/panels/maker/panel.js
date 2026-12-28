// The preview in the module creator. It draws the pieces from its settings, with made-up values until a board sends some.
import { build } from '/shared/pieces.js';

const n = (v, other) => (v === '' || v === undefined || Number.isNaN(Number(v)) ? other : Number(v));

/** Values that move through the whole range of each piece. */
function pretend(pieces, t) {
  const values = {};
  pieces.forEach((p, i) => {
    const wave = 0.5 + 0.42 * Math.sin(t / (1400 + 300 * i) + i);
    if (p.kind === 'radar') {
      const [low, high] = [n(p.low, 0), n(p.high, 180)];
      const turn = (t / 3500) % 2;
      const at = high - low > 180 ? (turn % 1) : turn < 1 ? turn : 2 - turn;
      values[p.field] = low + at * (high - low);
      values[p.field2] = n(p.reach, 100) * (0.55 + 0.25 * Math.sin(at * 9) + 0.08 * Math.sin(at * 41));
    } else if (p.kind === 'light') values[p.field] ??= n(p.limit, 0) + (wave > 0.5 ? 1 : -1);
    else if (p.field) values[p.field] ??= Number((n(p.low, 0) + wave * (n(p.high, 100) - n(p.low, 0))).toPrecision(4));
  });
  return values;
}

export default function (panel) {
  let pieces = [], made = null, was = '', last = 0;
  let seen = [];
  panel.on('settings', ({ pieces: text }) => {
    if (text === was) return;
    was = text;
    pieces = JSON.parse(text);
    made = build(panel, pieces);
    made.take(seen);
  });
  const take = (readings) => { seen = [...seen, ...readings].slice(-2000); made?.take(readings); };
  panel.on('readings', take);
  panel.on('clear', () => { seen = []; made?.clear(); });
  panel.frame((now, dt) => {
    if (panel.settings.pretend && now - last > 30) {
      last = now;
      take([{ t: now, fields: {}, in: pretend(pieces, now) }]);
    }
    made?.draw(now, dt);
  });
}
