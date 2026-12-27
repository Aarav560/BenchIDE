#!/usr/bin/env python3
"""How many 128-byte Uno flash pages does a small edit change?

Decides whether read-compare-write can beat a full write plus verify (docs/PLAN.md, section 4).
Needs avr-gcc and the Arduino AVR core (Ubuntu: gcc-avr avr-libc arduino-core-avr).
The times are a model: bytes on the wire at 115200 baud plus the datasheet worst case
of 4.5 ms per page write. USB latency, reset and sync are NOT included, so
these are lower bounds and not benchmark results.
"""
import pathlib, subprocess, tempfile
from concurrent.futures import ThreadPoolExecutor

HW = pathlib.Path("/usr/share/arduino/hardware/arduino/avr")
PAGE, BYTE_S, WRITE_S = 128, 10 / 115200, 0.0045
DEFS = "-mmcu=atmega328p -DF_CPU=16000000L -DARDUINO=10819 -DARDUINO_AVR_UNO -DARDUINO_ARCH_AVR".split()
OPT = "-Os -w -ffunction-sections -fdata-sections -flto".split()
CXX = "-std=gnu++11 -fpermissive -fno-exceptions -fno-threadsafe-statics".split()
LIBS = ["Wire", "SPI", "SoftwareSerial", "EEPROM"]
INC = [f"-I{HW/'cores/arduino'}", f"-I{HW/'variants/standard'}"] + [f"-I{HW/'libraries'/l/'src'}" for l in LIBS]

BLINK = """#include <Arduino.h>
void setup(){ pinMode(13, OUTPUT); }
void loop(){ digitalWrite(13, HIGH); delay(1000); digitalWrite(13, LOW); delay(1000); /*X*/ }
"""
# The usual radar output format; the servo pulse is written by hand because Servo is not in the core.
RADAR = """#include <Arduino.h>
const int trig=10, echo=11, servo=12;
int distance(){ digitalWrite(trig,LOW); delayMicroseconds(2); digitalWrite(trig,HIGH);
  delayMicroseconds(10); digitalWrite(trig,LOW); return pulseIn(echo,HIGH,30000)*0.034/2; }
void aim(int a){ digitalWrite(servo,HIGH); delayMicroseconds(map(a,0,180,544,2400)); digitalWrite(servo,LOW); }
void report(int a){ aim(a); delay(30); /*X*/ Serial.print(a); Serial.print(","); Serial.print(distance()); Serial.print("."); }
void setup(){ pinMode(trig,OUTPUT); pinMode(echo,INPUT); pinMode(servo,OUTPUT); Serial.begin(9600); }
void loop(){ for(int i=15;i<=165;i++) report(i); for(int i=165;i>15;i--) report(i); }
"""
LARGE = RADAR.replace("#include <Arduino.h>", """#include <Arduino.h>
#include <Wire.h>
#include <SPI.h>
#include <SoftwareSerial.h>
#include <EEPROM.h>
SoftwareSerial link(2,3);""").replace("Serial.begin(9600);", """Serial.begin(9600);
  Wire.begin(); SPI.begin(); link.begin(9600); SPI.transfer(EEPROM.read(0));
  Wire.beginTransmission(0x3c); Wire.write(1); Wire.endTransmission(); link.println(sqrt(millis()));
  String s = String(analogRead(0)) + " raw"; link.println(s); link.println(sin(millis()*0.01),4);""")

def run(*a): subprocess.run([str(x) for x in a], check=True, capture_output=True)
def compile_one(src, out):
    if src.suffix == ".S": run("avr-gcc", *DEFS, "-x", "assembler-with-cpp", "-flto", "-c", src, *INC, "-o", out)
    elif src.suffix == ".c": run("avr-gcc", *DEFS, *OPT, "-std=gnu11", "-c", src, *INC, "-o", out)
    else: run("avr-g++", *DEFS, *OPT, *CXX, "-c", src, *INC, "-o", out)
    return out

def main():
    with tempfile.TemporaryDirectory() as tmp, ThreadPoolExecutor() as pool:
        tmp = pathlib.Path(tmp)
        def group(files, tag):
            jobs = [(f, tmp / f"{tag}{i}.o") for i, f in enumerate(sorted(files))]
            return list(pool.map(lambda j: compile_one(*j), jobs))
        srcs = lambda d: [f for f in d.rglob("*") if f.suffix in (".c", ".cpp", ".S")]
        run("avr-gcc-ar", "rcs", tmp / "core.a", *group(srcs(HW / "cores/arduino"), "core"))
        libs = group([f for l in LIBS for f in srcs(HW / "libraries" / l / "src")], "lib")
        def image(name, code, libs):
            s, o, e, b = (tmp / f"{name}{x}" for x in (".cpp", ".o", ".elf", ".bin"))
            s.write_text(code); compile_one(s, o)
            run("avr-gcc", "-w", "-Os", "-flto", "-fuse-linker-plugin", "-Wl,--gc-sections",
                "-mmcu=atmega328p", "-o", e, o, *libs, tmp / "core.a", "-lm")
            run("avr-objcopy", "-O", "binary", "-R", ".eeprom", e, b)
            return b.read_bytes()
        pages = lambda d: [d[i:i+PAGE].ljust(PAGE, b"\xff") for i in range(0, len(d), PAGE)]
        rd, wr = (6 + 5 + 130) * BYTE_S, (6 + 4 + 128 + 1 + 2) * BYTE_S + WRITE_S
        print("| Sketch | Edit | Size | Pages | Changed | Full write + verify | Read, compare, write | Predict, write, read all |")
        print("|---|---|---:|---:|---:|---:|---:|---:|")
        delay_edit = ("delay(1000); /*X*/", "delay(900);") , ("delay(30); /*X*/", "delay(40);")
        for name, code, lib in (("Blink", BLINK, []), ("Radar", RADAR, []), ("Large", LARGE, libs)):
            old = pages(image(name, code, lib))
            const = code
            for a, b in delay_edit: const = const.replace(a, b)
            line = "digitalWrite(12, HIGH);" if name == "Blink" else 'if (a == 90) Serial.println("centre");'
            for edit, new in (("change a delay value", const), ("add one line", code.replace("/*X*/", line)), ("replace with Blink" , BLINK)):
                if name == "Blink" and edit.startswith("replace"): continue
                data = image(name + "2", new, lib if new is not BLINK else [])
                p = pages(data); k = sum(i >= len(old) or p[i] != old[i] for i in range(len(p)))
                full, diff = len(p) * (wr + rd), len(p) * rd + k * (wr + rd)
                pred = k * wr + len(p) * rd  # correct guess; a wrong guess rewrites the pages that fail to verify
                print(f"| {name} | {edit} | {len(data)} B | {len(p)} | {k} ({k/len(p):.0%}) | {full:.2f} s | {diff:.2f} s ({diff/full-1:+.0%}) | {pred:.2f} s ({pred/full-1:+.0%}) |")
if __name__ == "__main__": main()
