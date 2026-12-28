# Making a module

The app calls them modules. In the files and the code they are panels.

## Ready ones

**Libraries and boards**, **Modules** has eight examples: Sonar radar, Room monitor, Parking sensor, Plant watering, Colour lamp, Motor control, Joystick and Knob. Choose one to see it move, what to connect to which pin, and its sketch. **Add** makes it yours: **Change** opens it in the module creator, and **Share** saves it as a zip file for somebody else.

The sketches are in [`app/src-tauri/examples-sketches`](../app/src-tauri/examples-sketches). The pins in the lists are for an Uno; the comments at the top of each sketch have those for an ESP32. The sonar radar is for the Uno only.

## Without code

**Libraries and boards**, **Modules**, **Make your own**. Start from a ready one or from the values your board sends, add pieces, and watch the preview. Numbers, gauges, bars, charts, radars and lights show a value by its name. Buttons, sliders and switches send a text to the board; the module asks before the first one. **Change**, under **Libraries and boards**, **Modules**, opens it again.

The result is a panel like those below, in the app's `my-panels` folder. Its `pieces` in `panel.json` are for the module creator. If you change `panel.js` by hand, the creator asks before it replaces your work and keeps it as `panel.before.js`.

## With code

A panel is a folder with two files: `panel.json` says what it is, and `panel.js` draws it. The quickest start is the link **write a module in JavaScript** in the module creator. It makes a folder with a working example, and saving a file there reloads the open panel.

Two finished ones are in [`examples/panels`](../examples/panels): a radar and a plot.

## panel.json

```json
{
  "id": "my-panel",
  "name": "My panel",
  "version": "1.0.0",
  "about": "Shows the newest value as a large number.",
  "inputs": [{ "id": "value", "name": "Value", "matches": ["value", "temp"], "optional": false }],
  "settings": [{ "id": "unit", "name": "Unit", "value": "" }],
  "permissions": []
}
```

| Field | Meaning |
|---|---|
| `id` | Small letters, digits and `-`, starting with a letter, at most 40 characters |
| `inputs` | The values the panel needs. Fields of the data are matched by the names in `matches`, and the user can choose others by hand. Leave it empty to use whatever arrives |
| `settings` | Shown to the user as a number, a text or a switch, depending on the type of `value` |
| `permissions` | `send` to send text to the board, `map` to load map images from openstreetmap.org. The user is asked the first time the panel uses one |

## panel.js

It exports one function, which gets `panel`:

```js
export default function (panel) {
  const number = panel.el('div', {}, '–');
  panel.root.append(number);
  panel.on('readings', (readings) => {
    number.textContent = panel.short(readings.at(-1).in.value);
  });
}
```

### What it hears: `panel.on(name, f)`

| Name | `f` gets |
|---|---|
| `readings` | A list of `{ t, fields, in }`. `t` is in milliseconds and only grows. `fields` holds every value by name, `in` holds the panel's own inputs |
| `text` | The raw text from the board |
| `clear` | Nothing. The board was reset, so forget what came before |
| `settings` | The settings, after a change |
| `connected` | `true` or `false` |

A panel that opens late, or reloads, first gets the recent readings again.

### What it can do

| Call | Effect |
|---|---|
| `panel.send(text)` | Sends to the board, at most 25 times a second. Needs `send` |
| `panel.save({ ... })` | Changes settings. They are kept with the project |
| `await panel.tile(z, x, y)` | A map image. Needs `map` |
| `panel.frame((now, passed) => ...)` | Calls you before every repaint. `now` is on the same clock as `t` |
| `panel.sharp(canvas)` | Clears a canvas and matches it to the screen. Gives `{ g, w, h }`, in CSS pixels |
| `panel.dots(canvas, w, h, level)` | The dithered fill of the app. `level(x, y, w, h)` gives 0 to 1 for a share of tinted dots, up to 2 to mix in white |
| `panel.el(tag, properties, ...children)` | Makes an element. Text is never read as HTML |
| `panel.short(number)` | A number short enough to read |

It can read `panel.settings`, `panel.connected`, `panel.reduced` (the user wants no animation), `panel.tint` and `panel.text` (colours as `[red, green, blue]`) and `panel.ink(alpha)` (the text colour, for a canvas). In CSS, use `var(--tint)` and `rgb(var(--a) / .5)`. Then the panel follows the user's theme.

## What it cannot do

A panel runs in a sandboxed frame of its own. It cannot read files, use the network, keep data outside its settings, open windows, load code from elsewhere, or reach the app. If it stops answering for 4 seconds, the app closes its frame and offers to start it again.

Treat what the board sends as data. Put it on the page with `textContent` or `panel.el`, not `innerHTML`.

## Sharing it

Send the folder, or a zip of it. Others add it under **Libraries and boards**, **Panels**.

An Arduino library can bring a panel too: put it in the folder `extras/panel` of the library. When someone installs the library, the app offers the panel. It never opens by itself.
