# Deutsche Offline-Befehle für Echo Dot 2

DotVoice prüft im Edge-Modus die erste Äußerung nach Aktivierungswort oder Tastendruck, wenn ChatGPT ausgewählt ist, die Sprache mit de beginnt und die Kurzbefehle eingeschaltet sind. Der Helfer liest ausschließlich aus einer Pipe. Die normale Audioverarbeitung und das bestehende Journal behalten ihre eigenen Einstellungen.

Die Erkennung nutzt pro Aktivierung den Wortschatz aus dotvoice/src/engine/offline_de/commands.rs, Sendernamen und eigene Befehle. Beispiele sind „Spiel Radio Berg“, „Mach WDR zwei an“, „Spiel WDR vier“, „Spiel WDR fünf“, „Spiel eins live“, „Radio aus“, „Mach etwas leiser“ und „Stell einen Timer auf zehn Minuten“. Sender müssen in der eigenen Liste stehen. Ein kurzer hoher Ton bestätigt die Verarbeitung, ein tiefer Ton meldet einen Fehlschlag. Bei einem Sender bestätigt der Ton den Startauftrag. Der Stream kann noch puffern.

Bei fehlendem Modell, während des Ladens, bei unklarer Erkennung oder einer längeren Frage geht der gepufferte Ton an die normale Engine. Das kann auch bei einem nicht erkannten lokalen Befehl passieren. Die lokale Prüfung wartet maximal sechs Sekunden Audiomaterial ab und nutzt die Stille-Einstellung von 250 bis 1500 ms. Der kleine Wortschatz kann auch Fehlentscheidungen verursachen. Die übrigen ChatGPT-Antworten laufen weiter über den bisherigen Dienst.

## Dashboard und Befehle

Unter Engines → Vosk lassen sich die Erkennung und die Empfindlichkeit von 1 bis 10 direkt ändern. Ein höherer Wert reagiert auf leisere Sprache. Der Schalter unter Gespräch → Kurzbefehle bleibt der übergeordnete Schalter. Nur bei aktiver deutscher ChatGPT-Konfiguration greift die lokale Erkennung vor dem Verbindungsaufbau. Wenn das Modell noch lädt, nutzt DotVoice den normalen Gesprächsweg.

- Sendernamen und Aliasse werden aus der aktuellen Liste übernommen. Für fremdsprachige Namen ist „Sender Nummer drei“ verlässlicher. „Nächster Sender“ und „Vorheriger Sender“ wechseln in der Reihenfolge des Dashboards.
- „Radio aus“, „Mach das Radio aus“ oder „Radio ausschalten“ stoppen die laufende Medienwiedergabe. Bei laufender Wiedergabe wird auch „Stopp“ erkannt. Der lokale Audiostream wird während der Erkennung kurz stummgeschaltet, um Rückkopplungen zu vermeiden.
- „Wecke mich um sieben Uhr dreißig“ stellt einen einmaligen Wecker. „Spiel Regen“, „Spiel Meeresrauschen“ oder „Spiel weißes Rauschen“ starten den Einschlafklang mit der eingestellten Standarddauer.
- „Nachtmodus an“ und „Nachtmodus aus“ überschreiben die Zeitsteuerung bis zum nächsten Wechsel, höchstens acht Stunden und längstens bis zum Neustart. Die Lautstärke richtet sich nach den konfigurierten Grenzwerten.
- Eigene Sätze stehen als „Feierabend = Radio aus“ jeweils in einer Zeile. Das Ziel muss ein unterstützter Befehl sein. Bis zu 32 Zuordnungen sind möglich. Das Sprachmodell kann unbekannte Wörter nicht beliebig ergänzen.

Die geschützte Route /api/vosk liest Status und Einstellungen per GET. POST übernimmt enabled, sensitivity und aliases. Die Einstellungen liegen in vosk.json im Zustandsverzeichnis. Die Übersicht enthält die letzten zehn Entscheidungen im RAM ohne Wortlaut. Die Quote zählt lokal erkannte Befehle unter allen Vosk-Prüfungen seit dem Start. Sie misst keine Erkennungsgenauigkeit. Das Mikrofon wird nach der Aktivierung in Blöcken verarbeitet. Der Helfer erhält zuerst die JSON-Grammatik und danach PCM-Blöcke mit je einem 32-Bit-Längenfeld (Little Endian). Ein leerer Block beendet die Anfrage. Der alte worker bleibt für die Sicherung der ersten Version erhalten.

## Reproduzierbarer Aufbau

- [Vosk Android 0.3.47](https://repo.maven.apache.org/maven2/com/alphacephei/vosk-android/0.3.47/vosk-android-0.3.47.aar) enthält jni/armeabi-v7a/libvosk.so. SHA-256 der Bibliothek ist 36cb51f57225c3bbe39a516af9886e6b9c4b78d7d47c3109d98f839c0a2ef1d1.
- [Vosk Small DE 0.15](https://alphacephei.com/vosk/models/vosk-model-small-de-0.15.zip) hat die SHA-256 b7e53c90b1f0a38456f4cd62b366ecd58803cd97cd42b06438e2c131713d5e43. Modell mit COPYING entpacken. Beide Komponenten sind Apache-2.0-lizenziert. Downloads außerhalb von Git halten.
- libvosk.so in bin/offline ablegen und im Repo ausführen

```sh
docker run --rm --network none -v "$PWD/tools/offline-de:/src:ro" -v "$PWD/bin/offline:/out" dotvoice-builder sh /src/build.sh
```

- Auf dem Dot in /data/local/dotvoice-de-v1 die Datei bin/offline/listen als worker2 (0755), libvosk.so (0644) und das Verzeichnis vosk-model-small-de-0.15 ablegen. Alle gehören root. Das Rust-Programm separat für ARMv7 bauen. Vor Aktivierung Prüfsummen und Rückfallkopie prüfen.
- Der Helfer beendet sich mit der Eingabepipe. Die Logmeldungen offline-de: ready, command und fallback enthalten keine gesprochenen Texte. Bei Bedarf Kurzbefehle deaktivieren und über die Seite anwenden. Für vollständigen Rückbau das gesicherte Vorgängerprogramm wieder aktivieren.
