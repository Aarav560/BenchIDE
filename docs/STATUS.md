# Status

Milestones 1 and 3 to 7 are built. Milestone 2 is built too, but its last step is missing: uploads and timings on real boards.

## How to try it

Run the installer. Windows says the publisher is unknown, because the installer is not signed: choose **More info**, **Run anyway**. With no board connected, the app uses a simulated Uno that plays a radar demo.

For real boards, follow [HARDWARE.md](HARDWARE.md).

## How to build it

On Windows, with [Node 22](https://nodejs.org) and [Rust](https://rustup.rs) (which also asks for the Visual Studio C++ build tools):

```bash
cd app
npm install
npx tauri dev
```

`npm run installer` makes the installer. It downloads `clangd` once and checks it.

## Tried on Windows

An earlier build, by the owner: the window and the simulated board work. Everything added since then has only run on Linux and in Chromium, apart from what follows.

## First report from a real Arduino

The owner uploaded with version 0.6.0 or earlier: the first upload worked, and every later one failed with a message that blamed the cable, also with another cable and port.

The message and its persistence match a fault in the uploader, described in decision 63. Against the Uno's real bootloader program in our emulator, the old timing failed in all 168 uploads and the new one worked at the first try in all 336, over slow and fast USB, slow and fast starts, with and without blinking, and with a sketch that prints all the time. **Not explained:** why the first upload worked, since in the emulator it fails too. **Not confirmed:** the cure on the real board. If it still fails, **Show details** beside the message says at which step.

## Missing libraries

When a sketch includes a file that no installed library has, **Find the library** appears beside the message and on the red line. The page behind it lists the libraries that have the file, with the best one chosen if it is clear which is meant. Nothing is installed before the button is pressed; then the build goes on. **Find missing libraries** in the command bar and **Scan this sketch** in the library list do the same without waiting for a failed Run.

Arduino's list names no headers for half of the libraries. `tools/headers.py` read them from the archives of all libraries on 29 December 2026. A library that is newer than that and whose author names no headers is found by its name only.

## Replacing `arduino-cli`

Done with version 0.5.0. The app neither contains nor starts `arduino-cli` or Arduino's language server. The compilers and upload tools of each board still come with its package, and `clangd` still reads the code for suggestions.

| Part | Compared with `arduino-cli` 1.6.1 and `arduino-language-server` 0.7.7 |
|---|---|
| Building sketches | The table below |
| Boards and libraries: lists, menus, search, dependencies | 405 answers the same. One differs: `arduino-cli` refuses a damaged ESP8266 entry that we can read |
| Installing boards and libraries | 8 installations, file by file the same |
| Pinned projects | The same program, also without the internet |
| Upload commands, with and without a programmer, and bootloaders | 410 the same, and 13 refused by both, over 10 packages. The tools were stand-ins that wrote down their orders, so nothing was uploaded |
| Suggestions | The same names after `text.`, `Wire.` and two half words on the Uno, Uno R4, Pico, ESP32 and ESP8266. The first list came in 0.1 to 1.4 seconds, against 0.7 to 3.2 |

As Windows programs, under Wine: unpacking and installing the Uno's package, compiling, and suggestions. The download itself could not be tried there, because Wine lacks a part of Windows' certificate check.

Builds were compared program by program, byte for byte. For the ESP32, the hash of the debug file and the checksums over it are left out of the comparison: they hold folder names, and differ between two runs of `arduino-cli` too.

| Board | The same | Different | Fail in both |
|---|---|---|---|
| Uno, Mega 1280, Leonardo | 63 | 0 | 0 |
| ATmega328 with MiniCore | 13 | 0 | 0 |
| Nano Every (megaAVR) | 13 | 0 | 0 |
| ESP32 and ESP32-S3 | 21 | 0 | 8 |
| ESP8266 (NodeMCU) | 11 | 0 | 2 |

The sketches are the app's own and the examples of each package. Those that fail in both need another chip, a menu choice or a library that is not there. Arduino's Windows compiler, under Wine, made the same programs as on Linux for six Uno sketches. Two sketches for each board with an ARM chip (Uno R4, Zero, Due, Pico, Nano 33 BLE and others) were the same too.

## Tested here

| Part | How |
|---|---|
| The window | The real app on Linux (`app/tests/window.mjs`), and Chromium with a scripted backend (`app/tests/flows.mjs`) |
| 60 frames a second with radar, plot and Serial live while typing | Measured in Chromium, which WebView2 is built on: median and 95% 16.7 ms |
| Completion, parameter hints, formatting | The real `clangd` in the real window |
| Compiling, exporting | Real compilers, and our engine's own tests for the Uno (also as a Windows program under Wine) and the ESP32 |
| Missing libraries | The real Linux window: a sketch without NewPing and ezButton, both found, downloaded and compiled by one press. The offers for 40 common headers were read through by hand |
| Licences | 340 parts, each with its text; read in the real list and in Chromium |
| Pinned projects build without the internet | Real compiler, with the network cut off |
| Panels cannot reach the app, the network or the page; an endless loop is stopped | A hostile panel, in Chromium. In the real Linux window, without the loop |
| Pin maps | Read from 57 real board packages: 886 of 919 boards. The drawn boards are checked pin by pin against their packages |
| The module creator | Real window and real files; the pieces in Chromium |
| The example modules | Real window and real files; all eight sketches compile for the Uno, and all but the radar for the ESP32. Never with real sensors |
| The red line and the missing semicolon | Real window with the real Uno compiler; the ESP32 compiler's messages were looked at |
| Own colours and fonts | Chromium and the real Linux window. Which fonts a Windows computer offers was not seen |
| Installing and uninstalling | The real installer in Wine: keeping the data, deleting it, a copy that fails, and an update. All were silent runs, so the uninstaller's windows were not seen |
| Connecting Claude Desktop | Its settings file, with unit tests. Never with a real Claude Desktop |
| The assistant | The real app and its real `--mcp` program, up to a refused upload |
| Crash explanations, memory view | Real ESP32 and Uno programs |
| Serial formats, port manager | Unit tests and virtual ports |
| Tools of a board's package | A stand-in tool: its orders, its errors, the port closed and opened again, and nothing erased unless a bootloader can follow |
| Uno uploader | A fake Optiboot with lost bytes, noise, a wrong chip, worn flash and a board flashed by another program |
| ESP32 uploader | The real ESP32 ROM in QEMU, without the fast helper, at 115200 baud |

## Not tested

- **No real board has been used.** That covers uploading, resetting, unplugging, crashes from a real chip, live pin levels, programmers and bootloaders.
- **Version 0.7.0 has not run on a real Windows.** The installer and its uninstaller ran in Wine only.
- Installing boards, and libraries from the library list, by clicking in the app: the screens ran with a scripted backend, and the code behind them on its own.
- Drawn pin layouts against real boards.
- Map images: openstreetmap.org could not be reached from here.
- Views in a window of their own: in Chromium, not in the real app.
- Uploads to boards other than Uno and ESP32. Restarting a Leonardo or a Nano 33 into its bootloader was tested against made-up lists of ports only.

## Known problems

- ESP32 crashes on RISC-V chips (C3, C6, H2) cannot be decoded fully, because they print no call list. The app says so and shows the line it stopped at.
- **The Linux window draws about 30 frames a second** here, with software rendering.
- On Linux, a panel in an endless loop still blocks the window.
- The app is in English only.

## Next

1. The owner's run of the installer on Windows, then of [HARDWARE.md](HARDWARE.md).
2. The upload timings for [BENCHMARKS.md](BENCHMARKS.md), which need the boards.
3. Step debugging (Milestone 8): planned in [DEBUGGING.md](DEBUGGING.md), waiting for the owner's go-ahead.
