// Watches the soil and runs a pump when asked. Made for the module “Plant watering”.
// Soil sensor: VCC to 5V (3V3 on an ESP32), GND to GND, signal to A0 (34 on an ESP32).
// Relay or MOSFET for the pump: signal to pin 7 (pin 26 on an ESP32). The pump needs its own power supply.
#ifdef ESP32
const int SOIL = 34, PUMP = 26;
int dry = 3200, wet = 1300;
#else
const int SOIL = A0, PUMP = 7;
int dry = 800, wet = 350;  // Read your sensor in air and in water, and put the values here.
#endif
const unsigned long WATER_FOR = 3000;  // milliseconds

unsigned long started = 0;
bool watering = false;

void setup() {
  Serial.begin(115200);
  Serial.setTimeout(20);
  digitalWrite(PUMP, LOW);
  pinMode(PUMP, OUTPUT);
}

void loop() {
  if (Serial.available()) {
    String word = Serial.readStringUntil('\n');
    word.trim();
    if (word == "water") {
      watering = true;
      started = millis();
    }
    if (word == "stop") watering = false;
  }
  if (millis() - started > WATER_FOR) watering = false;
  digitalWrite(PUMP, watering ? HIGH : LOW);

  static unsigned long last = 0;
  if (millis() - last >= 200) {
    last = millis();
    int moisture = constrain(map(analogRead(SOIL), dry, wet, 0, 100), 0, 100);
    Serial.print("moisture:");
    Serial.print(moisture);
    Serial.print(" pump:");
    Serial.println(watering ? 1 : 0);
  }
}
