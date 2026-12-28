// Reads a joystick with two axes and a button. Made for the module “Joystick”.
// Joystick: +5V to 5V (3V3 on an ESP32), GND to GND, VRx to A0, VRy to A1, SW to pin 2.
// On an ESP32: VRx to 34, VRy to 35, SW to 27.
#ifdef ESP32
const int X = 34, Y = 35, BUTTON = 27, HIGHEST = 4095;
#else
const int X = A0, Y = A1, BUTTON = 2, HIGHEST = 1023;
#endif

void setup() {
  Serial.begin(115200);
  pinMode(BUTTON, INPUT_PULLUP);
}

void loop() {
  Serial.print("x:");
  Serial.print(map(analogRead(X), 0, HIGHEST, -100, 100));
  Serial.print(" y:");
  Serial.print(map(analogRead(Y), 0, HIGHEST, -100, 100));
  Serial.print(" pressed:");
  Serial.println(digitalRead(BUTTON) == LOW ? 1 : 0);
  delay(40);
}
