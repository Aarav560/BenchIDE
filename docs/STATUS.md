# Status

Milestone 1 is built and waits for a run on Windows. The upload engines of Milestone 2 are connected to it.

## How to try it

On Windows, with [Node 22](https://nodejs.org) and [Rust](https://rustup.rs) (which also asks for the Visual Studio C++ build tools):

```bash
cd app
npm install
npx tauri dev
```

Press **Run**. With no board connected, the app uses a simulated Uno that plays a radar demo.

Compiling needs `arduino-cli`. Arduino IDE 2 includes one, or run `winget install ArduinoSA.CLI`.

For real boards, follow [HARDWARE.md](HARDWARE.md).

## Works, with tests

| Part | How it was tested |
|---|---|
| The window: editor, sidebar, Run, radar, plot, serial, pins, command bar | The real app on Linux (`app/tests/window.mjs`), and in Chromium with a scripted backend (`app/tests/flows.mjs`) |
| Compiling, with errors shown at their line | Real compiler: Uno through the app, ESP32 through the build service only |
| Serial formats, port manager, simulated port | Unit tests and virtual ports |
| Uno uploader | A fake Optiboot with lost bytes, noise, a wrong chip, worn flash and a board flashed by another program |
| ESP32 uploader | The real ESP32 ROM in QEMU, without the stub, at 115200 baud |
| Going back to an earlier upload | Unit tests; its screen with a scripted backend |

## Not tested

- **Nothing has run on Windows.** The app compiles for Windows from Linux; that program has never been started.
- **No real board has been used.**
- Finding `arduino-cli` inside Arduino IDE 2: the folder comes from users' logs, and the versions it ships have not been tried with this app.
- Installing board support from inside the app: only its screen, with a scripted backend.
- The `arduino-cli` upload fallback has never run.

## Known problems

- **ESP32 connections waste about 6 seconds.** `espflash` 4.7.0 asks a classic ESP32 a question its ROM rejects within 1 ms, does not recognise the rejection, and waits 3 seconds, twice. `esptool` handles it. Seen in QEMU with the real ROM, so real chips should behave the same. It needs a patch to `espflash`.
- **The Linux window draws about 36 frames a second** here, with software rendering. Chromium, which WebView2 on Windows is built on, holds 60 in the same container.

## Missing from Milestone 1

Autocomplete, go to definition, formatting, board option menus, choosing the compiler warning level, serial timestamps, choosing the baud rate by hand, preferences. [PARITY.md](PARITY.md) lists every feature.

## Next

1. The owner's run on Windows, then on the real boards.
2. The rest of Milestone 1.
3. The `espflash` fix and measured benchmarks (Milestone 2).
