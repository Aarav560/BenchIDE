// Drives a DC motor both ways. Made for the module “Motor control”.
// L298N or similar driver: IN1 to pin 7, IN2 to pin 8, ENA to pin 9. On an ESP32: 26, 27 and 25.
// The motor needs its own power supply. Connect its ground to the board's GND.
#ifdef ESP32
const int IN1 = 26, IN2 = 27, ENA = 25;
#else
const int IN1 = 7, IN2 = 8, ENA = 9;
#endif

int wanted = 0;     // 0 to 100, set with the slider
int direction = 0;  // -1 back, 0 stopped, 1 forward
int speed = 0;      // follows slowly, which is kinder to the gears

void setup() {
  Serial.begin(115200);
  Serial.setTimeout(20);
  pinMode(IN1, OUTPUT);
  pinMode(IN2, OUTPUT);
  pinMode(ENA, OUTPUT);
}

void loop() {
  if (Serial.available()) {
    String line = Serial.readStringUntil('\n');
    line.trim();
    if (line == "forward") direction = 1;
    if (line == "back") direction = -1;
    if (line == "stop") direction = 0;
    if (line.startsWith("speed ")) wanted = constrain(line.substring(6).toInt(), 0, 100);
  }

  static unsigned long last = 0;
  if (millis() - last < 20) return;
  last = millis();
  int target = direction * wanted;
  if (speed < target) speed++;
  if (speed > target) speed--;
  digitalWrite(IN1, speed > 0 ? HIGH : LOW);
  digitalWrite(IN2, speed < 0 ? HIGH : LOW);
  analogWrite(ENA, abs(speed) * 255 / 100);

  static int turn = 0;
  if (++turn % 5 == 0) {
    Serial.print("speed:");
    Serial.println(speed);
  }
}
