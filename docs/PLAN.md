# Technical plan

Written for Milestone 0 on 27 December 2026. Versions and source code were checked that day, not recalled. Where something could not be checked it says so.

## 1. What needs a decision

| # | Question | Recommendation |
|---|---|---|
| 1 | Which of the three looks? | See section 9. No real UI is built until one is picked. |
| 2 | May Run open the radar by itself the first time? The brief wants this in section 2 and forbids it in section 6. | Yes, if the Run menu shows "After upload, opens Radar" *before* the press. The press is then the consent. A panel guessed only from live data still asks. |
| 3 | Is a Windows build made by GitHub Actions acceptable? | Yes. WebView2, COM ports and the installer can only be tested on Windows. |

## 2. Where the brief is wrong or risky

### Wrong

**2.1 "Read flash, then write only changed pages" is slower for the most common edit.**
Adding one line moves all code after it, so most pages change even though the edit is tiny. Measured with avr-gcc 7.3 and the 1.8.6 AVR core by `tools/experiments/uno_page_diff.py`. The page counts are real builds; the times are a model (bytes at 115200 baud plus 4.5 ms per page write) and leave out reset, sync and USB latency.

| Sketch | Edit | Size | Pages | Changed | Full write + verify | Read, compare, write | Predict, write, read all |
|---|---|---:|---:|---:|---:|---:|---:|
| Blink | change a delay value | 932 B | 8 | 7 (88%) | 0.23 s | 0.30 s (+30%) | 0.22 s (-7%) |
| Blink | add one line | 944 B | 8 | 8 (100%) | 0.23 s | 0.33 s (+42%) | 0.23 s (+0%) |
| Radar | change a delay value | 3454 B | 27 | 1 (4%) | 0.78 s | 0.36 s (-54%) | 0.35 s (-56%) |
| Radar | add one line | 3494 B | 28 | 25 (89%) | 0.81 s | 1.07 s (+32%) | 0.76 s (-6%) |
| Large | change a delay value | 9844 B | 77 | 1 (1%) | 2.23 s | 0.97 s (-56%) | 0.96 s (-57%) |
| Large | add one line | 9882 B | 78 | 74 (95%) | 2.26 s | 3.10 s (+37%) | 2.19 s (-3%) |

The "Radar" sketch stands in for the tutorial: same output format, but a hand-written servo pulse, because the Servo library is not part of the core.

*Replacement: predict, write, read everything back.* Compare the new image with the last image we uploaded, only to **guess** which pages to write. Write those. Read back the **whole** image. Rewrite any page that does not match, and read it again. The cached copy is never trusted: if another program flashed the board, the read-back finds it. With a correct guess it is never slower than a full write plus verify. With no cached copy it *is* a full write plus verify.

**2.2 `esptool --diff-with` does not check the board first.**
The brief asks us to copy it and also to confirm the flash contents beforehand. In esptool 5.7.0 (`cmds.py`, "assume previous binary in flash, reflash only changed sectors (no pre-flash MD5)") it writes the changed sectors, verifies afterwards, and rewrites the whole file if that fails. We can do better cheaply: the chip can compute an MD5 of any flash region itself, so we can ask it which regions differ and trust no cached copy at all. How long that takes per sector must be measured on the real board.

**2.3 "A persistent build folder per project" switches off the shared core cache.**
Since `arduino-cli` 1.0.4, passing `build_path` makes the CLI ignore its global cache and rebuild the core inside that folder (`service_compile.go`, `if buildPath == nil`). For ESP32 that is minutes, per project. If we pass no path, the CLI already keeps a persistent folder per sketch *and* shares cores. So: never pass `build_path`; tune the cache lifetime instead.

### Contradictory

**2.4 No network for extensions, but a GPS map panel.** Map tiles come from the internet. The host will fetch tiles through a separate permission; the panel itself stays offline.

**2.5 A per-session token, but Claude Code stores its MCP settings.** The user would have to paste a new token each launch. We will ship a small `benchide-mcp` program that Claude Code starts over stdio. It reads the current token from a file only this Windows user can read.

### Risky

| Risk | Why it matters | What we do |
|---|---|---|
| **`angle,distance.` with decimals** | In `90,12.5.` the full stop is both decimal point and terminator. | Three states: whole numbers, decimals, unclear. If unclear, ask for a mapping. Never guess silently. |
| **Baud rate** | Wrong baud looks like broken data. The user must not have to set it. | Read `Serial.begin(...)` from the sketch; let the user override. |
| **Opening the port resets the Uno** | DTR is wired to reset, so every reconnect restarts the sketch. | Keep one handle open for the whole session, upload included. |
| **Clone boards** | A CH340 chip reports the same USB ID on an Uno, a Nano and many ESP32 boards. | Never identify a board by USB ID alone. Ask the bootloader. |
| **Extension panels freezing the editor** | A sandboxed iframe may share the main thread in WebView2. Not confirmed either way. | Spike at the start of Milestone 3: an endless loop in a panel while typing. If it stalls, extension code moves to a worker. |
| **Sandbox leaks** | `sandbox` alone does not stop network access; a frame can also navigate itself to leak data. | Opaque origin, strict CSP inside the frame, `frame-src` limits in the host, and a test that tries each escape. Tauri had an iframe bypass before 2.0 (CVE-2024-35222), so the test also calls Tauri from inside a panel. |
| **Popped-out panels** | An iframe cannot move between windows without reloading. | Panels must rebuild from a replayed buffer. This goes into the panel API from day one. |
| **Windows Defender** | It scans each file the compiler writes and can dominate build time. | Measure with and without an exclusion. Only ever suggest one; never add it. |
| **Language server** | It has no release on the Go module proxy, only dated commits. | Pin a commit, build it ourselves, treat it as replaceable. |
| **GPIO warnings on the wrong ESP32** | Strapping and flash pins differ per variant. | Pin tables keyed by detected chip; no warnings until the chip is known. |
| **Unsigned installer** | SmartScreen warns every user. | Milestone 7: decide on a signing certificate. This one costs money. |
| **ESP32 backtraces** | RISC-V variants (C3, C6, H2) print a stack dump, not a backtrace. | Support Xtensa first and say so when it cannot decode. |

## 3. Dependency check

| Area | Choice | Version | Licence | Finding |
|---|---|---|---|---|
| Shell | `tauri` | 2.13.1 | MIT/Apache-2.0 | Needs Rust 1.95. |
| Editor | `monaco-editor` | 0.58.0 | MIT | The older AMD build is unsupported since 0.56. Use the ESM build with Vite. |
| Editor to language server | our own small adapter | - | - | `monaco-languageclient` 11.1.0 replaces Monaco with a VS Code fork and about 30 packages. Too heavy, and it pulls towards the VS Code look we were told to avoid. |
| Code intelligence | `arduino-language-server` | commit `d9beb926f939`, 16 Nov 2026 | **AGPL-3.0** | Run as a separate program. We must offer its source when we ship it. Shares our CLI daemon through `-cli-daemon-addr`. |
| Build | `arduino-cli` | 1.6.1 | GPL-3.0 | gRPC v1. `source_override` compiles unsaved text, so background builds need no temp files. `CompileDiagnostic` gives file, line and column. |
| gRPC | `tonic` / `prost` | 0.14.11 / 0.14.6 | MIT / Apache-2.0 | - |
| Serial | `serialport` | 4.10.1 | MPL-2.0 | Compatible with GPL-3.0. |
| ESP32 | `espflash` | 4.7.0 | MIT/Apache-2.0 | See section 5. Use with `default-features = false, features = ["serialport"]`; the default pulls in a CLI and an update checker. |
| Crash decoding | `addr2line` | 0.27.1 | MIT/Apache-2.0 | Reads DWARF from any CPU. |
| MCP | `rmcp` | 3.17.0 | Apache-2.0 | Official Rust SDK. |
| Docking | `dockview-core` | 8.11.1 | MIT | No framework needed. Its spring behaviour needs a spike. |
| UI | `svelte` | 5.63.0 | MIT | Compiles away; no virtual DOM on the hot path. |
| Tooling | `vite`, `typescript`, `vitest` | 8.4.6, 7.1.2, 5.1.2 | MIT/Apache-2.0 | - |

Not checked: real compile times and the ESP32 core, because `downloads.arduino.cc` is blocked from the machine used for this check.

**Signing in to Claude (for Milestone 8).** Anthropic's current documentation says third-party apps may not offer claude.ai login or use a person's plan limits without prior approval; they should use API keys. So in-app chat would need the user's own API key, or approval from Anthropic. The MCP route in Milestone 5 is unaffected, because there the user runs Claude Code itself. Sources: [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview), [Legal and compliance](https://code.claude.com/docs/en/legal-and-compliance).

## 4. Uno uploader

From the Optiboot 4.4 source that ships with the AVR core:

- 115200 baud. The bootloader gives up after 1 s without a valid command, so sync must start quickly after reset.
- `STK_READ_PAGE` returns flash. EEPROM is not supported, and `STK_UNIVERSAL` is ignored and answers 0.
- Flash 0x0000 to 0x7DFF is ours (32,256 bytes). The bootloader starts at 0x7E00. Any image that reaches it is refused before the port is opened.
- There is no chip erase. A page is erased when it is written, so old code past the end of a shorter image stays. That is harmless, and `avrdude` behaves the same way.

Order: reset by DTR, sync, read signature (must be 1E 95 0F), predict, write, read back all, repair, leave.

## 5. ESP32 uploader

What `espflash` 4.7.0 already does (`flash_target/esp32.rs`): compares an MD5 of each segment and skips it when equal, compresses when that helps, verifies after writing. A segment is a whole file such as the app, so one changed byte rewrites the entire app.

What we add:

1. Split each file into 4 KB sectors and ask the chip for MD5s, starting with the whole region and halving only the parts that differ. Few round trips when little changed.
2. Join neighbouring changed sectors into runs, and hand each run to `write_bins_to_flash`, which compresses and verifies it.
3. MD5 the whole file at the end. If it does not match, write it all.
4. Fall back to a full write when most sectors differ.
5. Start at 921600 baud, step down on errors, and remember the working rate per board.

File offsets (bootloader, partition table, app) come from the build's own upload properties, never from constants: the bootloader is at 0x1000 on the original ESP32 and elsewhere on others.

## 6. Modules

```
crates/
  bench-stream    parsers and format detection             no I/O
  bench-ports     port manager, real and simulated ports   owns every serial handle
  bench-upload    Uploader trait; Uno, ESP32, CLI          borrows a port
  bench-build     arduino-cli daemon client                Milestone 1
  bench-packages  search, cache, lockfile                  Milestone 4
  bench-mcp       MCP server                               Milestone 5
  benchctl        command line: the same services without a window, and the benchmarks
app/              Tauri shell and UI                       after a look is picked
```

`benchctl` is an addition to the brief. It lets the uploader and port manager be tested on real boards before any UI exists, and it hosts the benchmark command.

**How the port is shared.** One thread per open port owns the handle. Subscribers get numbered chunks through bounded queues. A slow subscriber loses its *oldest* data and is told how much; it can never slow the reader. `borrow()` hands the raw port to the uploader in a guard; dropping the guard, on success, error or panic, returns the port and restores its baud rate.

## 7. Testing

| Layer | How |
|---|---|
| Parsers | Unit tests, plus random bytes: nothing may panic, and results must not depend on how the data was split into chunks. |
| Port manager | Simulated port: broadcast, slow reader, unplug, borrow and return on failure. |
| Uno uploader | A fake Optiboot written from the 4.4 source, with faults: lost bytes, noise, wrong chip, stuck page, a board flashed by another program. |
| ESP32 uploader | Planning logic against a fake flash. The protocol itself is `espflash`'s. |
| Real boards | Exact steps in `docs/HARDWARE.md`. Nothing is marked passed until it ran there. |

## 8. Milestones, adjusted

The order in the brief stands. Two changes: the uploaders come before the UI because they do not depend on the look, and each risky idea starts with a short spike (WebView2 iframe isolation, docking springs, daemon behaviour on Windows).

## 9. The three looks

**Superseded:** the owner chose a fourth direction, see decision 8 in `DECISIONS.md`. The comparison below is kept for the record; its pages are `faceplate.html`, `strip-chart.html` and `solder-mask.html`.

All three run the same simulated board, so only the design differs. Upload timings in the mockups are invented.

| | Faceplate | Strip chart | Solder mask |
|---|---|---|---|
| Idea | The front of a bench instrument | Ink on chart paper | The app is a circuit board |
| Best at | Familiar and calm; clearest radar | Seeing *when* things happened; drag the paper to rewind the radar | Seeing *what connects to what* |
| Costs | Fixed display area limits three panels at once | White only; a dark version needs its own design | Traces get crowded on big sketches; hardest to build |
| Run becomes | The lit display | A sheet drawn in by the pen | A signal along the copper, then the panel |

**Recommendation: Strip chart.** Its time line is a feature, not a decoration. Build, upload, crash and sensor data on one axis is exactly what the debugging loop in section 10 of the brief needs, and no other Arduino tool has it. The code-to-pin traces from Solder mask could join it later in the pin map.
