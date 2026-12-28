// Temperature and brightness of a room. Made for the module “Room monitor”.
// TMP36 temperature sensor: power to 5V (3V3 on an ESP32), ground to GND, middle pin to A0.
// Light sensor (LDR): one leg to 5V (3V3 on an ESP32), the other to A1, and 10 kOhm from A1 to GND.
#ifdef ESP32
const int TEMPERATURE = 34, LIGHT = 35;
#else
const int TEMPERATURE = A0, LIGHT = A1;
#endif

float volts(int pin) {
#ifdef ESP32
  return analogReadMilliVolts(pin) / 1000.0;
#else
  return analogRead(pin) * 5.0 / 1023.0;
#endif
}

#ifdef ESP32
const float FULL = 3.3;
#else
const float FULL = 5.0;
#endif

void setup() {
  Serial.begin(115200);
}

void loop() {
  float temperature = (volts(TEMPERATURE) - 0.5) * 100.0;  // 10 mV per degree, 0.5 V at 0 °C
  float light = volts(LIGHT) / FULL * 100.0;
  Serial.print("temperature:");
  Serial.print(temperature, 1);
  Serial.print(" light:");
  Serial.println(light, 0);
  delay(200);
}
