# Arduino IDE features

Status: **works** (tried on Windows by the owner), **built** (in the app and tested here, not yet tried on Windows or a real board), **not planned**, with the reason.

| Feature | Status | Notes |
|---|---|---|
| Open existing `.ino` sketches and sketchbook folders unchanged | built | |
| Several tabs and files | built | |
| Verify, errors at their line, warning level | built | |
| Board and port selection, every board option menu | built | A board can also be chosen before it is plugged in, to check code for it. The menus come from the installed board support |
| Serial Monitor: speed, line endings, timestamps | built | Also search, filter, pause, recording, replay, and several boards at once |
| Serial Plotter | built | Also radar, gauges, 3D, map, matrix, heatmap, table, controls, and panels of your own |
| Autocomplete, go to definition, find and replace, formatting | built | |
| Preferences and themes | built | Black, graphite and light |
| Upload to Uno | built | Our own uploader, verified |
| Upload to ESP32 | built | Our own uploader, verified |
| Upload to other boards | built, never run | Through `arduino-cli`. No such board was available |
| Examples from boards and libraries | built | Opened as a copy in the sketchbook |
| Library manager, zip libraries, Git libraries | built | Lists what else will be installed before anything is |
| Board manager, extra board addresses | built | |
| Export compiled binary | built | Checked with the real compiler |
| Upload with a programmer, burn bootloader | built, never run | Needs a programmer. Burning asks first |
| Installer | built | Not signed, so Windows warns. It has never been run |
| Step debugging | not yet | Milestone 8, planned separately in the brief |
| Cloud sketch sync | not planned | Left out in the brief |

## Differences

- Preferences that only make sense for the old interface, such as its language and scale, have no equivalent. The app is in English only.
- Settings of `arduino-cli`, such as proxies and folders, are used as they are, but have no page in the app.
