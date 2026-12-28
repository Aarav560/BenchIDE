# Step debugging: the plan

Milestone 8 of the brief, "step debugging on boards that support it". Nothing here is built yet. Written on 28 December 2026.

## What you will be able to do

Click beside a line number to set a breakpoint, then press **Debug**. The program stops when it reaches that line, and the app shows:

- the line it stopped on, marked in the editor
- every variable of that function with its value, and values that changed since the last stop in another colour
- how the program got there: which function called which
- expressions you choose to watch
- what each pin is set to at that moment, on the pin map

From there you can go on, step over a line, step into a function, step out of it, or stop. Serial keeps running beside it.

## The hard truth about boards

A chip can only be debugged through a debug connection. Most boards do not have one on their USB port.

| Board | What it needs | Risk |
|---|---|---|
| Uno R4 WiFi | Its own USB cable. The second chip on the board is the probe | Low. People report driver trouble on Windows |
| ESP32-S3, C3, C6 with "native" USB | Its own USB cable, and Espressif's driver on Windows. A C3 needs chip revision 0.3 or later | Low |
| Classic ESP32 | A probe such as ESP-Prog on pins 12, 13, 14 and 15, which the sketch then cannot use. Two hardware breakpoints and two watchpoints | Low |
| Uno R4 Minima, Zero, MKR, Nano 33, Pico | A probe on the board's debug pins (CMSIS-DAP, J-Link or ST-Link) | Low |
| **Uno R3, Nano** | A probe (Atmel-ICE, MPLAB Snap, PICkit 4, or a second Uno as a home-made one), **a change to the board** (the capacitor on RESET must be disconnected) and **a fuse** | **Real, see below** |
| Mega 2560 | A JTAG probe on pins A4 to A7 | A fuse here too |
| Leonardo, ESP8266 | Not planned in this milestone | |

**The Uno R3.** Its debug connection uses the RESET pin and is switched on with a fuse called DWEN. While it is on, the reset button and normal uploading do not work. Switching it off needs a working probe; if that fails, the chip can only be rescued with a high-voltage programmer or replaced. Each breakpoint also rewrites a piece of flash.

So most people with an Uno R3 will never debug the real chip. That is why this plan has a second way.

## The second way: an emulated board

The app can run the compiled program in an emulator, a program that behaves like the chip. No board, no probe, no fuse, no wear.

**This was tried, on 28 December 2026, with the real compilers:**

| | Uno, in QEMU 8.2.2 | ESP32, in Espressif's QEMU |
|---|---|---|
| Stops at a line in the sketch | yes | yes, 1.5 seconds after start |
| Shows the function's variables, with the right values | yes | yes |
| Steps to the next line | yes, 6 ms | yes, 73 ms |
| Lists the ESP32's tasks | - | yes |
| Steps out of a function | yes; hung once, when stepping out of `loop()` | yes |

Two things came out of that trial:

1. **A debug build is needed.** In a normal build the compiler removes variables and whole functions. In the first try the list of variables was empty, and the ESP32 could not find the function at all. With `-Og` both were right.
2. **Stepping out of `loop()` on the Uno needs care.** The compiler merges `loop()` into the function that calls it, so there is nowhere to return to. The app must see this and offer the next round of `loop()` instead of hanging.

**What an emulator cannot do.** It does not know what is wired to your board. A distance sensor never answers, and analog inputs have no voltage. QEMU's Uno has only the serial port and the 16-bit timers. The app will say "Emulated Uno" the whole time, and never present it as a test on hardware.

## How it will work

```
editor, variables, calls, pin map        app/src
        |  events and commands
bench-debug                              new crate
        |  GDB's machine interface (MI), as text over a pipe
GDB, from the board's package
        |  GDB's remote protocol, on this computer only
   +----+-----------------+------------------+
OpenOCD                PyAvrOCD           emulator
ARM and ESP32 chips    AVR chips          Uno, ESP32
```

- **GDB, OpenOCD and PyAvrOCD are used as they are.** GDB knows how to read each compiler's debug information; rewriting it would take years. They come with the board packages, so the installer does not grow. This is the same line we drew for the compilers.
- **Which tools and settings** a board needs is already written in its package, under `debug.*`. Our engine reads those files today. The packages for the ESP32, Uno R4, Pico, MKR, Zero and MiniCore carry them; Arduino's own packages for the Uno and the Mega do not.
- **We do not use Arduino's cortex-debug extension.** It is made for VS Code. We read only the commands that packages pass to it (`postAttachCommands`, `overrideRestartCommands`, `serverArgs`), because they say how to restart each chip. Unknown ones are listed in the output, never dropped in silence.
- **Commands from a package are data from outside.** GDB can start any program on the computer with `shell`. Only the kinds of command that are needed are let through (`monitor`, `set remote`, breakpoints, continue).
- **Debug builds are kept apart** from normal ones, so switching does not compile everything again. Engine: one more field in `Job`, which picks `compiler.optimization_flags.debug`. The Uno's package has none, so we add `-Og` ourselves.
- **The serial port** goes through the port manager as it does now. An emulated board becomes one more source beside real ports and replays.

## Safety rules

1. **A fuse is never written without asking**, with what it changes, what stops working, how to undo it and what happens if that fails. The brief demands this. PyAvrOCD can set fuses by itself (`--manage all`, which MiniCore passes on); we leave that out unless you agreed, for that board.
2. After debugging an Uno R3, the app offers to switch the fuse back, and keeps saying so until it is done.
3. **Debug never starts by itself.** Loading a program into a real board counts as an upload, for assistants too: Claude must ask first.
4. GDB and the servers listen on this computer only, and are stopped when the window closes, also after a crash.

## The steps

Each ends with something you can try. The first three need no hardware.

### 1. The engine behind it
`bench-debug` starts GDB, understands its answers and follows the state: starting, running, stopped, ended. Debug builds. Reading `debug.*` for every installed board.

*Done when:* tests drive the real GDB against both emulators through breakpoints, all three kinds of step, variables, arrays, structs, and a program that crashes. The parser is tested first, with recorded and with damaged answers. For every board we check that the tools and settings come out the same as from `arduino-cli debug --info`.

### 2. The debugger in the app, with an emulated Uno
Breakpoints beside the line numbers, kept per project and moved along when you edit. A bar with Continue, Over, Into, Out, Restart and Stop, on F5, F10, F11 and Shift+F11 as in other editors. Views for variables, calls and watched expressions. Hovering over a name shows its value.

*Done when:* you can debug a sketch for the Uno on your computer with nothing plugged in. While paused, editing the file shows that the running program is older.

### 3. The emulated ESP32
The same for ESP32 sketches, with a list of tasks. Wi-Fi and Bluetooth will not work in it, and a sketch that needs them gets told so.

*Done when:* the radar's drawing code runs and can be stopped; the sensor stays silent.

### 4. Real boards over their own USB cable
Uno R4 WiFi, ESP32-S3, C3 and C6. The app finds the probe, and explains a missing Windows driver step by step.

*Done when:* **you have run it on such a board.** Until then it is marked "built, never run".

### 5. Real boards with a probe
Classic ESP32, Pico, MKR, Zero, Nano 33, Uno R4 Minima. A drawing on the pin map shows which wire goes where.

*Done when:* run once on real hardware by someone.

### 6. The real Uno R3, with its fuse
Last, because it can disable a board. Only through the questions under "Safety rules".

*Done when:* the whole round works on your Uno: fuse on, debug, fuse off, normal upload again. If you have no probe, I would leave this step out.

### 7. More from a stopped program
Breakpoints with a condition ("only when `distance < 5`"), stopping when a variable changes, the chip's registers by name, and what Claude may see: it can read the stopped state, and must ask before it lets the program run.

## Not certain yet

| Question | How it gets answered |
|---|---|
| Which emulator for the Uno on Windows? The Windows tool package of PyAvrOCD 1.5.8 (30 MB) contains `simavr.exe`, `avr-gdb.exe` and `pyavrocd.exe`; its checksum was right, but none of them was run. QEMU was the one tried here | First thing in step 1. If neither is fit, we build one ourselves and add it to the installer |
| Is Espressif's Windows QEMU small and complete enough to download on demand? Their documentation says that one exists | Start of step 3 |
| Does the Uno R4 WiFi work with its current firmware on Windows? Reports in Arduino's forum differ | Step 4, on a real board |
| Speed of stepping on a real chip | Steps 4 and 5. It will be slower than in an emulator |

## Not in this plan

The rest of the brief's Milestone 8 (extension gallery, chat in the app, wireless updates), a drawn circuit with emulated sensors, and debugging programs that were not built by BenchIDE.

## Where the facts come from

- Tried here: everything in the table under "The second way", and the board packages as installed.
- [Microchip on debugWIRE](https://onlinedocs.microchip.com/oxy/GUID-819055F0-98A3-42F3-98AF-F2F9D87BC0EA-en-US-2/GUID-48C68221-FA0C-4CAB-9C7F-605F8B5D0000.html) and its [breakpoints](https://onlinedocs.microchip.com/oxy/GUID-819055F0-98A3-42F3-98AF-F2F9D87BC0EA-en-US-2/GUID-3D3FB217-0BFE-4E45-B77F-1FFE7D58C79E.html); [Adafruit on the Uno's capacitor](https://learn.adafruit.com/debug-arduino-uno-atmega328p-with-adafruit-ch552-qt-py-and-debugwire.md); [PyAvrOCD's probes](http://pyavrocd.io/supported-debuggers/). Read through a search, not in full; to be read again before step 6.
- Espressif: [built-in USB debugging](https://docs.espressif.com/projects/esp-idf/en/latest/esp32s3/api-guides/jtag-debugging/configure-builtin-jtag.html), [pins of the classic ESP32](https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/jtag-debugging/configure-other-jtag.html), [its limits](https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/jtag-debugging/tips-and-quirks.html), [QEMU](https://docs.espressif.com/projects/esp-idf/en/v5.3/esp32/api-guides/tools/qemu.html).
- [QEMU's Uno](https://qemu.googlesource.com/qemu/+/refs/heads/master/docs/system/target-avr.rst).
- Uno R4 WiFi: [Arduino's forum](https://forum.arduino.cc/t/arduino-uno-r4-wifi-debugging/1252465). Arduino's own page could not be read from here.
