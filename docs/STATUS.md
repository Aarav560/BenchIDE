# Status

## Works, with tests

- **Serial parsers** (`bench-stream`): radar with and without decimals, CSV, `label:value` and JSON lines; format detection; baud rate read from the sketch.
- **Port manager** (`bench-ports`): one owner per port, many listeners, borrowing for uploads, recordings, a simulated port.
- **Uno uploader** (`bench-upload`): tested on a fake Optiboot with lost bytes, noise, a wrong chip, worn flash and a board flashed by another program.
- **ESP32 uploader** (`bench-upload`): planning tested on fake flash; four uploads tested on the real ESP32 ROM in QEMU, without the stub, at 115200 baud.
- **Build history**: the last twenty uploads.

No real board has been used yet. `arduino-cli` upload fallback is written but has never run.

## Known problems

- **ESP32 connections waste about 6 seconds.** `espflash` 4.7.0 asks a classic ESP32 a question its ROM rejects within 1 ms, does not recognise the rejection, and waits 3 seconds, twice. `esptool` handles it. Seen in QEMU with the real ROM, so real chips should behave the same. It needs a patch to `espflash`.

## Next

1. The owner's verdict on the mockup, `docs/mockups/index.html`.
2. The `espflash` fix, the build service (`bench-build`) and the command-line tool (`benchctl`).
3. The real UI, once the look is approved.
