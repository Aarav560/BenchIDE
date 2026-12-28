// Mixes the colour of an RGB LED. Made for the module “Colour lamp”.
// RGB LED with a common cathode: long leg to GND, the others through 220 Ohm each
// to pins 9 (red), 10 (green) and 11 (blue). On an ESP32: 25, 26 and 27.
#ifdef ESP32
const int RED = 25, GREEN = 26, BLUE = 27;
#else
const int RED = 9, GREEN = 10, BLUE = 11;
#endif

int red = 0, green = 0, blue = 0;
bool on = false;

void show() {
  analogWrite(RED, on ? red : 0);
  analogWrite(GREEN, on ? green : 0);
  analogWrite(BLUE, on ? blue : 0);
}

void setup() {
  Serial.begin(115200);
  Serial.setTimeout(20);
  pinMode(RED, OUTPUT);
  pinMode(GREEN, OUTPUT);
  pinMode(BLUE, OUTPUT);
}

void loop() {
  if (!Serial.available()) return;
  // One word and a number, such as "red 120".
  String line = Serial.readStringUntil('\n');
  int space = line.indexOf(' ');
  String word = line.substring(0, space);
  int value = constrain(line.substring(space + 1).toInt(), 0, 255);
  if (word == "red") red = value;
  if (word == "green") green = value;
  if (word == "blue") blue = value;
  if (word == "lamp") on = value;
  show();
}
