// A panel is one function. Save this file and the open panel reloads.
// Everything it can use is explained in docs/PANELS.md.
export default function (panel) {
  const number = panel.el('div', { style: 'font-size: 72px; font-weight: 600' }, '–');
  panel.root.append(number);

  panel.on('readings', (readings) => {
    const { value } = readings.at(-1).in;
    number.textContent = panel.short(value) + panel.settings.unit;
  });
}
