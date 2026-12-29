# Arduino IDE features

Status: **works** (tried on Windows by the owner), **built** (in the app and tested here, not yet tried on Windows or a real board), **not planned**, with the reason.

| Feature | Status | Notes |
|---|---|---|
| Open existing `.ino` sketches and sketchbook folders unchanged | built | |
| Several tabs and files | built | |
| Verify, errors at their line, warning level | built | |
| Board and port selection, every board option menu | built | A board can also be chosen before it is plugged in, to check code for it. The menus come from the installed board support |
| Serial Monitor: speed, line endings, timestamps | built | Also search, filter, pause, recording, replay, and several boards at once |
| Serial Plotter | built | Also radar, gauges, 3D, map, matrix, heatmap, table, controls, and modules of your own, made with or without code |
| Autocomplete, go to definition, find and replace, formatting | built | |
| Preferences and themes | built | Black, graphite and light |
| Upload to Uno | built | Our own uploader, verified |
| Upload to ESP32 | built | Our own uploader, verified |
| Upload to other boards | built, never run | With the tool of the board's package. No such board was available |
| Examples from boards and libraries | built | Opened as a copy in the sketchbook |
| Library manager, zip libraries, Git libraries | built | Lists what else will be installed before anything is |
| Finding missing libraries | built, not in the Arduino IDE | Finds all missing `#include`s of a sketch at once and offers libraries that have them |
| Board manager, extra board addresses | built | 14 makers' lists can be added with one click |
| Export compiled binary | built | Checked with the real compiler |
| Upload with a programmer, burn bootloader | built, never run | Needs a programmer. Burning asks first |
| Installer | built | Not signed, so Windows warns |
| Step debugging | not yet | Milestone 8, planned separately in the brief |
| Cloud sketch sync | not planned | Left out in the brief |

## Beyond the Arduino IDE

| Feature | Status |
|---|---|
| Pin map of the board, with what the sketch uses, warnings and live levels | built, for every board whose installed support describes its pins |
| Module creator: gauges, charts, radar, lights, buttons, sliders and switches without code | built |
| Eight example modules with their sketches, and sharing one's own as a zip file | built |
| Own colours for the window and the code, ready colour sets, any installed font, line spacing | built |
| The line at fault in red, a missing semicolon on its own line, marks at the scroll bar and in the file list, F8 to the next | built |
| Claude and other assistants, which ask before they upload, send or install | built |
| Going back to an earlier upload, pinned projects, crash explanations, memory view | built |

## Differences

- Preferences that only make sense for the old interface, such as its language and scale, have no equivalent. The app is in English only.
- The Arduino IDE's settings file, `arduino-cli.yaml`, with its proxy, folders and board lists, is used as it is, but has no page in the app.
