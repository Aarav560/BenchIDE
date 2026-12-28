// Boards that are not in Arduino's own list. Each maker publishes one; adding it is one click, and nothing is added before.
export interface Maker { name: string; about: string; url: string; find: string }

const maker = (name: string, about: string, find: string, url: string): Maker => ({ name, about, find, url });
export const MAKERS: Maker[] = [
  maker('Raspberry Pi Pico', 'RP2040 and RP2350: Pico, Pico W, Pico 2 and 150 other boards. By Earle F. Philhower.', 'rp2040', 'https://github.com/earlephilhower/arduino-pico/releases/download/global/package_rp2040_index.json'),
  maker('ESP8266', 'NodeMCU, Wemos D1 mini and others with the ESP8266.', 'esp8266', 'https://arduino.esp8266.com/stable/package_esp8266com_index.json'),
  maker('STM32', 'Nucleo, Discovery, Blue Pill and bare STM32 chips. By STMicroelectronics.', 'stm32', 'https://raw.githubusercontent.com/stm32duino/BoardManagerFiles/main/package_stmicroelectronics_index.json'),
  maker('Teensy', 'Teensy 2.0 to 4.1 and MicroMod. By PJRC.', 'teensy', 'https://www.pjrc.com/teensy/package_teensy_index.json'),
  maker('Adafruit', 'Feather, ItsyBitsy, Circuit Playground, Metro, QT Py and Trinket.', 'adafruit', 'https://adafruit.github.io/arduino-board-index/package_adafruit_index.json'),
  maker('Seeed Studio', 'XIAO, Wio Terminal and Seeeduino, with SAMD, nRF52, STM32 and Renesas chips.', 'seeed', 'https://files.seeedstudio.com/arduino/package_seeeduino_boards_index.json'),
  maker('SparkFun', 'Artemis, RedBoard, Pro Micro and Thing Plus.', 'sparkfun', 'https://raw.githubusercontent.com/sparkfun/Arduino_Boards/main/IDE_Board_Manager/package_sparkfun_index.json'),
  maker('ATtiny and modern AVR', 'ATtiny85, 84, 1614 and more, and AVR DA, DB, DD and EA. By Spence Konde.', 'core', 'https://drazzy.com/package_drazzy.com_index.json'),
  maker('Bare ATmega328', 'ATmega8, 48, 88, 168 and 328 without a board. MiniCore, by MCUdude.', 'minicore', 'https://mcudude.github.io/MiniCore/package_MCUdude_MiniCore_index.json'),
  maker('Bare ATmega1284', 'ATmega16, 32, 164, 324, 644 and 1284. MightyCore, by MCUdude.', 'mightycore', 'https://mcudude.github.io/MightyCore/package_MCUdude_MightyCore_index.json'),
  maker('Bare ATmega2560', 'ATmega64, 128, 640, 1280, 1281, 2560 and 2561. MegaCore, by MCUdude.', 'megacore', 'https://mcudude.github.io/MegaCore/package_MCUdude_MegaCore_index.json'),
  maker('ATmega4809', 'ATmega808 to 4809. MegaCoreX, by MCUdude.', 'megacorex', 'https://mcudude.github.io/MegaCoreX/package_MCUdude_MegaCoreX_index.json'),
  maker('CH32', 'CH32V and CH32X boards with RISC-V. By WCH.', 'ch32', 'https://raw.githubusercontent.com/openwch/board_manager_files/main/package_ch32v_index.json'),
  maker('Silicon Labs', 'EFR32 and MG24 boards, such as the Nano Matter and Thing Plus Matter.', 'silicon', 'https://siliconlabs.github.io/arduino/package_arduinosilabs_index.json'),
];
