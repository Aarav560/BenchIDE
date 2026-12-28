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

`npm run installer` makes the installer. It downloads Arduino's tools once and checks them.

## Tried on Windows

An earlier build, by the owner: the window and the simulated board work. Everything added since then has only run on Linux and in Chromium.

## Replacing `arduino-cli`

| Stage | State |
|---|---|
| 1. Building sketches | Done. `arduino-cli` steps in if a package needs something we do not know |
| 2. Boards and libraries: lists, search, download, install, remove | Not started |
| 3. Pinned projects | Not started |
| 4. Uploads with programmers, bootloaders and other boards | Not started |
| 5. Code suggestions without Arduino's language server | Not started |
| 6. Leaving `arduino-cli` out of the installer | After all of these |

Stage 1 was compared program by program, byte for byte. For the ESP32, the hash of the debug file and the checksums over it are left out of the comparison: they hold folder names, and differ between two runs of `arduino-cli` too.

| Board | The same | Different | Fail in both |
|---|---|---|---|
| Uno, Mega 1280, Leonardo | 63 | 0 | 0 |
| ATmega328 with MiniCore | 13 | 0 | 0 |
| Nano Every (megaAVR) | 13 | 0 | 0 |
| ESP32 and ESP32-S3 | 21 | 0 | 8 |
| ESP8266 (NodeMCU) | 11 | 0 | 2 |

The sketches are the app's own and the examples of each package. Those that fail in both need another chip, a menu choice or a library that is not there. Arduino's Windows compiler, under Wine, made the same programs as on Linux for six Uno sketches. Boards with an ARM chip were not tried: their packages could not be downloaded here.

## Tested here

| Part | How |
|---|---|
| The window | The real app on Linux (`app/tests/window.mjs`), and Chromium with a scripted backend (`app/tests/flows.mjs`) |
| 60 frames a second with radar, plot and Serial live while typing | Measured in Chromium, which WebView2 is built on: median and 95% 16.7 ms |
| Completion, parameter hints, formatting | The real language server in the real window |
| Compiling, exporting | Real compilers, and our engine's own tests for the Uno (also as a Windows program under Wine) and the ESP32 |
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
| Uno uploader | A fake Optiboot with lost bytes, noise, a wrong chip, worn flash and a board flashed by another program |
| ESP32 uploader | The real ESP32 ROM in QEMU, without the fast helper, at 115200 baud |

## Not tested

- **No real board has been used.** That covers uploading, resetting, unplugging, crashes from a real chip, live pin levels, programmers and bootloaders.
- **The installer has only been unpacked, never run**, and the language tools have not run on Windows.
- Installing libraries and boards from inside the app: the screens with a scripted backend, and only parts of the service behind them for real.
- Drawn pin layouts against real boards.
- Map images: openstreetmap.org could not be reached from here.
- Views in a window of their own: in Chromium, not in the real app.
- The `arduino-cli` upload for boards other than Uno and ESP32.

## Known problems

- ESP32 crashes on RISC-V chips (C3, C6, H2) cannot be decoded fully, because they print no call list. The app says so and shows the line it stopped at.
- **The Linux window draws about 30 frames a second** here, with software rendering.
- On Linux, a panel in an endless loop still blocks the window.
- The app is in English only.

## Next

1. The owner's run of the installer on Windows, then of [HARDWARE.md](HARDWARE.md).
2. The upload timings for [BENCHMARKS.md](BENCHMARKS.md), which need the boards.
3. Step debugging (Milestone 8), which the brief plans separately.
