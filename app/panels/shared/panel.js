// What a panel can do. See docs/PANELS.md. A panel has no other way to reach the app, the files or the network.

const listeners = {};
const waiting = new Map();
let asked = 0;
const post = (message) => parent.postMessage(message, '*');

/** What the panel was told last. */
export const panel = {
  /** Where the panel draws. */
  root: document.body,
  /** The colour of the project, as [red, green, blue]. */
  tint: [169, 188, 255],
  /** The colour of text and lines, as [red, green, blue]: light on dark themes, dark on the light one. */
  text: [242, 242, 243],
  /** `text` as a CSS colour, as strong as `alpha`. */
  ink: (alpha = 1) => `rgb(${panel.text.join(' ')} / ${alpha})`,
  /** True when the user wants no animation. */
  reduced: false,
  /** True while a board is connected. */
  connected: false,
  /** The panel's settings, as declared in panel.json and changed by the user. */
  settings: {},

  /**
   * Calls `f` when something happens:
   *   'readings'  [{ t, fields, in }]  t is in milliseconds and only grows, `fields` holds every value by its name,
   *                                    `in` holds the inputs declared in panel.json
   *   'text'      the raw text from the board
   *   'clear'     the board was reset: forget what came before
   *   'settings'  the settings changed
   *   'connected' true or false
   */
  on(what, f) {
    (listeners[what] ??= []).push(f);
  },

  /** Sends text to the board. Needs the permission "send"; the user is asked the first time. */
  send(text) {
    post({ do: 'send', text: String(text) });
  },

  /** Changes settings and keeps them with the project. */
  save(settings) {
    Object.assign(panel.settings, settings);
    post({ do: 'save', settings: { ...panel.settings } });
  },

  /** Loads a map tile as an image. Needs the permission "map". */
  tile(z, x, y) {
    return new Promise((done, fail) => {
      waiting.set(++asked, { done, fail });
      post({ do: 'tile', id: asked, z, x, y });
    });
  },

  /** Calls `draw(now, passed)` before every repaint. `now` is on the same clock as `t` of the readings. */
  frame(draw) {
    let last = performance.now();
    const step = (now) => {
      draw(now - shift, Math.min(60, now - last));
      last = now;
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  },

  /** Clears a canvas and makes it as sharp as the screen. Draw in CSS pixels. */
  sharp(canvas) {
    const r = devicePixelRatio || 1;
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    if (canvas.width !== Math.round(w * r) || canvas.height !== Math.round(h * r)) {
      canvas.width = Math.round(w * r);
      canvas.height = Math.round(h * r);
    }
    const g = canvas.getContext('2d');
    g.setTransform(r, 0, 0, r, 0, 0);
    g.clearRect(0, 0, w, h);
    return { g, w, h };
  },

  /**
   * Fills a canvas with dots. `level(x, y, w, h)` gives the density of a cell: 0 to 1 is a share of tinted dots,
   * 1 to 2 mixes in the colour of text. Each dot is 2 pixels wide.
   */
  dots(canvas, width, height, level) {
    const [w, h] = [Math.max(1, Math.ceil(width / 2)), Math.max(1, Math.ceil(height / 2))];
    if (canvas.width !== w || canvas.height !== h || !canvas.pixels) {
      Object.assign(canvas, { width: w, height: h });
      Object.assign(canvas.style, { width: `${w * 2}px`, height: `${h * 2}px`, imageRendering: 'pixelated' });
      canvas.image = canvas.getContext('2d').createImageData(w, h);
      canvas.pixels = new Uint32Array(canvas.image.data.buffer);
    }
    const colour = ([r, g, b]) => ((255 << 24) | (b << 16) | (g << 8) | r) >>> 0;
    const [tint, ink] = [colour(panel.tint), colour(panel.text)];
    for (let y = 0, i = 0; y < h; y++)
      for (let x = 0; x < w; x++, i++) {
        const v = level(x, y, w, h);
        const t = BAYER[(y & 7) * 8 + (x & 7)];
        canvas.pixels[i] = v > 1 ? (v - 1 > t ? ink : tint) : v > t ? tint : 0;
      }
    canvas.getContext('2d').putImageData(canvas.image, 0, 0);
  },

  /** Creates an element: `el('button', { className: 'on', onclick }, 'Text', child)`. Text is never read as HTML. */
  el(tag, props = {}, ...children) {
    const e = Object.assign(document.createElement(tag), props);
    e.append(...children);
    return e;
  },

  /** A number short enough to read. */
  short: (v) => (v === undefined || Number.isNaN(v) ? '–' : String(Number(v.toPrecision(4)))),
};

/** The difference between this page's clock and the one the readings use. */
let shift = 0;

const BAYER = (() => {
  let m = [0];
  for (let n = 1; n < 8; n *= 2)
    m = Array.from({ length: 4 * n * n }, (_, i) => {
      const [x, y] = [i % (2 * n), Math.floor(i / (2 * n))];
      return 4 * m[(y % n) * n + (x % n)] + [0, 2, 3, 1][Number(y >= n) * 2 + Number(x >= n)];
    });
  return m.map((v) => (v + 0.5) / 64);
})();

const tell = (what, value) => listeners[what]?.forEach((f) => f(value));

const heard = {
  state({ tint, look, reduced, connected, settings, now }) {
    if (look) {
      for (const [name, value] of Object.entries(look)) document.documentElement.style.setProperty(name, value);
      panel.text = look['--a'].split(' ').map(Number);
    }
    if (now !== undefined) shift = performance.now() - now;
    if (tint) {
      panel.tint = tint;
      document.documentElement.style.setProperty('--tint', `rgb(${tint})`);
    }
    if (reduced !== undefined) panel.reduced = reduced;
    if (connected !== undefined && connected !== panel.connected) tell('connected', (panel.connected = connected));
    if (settings) {
      panel.settings = settings;
      tell('settings', settings);
    }
  },
  readings: ({ readings }) => tell('readings', readings),
  text: ({ text }) => tell('text', text),
  clear: () => tell('clear'),
  ping: () => post({ do: 'pong' }),
  tile({ id, png, error }) {
    const { done, fail } = waiting.get(id) ?? {};
    waiting.delete(id);
    if (error) fail?.(new Error(error));
    else createImageBitmap(new Blob([png], { type: 'image/png' })).then(done, fail);
  },
};
addEventListener('message', (e) => {
  if (e.source === parent) heard[e.data?.is]?.(e.data);
});
