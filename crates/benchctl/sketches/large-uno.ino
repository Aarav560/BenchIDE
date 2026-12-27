// Several libraries at once, near the size of a real project.
#include <EEPROM.h>
#include <SPI.h>
#include <Servo.h>
#include <SoftwareSerial.h>

SoftwareSerial radio(2, 3);
Servo arm;
char line[64];
byte length = 0;

void report(const char *name, float value) {
  Serial.print(name);
  Serial.print(':');
  Serial.println(value, 3);
}

void handle(const char *text) {
  if (strncmp(text, "arm ", 4) == 0) {
    int angle = constrain(atoi(text + 4), 0, 180);
    arm.write(angle);
    EEPROM.update(0, angle);
  } else if (strcmp(text, "read") == 0) {
    digitalWrite(SS, LOW);
    byte high = SPI.transfer(0x80);
    byte low = SPI.transfer(0);
    digitalWrite(SS, HIGH);
    report("sensor", (high << 8 | low) * 0.0078125);
  } else {
    Serial.println(F("Commands: arm <0-180>, read"));
  }
}

void setup() {
  Serial.begin(115200);
  radio.begin(9600);
  SPI.begin();
  pinMode(SS, OUTPUT);
  arm.attach(9);
  arm.write(min(EEPROM.read(0), 180));
}

void loop() {
  while (Serial.available()) {
    char c = Serial.read();
    if (c == '\n') {
      line[length] = 0;
      handle(line);
      length = 0;
    } else if (length < sizeof line - 1) {
      line[length++] = c;
    }
  }
  if (radio.available()) Serial.write(radio.read());
  report("light", analogRead(A0) / 1023.0);
  report("phase", sin(millis() / 1000.0));
  delay(30);
}
