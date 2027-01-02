# Test hardware

One upload to a real Arduino worked and later ones failed, by the owner's report; see [STATUS.md](STATUS.md). Nothing else here has been confirmed on a real board yet.

| Board | Chip | How it was identified | USB ID | Port | Date |
|---|---|---|---|---|---|
| Arduino Uno | ATmega328P (from the brief) | not yet | | | |
| Espressif ESP32 | unknown | not yet | | | |

## First test on a real board

Uploading replaces the program on the board. It never changes fuses or the bootloader. Unplug motors and servos first: their pins may move when a new program starts.

### Uno

1. Close Arduino IDE and Processing, connect the Uno, and start BenchIDE.
2. The board box should say **Arduino Uno** and a COM port. If it names something else, click it and pick the port, then the board type.
3. Press **Run**. If it offers to install Uno support, accept.
4. The button should go through its steps, ending with **Verifying**. The status should say **Uploaded and verified**, with a time and how much was written.
5. With a servo on pin 12 and an HC-SR04 on pins 10 and 11, the app should offer the radar. Without them, Serial should still show lines such as `15,0.16,0.`
6. Change one number, press **Run** again and note both times.
7. Press **Run** five times in a row, changing a number in between, with Serial open. Each should end with **Uploaded and verified**. If one does not, press **Show details** and send the text.
8. Unplug the cable. The status should say so, and serial should return after you plug it back in.

### ESP32

1. Connect it. Most of these boards use a shared USB chip, so the app should ask what it is. Pick **ESP32**.
2. Open a small sketch that prints with `Serial.println`; the radar example is written for the Uno.
3. Press **Run**. Installing ESP32 support is a large download, once.
4. If it stops at **Connecting**, hold the **BOOT** button on the board and press **Run** again.
5. **Connecting** should take about a second. If it takes 6 or more, say so: a wait of that length was just removed.

### Live pins, on either board

1. Open **Pins** and press **Live levels**. The app asks before it adds `bench_pins.h` to the sketch.
2. Press **Run**. Pins should now show **High**, **Low** or a number, and change when you touch or press something.

### A crash, on the ESP32

1. Put `int *nowhere = nullptr; *nowhere = 1;` at the end of `setup()` and press **Run**.
2. Serial should show a card, **The board crashed**, that says the program wrote to memory it does not own and links to that line.

### Timings

Both boards need their support installed first, which **Run** in the app does.

`benchctl` measures our uploader against `arduino-cli`, ten runs each. It writes to the Uno about 200 times and to the ESP32 about 130 times. Flash is rated for 10,000 writes or more. It is installed with the app. `arduino-cli` is not: with the Arduino IDE 2 installed, `benchctl` finds the copy in there, and without one it measures only ours. Close the app, then run these in PowerShell, with your own ports:

```bash
& "$env:LOCALAPPDATA\BenchIDE\benchctl.exe" upload arduino:avr:uno COM3
```

```bash
& "$env:LOCALAPPDATA\BenchIDE\benchctl.exe" upload esp32:esp32:esp32 COM5
```

Send the tables it prints. They go into [BENCHMARKS.md](BENCHMARKS.md) as they are, also where we lose.

If anything differs, send the status text and, if there is one, the **Output**.
