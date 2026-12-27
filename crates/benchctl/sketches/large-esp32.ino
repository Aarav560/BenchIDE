// Several libraries at once, near the size of a real project.
#include <LittleFS.h>
#include <Preferences.h>
#include <WebServer.h>
#include <WiFi.h>

WebServer server(80);
Preferences kept;

void page() {
  String text = "<h1>Bench</h1><p>Uptime: ";
  text += millis() / 1000;
  text += " s</p>";
  server.send(200, "text/html", text);
}

void setup() {
  Serial.begin(115200);
  kept.begin("bench");
  kept.putUInt("starts", kept.getUInt("starts") + 1);
  LittleFS.begin(true);
  WiFi.softAP("bench", "benchbench");
  server.on("/", page);
  server.begin();
}

void loop() {
  server.handleClient();
  Serial.printf("starts:%u,heap:%u\n", kept.getUInt("starts"), ESP.getFreeHeap());
  delay(30);
}
