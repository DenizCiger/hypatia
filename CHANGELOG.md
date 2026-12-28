# Änderungen

Was für alle neu ist, die Hypatia verwenden. Die neueste Version steht zuerst; was noch nicht veröffentlicht ist, steht ganz oben unter „Noch nicht veröffentlicht“.

Die Nummer folgt [Semantic Versioning](https://semver.org/lang/de/) vor 1.0: Der letzte Teil steigt, wenn Fehler behoben sind, der mittlere, wenn etwas Neues
dazukommt. Welche Version du hast, sagt `hypatia --version`, und auch das Fenster, wenn die Maus auf der Meldung ganz unten bleibt.

## 0.1.1 (Beta, 2026-12-28)
Die erste Version zum Herunterladen. 0.1.0 hatten nur die ersten Tester; seitdem behoben:

- Mac: `→` geht auch unter macOS 27 (vorher „FriCAS ist abgestürzt“)
- Mac: Die Taste `^` geht mit deutscher und österreichischer Tastatur
- Stürzt FriCAS ab, steht der Grund in der Meldung

## 0.1.0 (2026-12-28)
Die erste öffentliche Version.

- Formeln mit den Tasten des deutschen Mathcad Prime 11, überall auf dem Papier; Texte mit Formeln und Listen, Bilder, Kopf- und Fußzeilen
- `=` mit Zahlen, komplexen Zahlen, Vektoren und Matrizen, Bereichen, Ableitungen, Integralen, Summen, Produkten, Grenzwerten, Statistik und Verteilungen
- `→` mit 18 Schlüsselwörtern, berechnet von FriCAS
- x-y-Diagramme
- Für Windows, Mac und Linux; für Windows und Mac fertig zum Herunterladen, FriCAS ist dabei
- Liest und schreibt `.mcdx`; was es in einer Datei nicht kennt, bleibt erhalten
- Tasten wie auf deiner Tastatur, egal welche Belegung eingestellt ist
- PDF dorthin, wo du es haben willst, Drucken, Zwischenablage, Suchen und Ersetzen, Ergebnisformate
- Die Arbeit wird alle zwei Sekunden gesichert und ist nach einem Absturz wieder da

Was es nicht kann und was anders ist als in Mathcad: [DIFFERENCES.md](docs/DIFFERENCES.md).
