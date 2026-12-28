# Benchmarks

Measured with `benchctl` (`crates/benchctl`), in seconds. BenchIDE builds with its own engine; the other side is `arduino-cli` 1.6.1. Both use the same boards, compilers and sketches, each with a build cache of its own, and take turns at going first.

## Compiling

On 28 December 2026, in a Linux container with 4 cores of a 2.1 GHz Xeon. **Not on Windows**, where starting programs and reading files usually costs more.

### Uno, Arduino AVR Boards 1.8.8, 10 runs each

| Sketch | Case | BenchIDE median | slowest | arduino-cli median | slowest |
|---|---|---|---|---|---|
| blink | first build | 0.20 | 0.22 | 0.56 | 0.58 |
| blink | no change | 0.01 | 0.01 | 0.34 | 0.35 |
| blink | one line changed | 0.08 | 0.08 | 0.36 | 0.43 |
| blink | library added | 0.16 | 0.18 | 0.50 | 0.55 |
| radar | first build | 0.40 | 0.44 | 0.85 | 0.90 |
| radar | no change | 0.01 | 0.01 | 0.49 | 0.54 |
| radar | one line changed | 0.17 | 0.22 | 0.55 | 0.58 |
| radar | library added | 0.32 | 0.36 | 0.68 | 0.73 |
| large | first build | 0.58 | 0.68 | 1.05 | 1.07 |
| large | no change | 0.01 | 0.01 | 0.52 | 0.58 |
| large | one line changed | 0.22 | 0.26 | 0.60 | 0.64 |
| large | library added | 0.50 | 0.55 | 0.84 | 0.90 |

### ESP32, core 4.0.0, 3 runs each

| Sketch | Case | BenchIDE median | slowest | arduino-cli median | slowest |
|---|---|---|---|---|---|
| blink | first build | 7.90 | 8.00 | 9.42 | 10.16 |
| blink | no change | 0.49 | 0.51 | 3.37 | 3.39 |
| blink | one line changed | 4.06 | 4.64 | 3.96 | 4.12 |
| blink | library added | 4.24 | 4.40 | 4.72 | 4.84 |
| large | first build | 19.86 | 20.23 | 20.84 | 22.18 |
| large | no change | 0.35 | 0.37 | 5.04 | 5.16 |
| large | one line changed | 5.82 | 5.84 | 6.69 | 6.77 |
| large | library added | 20.52 | 21.61 | 20.23 | 23.31 |

The radar has no ESP32 row, because it needs the Servo library, which does not support that chip.

### What this says

- **Uno: faster in every case**, by 0.3 to 0.5 seconds. After a changed line it takes 22 to 37% of the time.
- **ESP32, nothing changed: 7 to 14 times faster**, because the program is not linked again.
- **ESP32, one line changed or a library added: no clear gain.** In two of these four cases `arduino-cli` was slightly faster (3.96 against 4.06, and 20.23 against 20.52). Nearly all the time goes to the compiler and the linker, which are the same on both sides. Three runs are too few to tell such small differences apart.
- The app still starts `arduino-cli` for boards and libraries. That takes 0.2 to 0.3 seconds, once for each start of the app, and is not in the tables.
- The app also builds in the background after you stop typing, so Run often finds the work done. That is not in the tables either, and `arduino-cli` has nothing to compare it with.

Until version 0.3.1 BenchIDE used `arduino-cli` for building too. Then the gain was 0.3 seconds on the Uno and nothing on the ESP32.

One change was made to Blink after the Uno runs: three lines that name the LED on boards that do not. They do nothing on an Uno.

## Uploading

**No measurements yet.** They need the real boards; [HARDWARE.md](HARDWARE.md) has the commands. The table in `PLAN.md` section 2.1 counts changed pages in real builds, but its times are calculated and are not results.

One time is known from the ESP32's real bootloader running in QEMU, at 115200 baud: connecting and finding nothing to change took 6.5 seconds, and takes 0.9 since the change to `espflash`.

## Arduino IDE

The hand-timed runs that the brief asks for are still to come.
