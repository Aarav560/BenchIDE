# Test hardware

Nothing here has been confirmed on a real board yet.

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
7. Unplug the cable. The status should say so, and serial should return after you plug it back in.

### ESP32

1. Connect it. Most of these boards use a shared USB chip, so the app should ask what it is. Pick **ESP32**.
2. Open a small sketch that prints with `Serial.println`; the radar example is written for the Uno.
3. Press **Run**. Installing ESP32 support is a large download, once.
4. If it stops at **Connecting**, hold the **BOOT** button on the board and press **Run** again.
5. Expect about 6 seconds of waiting at **Connecting**. That is the known problem in [STATUS.md](STATUS.md).

If anything differs, send the status text and, if there is one, the **Compiler output**.
