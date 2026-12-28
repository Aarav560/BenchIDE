// Shows how far a knob is turned. Made for the module “Knob”.
// Potentiometer: outer pins to 5V (3V3 on an ESP32) and GND, middle pin to A0.
const int KNOB = A0;
#ifdef ESP32
const int HIGHEST = 4095;
#else
const int HIGHEST = 1023;
#endif

void setup() {
  Serial.begin(115200);
}

void loop() {
  int knob = map(analogRead(KNOB), 0, HIGHEST, 0, 100);
  Serial.print("knob:");
  Serial.println(knob);
  delay(50);
}
