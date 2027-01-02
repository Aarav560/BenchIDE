# The work of others in BenchIDE

`LICENCES.txt` beside this file has the full list: every library built into the app, its version, its licence with the
whole text, and the place of its source. The app shows the same list under Settings, Licences.
`tools/licences.mjs` makes it from what is really built in, for each installer anew, and stops if a licence is missing.

## A program that comes with the installer

BenchIDE starts this as a separate program. It is an unchanged copy from Arduino's download server.

| Program | Version | License | Source |
|---|---|---|---|
| `clangd` | 14.0.0 | Apache-2.0 with LLVM exceptions | https://github.com/llvm/llvm-project/tree/llvmorg-14.0.0 |

## A library that we changed

`espflash` 4.7.0, which writes to ESP32 boards, carries one fix of ours. The changed copy and what differs are in
[`vendor/`](https://github.com/Aarav560/BenchIDE/tree/HEAD/vendor).

## For tests only

`crates/bench-upload/tests/uno/optiboot_atmega328.hex` is the Uno's bootloader, unchanged from [Arduino's AVR package](https://github.com/arduino/ArduinoCore-avr/tree/master/bootloaders/optiboot), where its source is. Its licence is the GPL, version 2 or later. It runs in our tests and is not in the app.

## What is not included

Compilers and upload tools are not part of the installer. They come with each board's package, which the app downloads
from its maker after you agree.

BenchIDE itself is under GPL-3.0, in `LICENSE.txt` beside this file. Its source is at https://github.com/Aarav560/BenchIDE.
