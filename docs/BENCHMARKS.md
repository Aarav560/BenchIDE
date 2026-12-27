# Benchmarks

Measured with `benchctl` (`crates/benchctl`), 10 runs each, in seconds. Both sides use `arduino-cli` 1.6.1, the same boards and the same sketches, each with a build cache of its own, and take turns at going first.

## Compiling

On 27 December 2026, in a Linux container with 4 cores of a 2.1 GHz Xeon. **Not on Windows**, where starting programs and reading files usually costs more.

### Uno, Arduino AVR Boards 1.8.8

| Sketch | Case | BenchIDE median | slowest | arduino-cli median | slowest |
|---|---|---|---|---|---|
| blink | first build | 0.44 | 0.48 | 0.76 | 0.86 |
| blink | no change | 0.14 | 0.14 | 0.46 | 0.65 |
| blink | one line changed | 0.19 | 0.21 | 0.50 | 0.54 |
| blink | library added | 0.29 | 0.33 | 0.60 | 0.71 |
| radar | first build | 0.64 | 0.68 | 0.94 | 1.02 |
| radar | no change | 0.24 | 0.26 | 0.57 | 0.63 |
| radar | one line changed | 0.28 | 0.37 | 0.59 | 0.66 |
| radar | library added | 0.43 | 0.48 | 0.74 | 0.81 |
| large | first build | 0.82 | 0.88 | 1.10 | 1.22 |
| large | no change | 0.31 | 0.37 | 0.62 | 0.66 |
| large | one line changed | 0.35 | 0.41 | 0.68 | 0.75 |
| large | library added | 0.66 | 0.70 | 0.98 | 1.03 |

### ESP32, core 4.0.0

| Sketch | Case | BenchIDE median | slowest | arduino-cli median | slowest |
|---|---|---|---|---|---|
| blink | first build | 10.45 | 10.91 | 10.48 | 11.04 |
| blink | no change | 3.97 | 4.67 | 4.12 | 4.69 |
| blink | one line changed | 4.93 | 5.66 | 5.34 | 5.86 |
| blink | library added | 6.24 | 7.43 | 6.79 | 8.21 |
| large | first build | 30.31 | 32.37 | 31.12 | 32.96 |
| large | no change | 6.46 | 9.14 | 6.89 | 8.38 |
| large | one line changed | 9.29 | 9.98 | 9.29 | 10.65 |
| large | library added | 26.59 | 28.85 | 27.39 | 29.12 |

The radar has no ESP32 row, because it needs the Servo library, which does not support that chip.

### What this says

- **Uno: 0.3 seconds less in every case**, because our build service stays loaded, while `arduino-cli` starts and reads its lists again each time. For a small change that is half the time or less.
- **ESP32: no real gain.** Medians differ by 0 to 9%, less than the runs differ among themselves. With one line changed in the large sketch the two are equal, and with nothing changed our slowest run was slower (9.14 against 8.38). Nearly all the time goes to the compiler, which is the same on both sides.
- The build service takes 0.3 to 0.4 seconds to start, once for each start of the app. It is not in the tables.
- The app also builds in the background after you stop typing, so Run often finds the work done. That is not in the tables either, and `arduino-cli` has nothing to compare it with.

One change was made to Blink after the Uno runs: three lines that name the LED on boards that do not. They do nothing on an Uno.

## Uploading

**No measurements yet.** They need the real boards; [HARDWARE.md](HARDWARE.md) has the commands. The table in `PLAN.md` section 2.1 counts changed pages in real builds, but its times are calculated and are not results.

One time is known from the ESP32's real bootloader running in QEMU, at 115200 baud: connecting and finding nothing to change took 6.5 seconds, and takes 0.9 since the change to `espflash`.

## Arduino IDE

The hand-timed runs that the brief asks for are still to come.
