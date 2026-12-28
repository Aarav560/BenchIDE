// Tells how close something is. Made for the module “Parking sensor”.
// HC-SR04: VCC to 5V, GND to GND, Trig to pin 5, Echo to pin 6 (pin 18 on an ESP32).
// On an ESP32, Echo needs a voltage divider: it gives 5 V and the chip takes 3.3 V.
#ifdef ESP32
const int TRIG = 5, ECHO_PIN = 18;
#else
const int TRIG = 5, ECHO_PIN = 6;
#endif

void setup() {
  Serial.begin(115200);
  pinMode(TRIG, OUTPUT);
  pinMode(ECHO_PIN, INPUT);
}

void loop() {
  digitalWrite(TRIG, LOW);
  delayMicroseconds(2);
  digitalWrite(TRIG, HIGH);
  delayMicroseconds(10);
  digitalWrite(TRIG, LOW);
  unsigned long echo = pulseIn(ECHO_PIN, HIGH, 25000);  // gives up after about 4 m
  float distance = echo ? echo * 0.0343 / 2 : 400;
  Serial.print("distance:");
  Serial.println(distance, 1);
  delay(60);
}
