# Decisions

Newest last. Each says what was chosen, why, and what would change our mind.

1. **Uno uploads predict, write, then read everything back.** The brief's read-first idea is slower whenever a line is added (`PLAN.md` 2.1). Revisit if real-board timing disagrees with the model.
2. **Never pass `build_path` to `arduino-cli`.** It disables the shared core cache (`PLAN.md` 2.3).
3. **Plain Monaco with our own language-server adapter.** `monaco-languageclient` replaces the editor with a VS Code fork.
4. **Svelte 5 for the UI.** The brief left this open. It has no virtual DOM, and panels draw on canvas anyway.
5. **A command-line tool, `benchctl`.** Real-board tests and benchmarks should not wait for the UI.
6. **Slow subscribers lose their oldest data.** The alternative, waiting for them, would let one bad panel stall serial for everyone.
7. **Core engines before the look is picked.** The brief says to stop after each milestone; the owner then asked for the work to continue without stopping. Port handling, parsers and uploaders do not depend on the look, so they go ahead. The UI still waits for the pick.
8. **The look: black, laid out like the Arc browser, with dithering.** The owner's direction after seeing the first three, which are superseded. Tools live in a sidebar, each board is a space, and panels open beside the editor. Dithering carries information: in the radar, tinted space is what the sensor can see, white is an echo, and dark is hidden behind one. Only that mockup is maintained (`docs/mockups/index.html`).
9. **ESP32 uploads are also tested on the real ROM.** Espressif's QEMU runs the chip's own bootloader, which a fake written by us could not stand in for. Two limits: the RAM helper (stub) does not start in QEMU, with `esptool` either, and speeds above 115200 baud are not covered.
10. **Builds run one after another; a running one is not cancelled.** The brief asks for stale builds to be cancelled. Stopping the compiler midway throws away libraries it has already compiled and may leave half-written files, so only background builds still waiting are dropped. Revisit once build times are measured.
11. **One space per sketch, each with its own board, port and tint.** The port opens on Run or when a live view opens, never just because the app is open, so other programs can use it. "Disconnect" frees it.
12. **A live view is offered, not opened.** The first time a format is recognised the app asks ("Open Radar" or "Keep Serial") and remembers the answer for that sketch.
13. **USB chips shared by many boards are asked about.** A CH340 or CP2102 can sit on an Uno clone or an ESP32, so the app does not guess.
14. **Files save themselves, and Ctrl+B hides the sidebar.** Autosave matches Arduino IDE 2. The mockup used Ctrl+S for the sidebar, which would surprise anyone who presses it to save.
15. **`arduino-cli` is not bundled yet.** Superseded by 27. The app uses a copy beside itself, then one on the PATH, then the one inside Arduino IDE 2. Bundling belongs with the installer (Milestone 7).
16. **Board support downloads only after a yes.** The ESP32 board list is added for that run and never written to the user's Arduino settings.
17. **The editor and one panel share the window.** Superseded by 20. Docking, pop-out windows and several panels at once wait for the panel system (Milestone 3).
18. **Arduino's language server runs as a program of its own.** It gives completion, parameter hints, definitions and formatting, and talks to Monaco through about 200 lines of our own. Its license is AGPL-3.0, so it stays a separate, unchanged program.
19. **Pinning writes `sketch.yaml`.** The brief asks for a lockfile. `arduino-cli` already has one, called build profiles: it installs the exact versions beside the user's own and builds without the internet afterwards. Other Arduino tools can read it.
20. **Views stack beside the editor.** Each can be resized, closed or moved to a window of its own, and Serial stays at the bottom. The arrangement is saved for each sketch. Free docking to every edge was left out: three live views already fill an ordinary screen.
21. **A panel is a web page in a locked frame.** It gets an origin of its own, may load nothing but its own files, and speaks to the app only through messages. A test panel tries the app's interface, the network, images, storage, the page around it, new windows and `eval`; all are refused. On Windows, Tauri puts its scripts into every frame, so `start.js` also removes them before the panel's code runs.
22. **Panels get a process of their own on Windows.** WebView2 is started with `--site-per-process`. Without it, a panel in an endless loop froze the whole window in Chromium; with it, the window carries on and closes the panel after 4 seconds. On Linux the panel and the window share a process, so there an endless loop still blocks.
23. **The assistant server is the app itself.** An assistant starts `BenchIDE --mcp`, which passes calls to the running app over a local connection with a secret that changes each time. Uploading, sending and installing each ask in the app's window. Pressing Enter by accident refuses.
24. **Live pin levels need a line in the sketch.** `bench_pins.h` is added only after a yes, says what it is, and prints one line at most ten times a second. The app hides those lines from Serial and from the panels.
25. **`espflash` is copied into `vendor`, with one change.** It waited 6 seconds for an answer that a classic ESP32 had already given. A test against the chip's real ROM went from 6.5 to 0.9 seconds. The copy goes away once a release has the fix.
26. **Burning a bootloader takes a separate question** that says it erases the chip and sets its fuses. Nothing else in the app does either.
27. **The installer brings `arduino-cli`, the language server and `clangd`.** They are Arduino's own files, checked by their SHA-256 (`tools/installer.mjs`), so nothing else has to be installed. It costs 26 MB of the 46 MB download. Their sources are linked in `THIRD-PARTY.md`.
28. **The installer is not signed.** Windows will warn about an unknown publisher. Signing needs a certificate in the owner's name.
29. **Decision 10 stands: running builds are not cancelled.** Measured, a small change takes 0.2 to 0.4 seconds on an Uno and 5 to 9 on an ESP32. Only the first ESP32 build of a large sketch, about 30 seconds, is worth stopping, and stopping it would throw away the libraries that make the next one fast.
30. **A board can be chosen before it is plugged in.** The picker listed only what was connected, so without a board it offered only the simulator, and code could not be checked for an ESP32. Run then compiles, uploads nothing and says so. Plugging in a board of the chosen kind switches to it.
