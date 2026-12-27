// Each control sends its text with {} replaced by its value, and a new line.
const START = [
  { kind: 'button', name: 'On', text: '1' }, { kind: 'button', name: 'Off', text: '0' },
  { kind: 'slider', name: 'Speed', text: 'speed {}', min: 0, max: 255 },
];
export default function (panel) {
  const { el } = panel;
  let editing = false;
  const read = () => { try { return JSON.parse(panel.settings.list) ?? START; } catch { return START; } };
  let list = START;
  const box = el('div', { style: 'height:100%;overflow:auto;scrollbar-width:none;display:flex;flex-direction:column;gap:10px' });
  panel.root.append(box);
  const send = (c, value) => panel.send(`${c.text.replaceAll('{}', value)}\n`);
  const keep = () => panel.save({ list: JSON.stringify(list) });

  /** Follows the hand, but at most twenty times a second, and always sends the last value. */
  function slowly(f) {
    let timer = 0, next;
    return (v) => {
      next = v;
      timer ||= setTimeout(() => { timer = 0; f(next); }, 50);
    };
  }

  function control(c) {
    if (c.kind === 'button') return el('button', { style: 'height:44px;flex:1 0 110px;font-weight:500', onclick: () => send(c, '') }, c.name);
    const label = el('span', { style: 'width:90px;overflow:hidden;text-overflow:ellipsis;color:var(--soft)' }, c.name);
    if (c.kind === 'slider') {
      const value = el('b', { style: 'width:44px;text-align:right;font-weight:500;font-variant-numeric:tabular-nums' }, String(c.min));
      const push = slowly((v) => send(c, v));
      const range = el('input', { type: 'range', min: c.min, max: c.max, value: c.min, style: 'flex:1', ariaLabel: c.name, oninput: (e) => { value.textContent = e.target.value; push(e.target.value); } });
      return el('label', { style: 'display:flex;align-items:center;gap:12px;flex:1 0 100%' }, label, range, value);
    }
    const input = el('input', { style: 'flex:1', ariaLabel: c.name });
    return el('form', { style: 'display:flex;align-items:center;gap:12px;flex:1 0 100%', onsubmit: (e) => { e.preventDefault(); send(c, input.value); input.value = ''; } }, label, input, el('button', {}, 'Send'));
  }

  function editor(c) {
    const field = (key, width, name) => el('input', { value: c[key] ?? '', placeholder: name, ariaLabel: name, style: `width:${width}`, onchange: (e) => { c[key] = ['min', 'max'].includes(key) ? Number(e.target.value) || 0 : e.target.value; keep(); } });
    return el('div', { style: 'display:flex;gap:6px;align-items:center' }, field('name', '110px', 'Name'), field('text', '1px;flex:1', 'Text to send, {} is the value'),
      ...(c.kind === 'slider' ? [field('min', '64px', 'From'), field('max', '64px', 'To')] : []),
      el('button', { ariaLabel: `Remove ${c.name}`, onclick: () => { list = list.filter((o) => o !== c); keep(); draw(); } }, '×'));
  }

  function draw() {
    const add = (kind, name, more) => el('button', { onclick: () => { list = [...list, { kind, name, ...more }]; keep(); draw(); } }, `Add ${name.toLowerCase()}`);
    const items = editing ? list.map(editor) : [el('div', { style: 'display:flex;flex-wrap:wrap;gap:10px' }, ...list.map(control))];
    box.replaceChildren(...items, el('div', { style: 'display:flex;flex-wrap:wrap;gap:6px;margin-top:6px' },
      ...(editing ? [add('button', 'Button', { text: 'go' }), add('slider', 'Slider', { text: 'value {}', min: 0, max: 100 }), add('text', 'Text', { text: '{}' })] : []),
      el('button', { onclick: () => { editing = !editing; draw(); } }, editing ? 'Done' : 'Change the controls')));
  }
  panel.on('settings', () => { if (!editing) { list = read(); draw(); } });
  draw();
}
