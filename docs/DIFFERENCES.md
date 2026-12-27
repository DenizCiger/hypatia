# Was anders ist als in Mathcad

Für alle, die in Hypatia und auch in Mathcad Prime 11 arbeiten oder Arbeitsblätter an jemanden weitergeben, der das tut. Verglichen mit
Mathcad Prime 11.0 (deutsch, unter Wine); zuletzt durchgegangen am 26.12.2026.

Was hier nicht steht, soll gleich sein: die Tasten, wohin der Cursor geht, die Ergebnisse, ihre Form und die Datei. Wenn
du etwas anderes findest, ist es ein Fehler: Bitte melde ihn.

**Das Wichtigste**
- Einheiten, Programme, Lösungsblöcke und Tabellen gibt es in Hypatia nicht. Eine Datei, in der sie vorkommen, kann man öffnen und speichern, ohne dass sie verloren gehen.
- Der Wert eines Ergebnisses ist derselbe, außer dort, wo Mathcad falsch liegt ([Liste](#wo-mathcad-falsch-liegt)). Die *Form* eines langen Ergebnisses von `→` kann anders sein.
- Ein paar Gewohnheiten gehen in Mathcad nicht: `x²` mit AltGr+2, `@` für ein Diagramm, `|x|+2` so getippt, wie man es liest ([Liste](#tippen)). Übe das vor einer Prüfung
  in Mathcad auch dort.

## Was Hypatia nicht hat
- **Einheiten**: `5 m` ist 5 mal ein Name `m`, der nicht definiert ist. Dasselbe gilt für die Konstanten der Physik: `c` und `g` haben keinen Wert, bis du sie definierst (in Mathcad sind sie die
  Lichtgeschwindigkeit und die Fallbeschleunigung), und `°` ist kein Winkel: Schreib `30·π/180`.
- **Programme** (`if`, `for`, `while`, `try` …), auch nicht als Antwort: Wo das `→` von Mathcad mit Fallunterscheidungen antwortet, sagt Hypatia, welche Bedingung fehlt.
- **Lösungsblöcke**, eigene Operatoren, von Hand gesetzte Beschriftungen, Zeilenumbrüche in einer Formel, das Kreuzprodukt, `∇`, `∈`, `⊛`.
- **Diagramme** außer x-y-Diagrammen (Polar-, Kontur- und 3D-Diagramme, die Diagrammkomponente), Tabellen, Excel.
- **Funktionen**: Es gibt die im Menü „Alle Funktionen“, das sind 116. Es fehlen unter anderem `if`, `root`, `interp`, `linterp`, `regress`, `genfit`, `rnd` und alles, was
  Dateien liest oder schreibt.
- **Schlüsselwörter**: Es gibt `assume coeffs collect expand explicit factor float fourier invfourier invlaplace invztrans laplace parfrac series simplify solve substitute ztrans`. Es fehlen `cauchy combine
  confrac decomp fully rectangular rewrite standard using`.
- **Matrizen mit komplexen Zahlen** in Rechnungen (`A + 1i`), Eigenvektoren, die komplex sind oder zu einem doppelten Eigenwert gehören, und `eigenvecs`, `norm2` oder `sin` einer ganzen Matrix vor `→`.
- **Aussehen**: Fett, Kursiv, Größen und Farben kann man nicht wählen, weder in Texten noch in Formeln. Neue Arbeitsblätter sind A4 im Hochformat; Papier, Ränder und Raster kann man nicht ändern.
- Die Entwurfsansicht, von Hand gesetzte Seitenumbrüche (`Strg+Eingabe` auf dem Papier), Bereiche trennen, Bereiche deaktivieren, die automatische Berechnung ausschalten. Die Registerkarten Eingabe/Ausgabe, Textformatierung, Berechnung und Ressourcen.

Was Hypatia nicht hat, fehlt in den Menüs ganz und ist nicht grau. Drückt man die Tasten dafür, steht es in der Statusleiste.

## Dateien
- Was Hypatia nicht kennt, ist ein grauer Kasten an seinem Platz. Man kann ihn verschieben und löschen, und er wird gespeichert, wie er war. Was darin berechnet wurde, weiß Hypatia nicht: Formeln, die es brauchen, zeigen einen Fehler.
- Bleibt in der Datei, wird aber nicht angezeigt: Fett und Farben in Texten, die Farbe hinter Formeln und Diagrammen. Ein in Mathcad deaktivierter Bereich ist grau und wird nicht berechnet, wie dort; ein deaktiviertes Diagramm ist ein grauer Block.
- Einen Text, in dem eine Tabelle, ein Link oder sonst etwas Unbekanntes steht, kann man lesen, aber nicht ändern.
- Beschädigte Bereiche haben einen roten Rahmen, und mit dem Rest der Datei kann man arbeiten. Mathcad nimmt so eine Datei nicht an, bis der beschädigte Bereich gelöscht ist.
- Bevor Hypatia eine Datei zum ersten Mal überschreibt, hebt es das Original als `name.bak` auf. Hat inzwischen ein anderes Programm die Datei geändert, fragt es nach.
- Nach einem Absturz sind die Änderungen wieder da, bis auf die letzten zwei Sekunden.

## Ergebnisse von `=`
Auf mindestens 10 Stellen gleich, wo immer beides verglichen wurde.
- `∫` über eine Polstelle ist ein Fehler. Integrale und Ableitungen kommen dem genauen Wert näher: 0, wo Mathcad so etwas wie `−1.352·10⁻¹⁵` zeigt.
- Eine langsame Formel hält nur auf, was sie braucht; in Mathcad wartet alles darunter.
- Namen, die nicht definiert sind, haben hier auch dann einen roten Rahmen, wenn sie in Mathcad Einheiten oder Konstanten der Physik sind.

## Ergebnisse von `→`
### Wo Mathcad falsch liegt
| Formel | Mathcad | Hypatia |
|---|---|---|
| `∫ 1/x dx` von −1 bis 1, mit `=` | 0 | ein Fehler: Dort ist eine Polstelle |
| `∫ 1/cos(x)² dx` von 0 bis `π/2` | 0 | `∞` |
| `lim n→∞ (1 − 1/2ⁿ)` | `undefined` | 1 |
| `eˣ = 2^(x+1)`, `solve, x` | `−∞` | die Lösung |
| `q(x, m) := d/dx m·x²`, dann `q(2, x)` | 12 | `4·x` |
| `e^(−\|t\|)·cos(t)`, `fourier` | enthält noch ein `t` | `(2·ω² + 4)/(ω⁴ + 4)` |
| `t·e^(−\|t\|)` und `t·e^(−t²)`, `fourier` | das falsche Vorzeichen | **dasselbe falsche Vorzeichen**, damit beide Programme übereinstimmen |
| Lösungen mit `tan(w)`, wo `w := 0.7` ist | 21 oder 22 Stellen, die letzten falsch | 20 richtige Stellen |

### Wo nur eines von beiden ein Ergebnis hat
Nur Hypatia:
- `1 − 0.9ⁿ ≥ 0.95` und `200·e^(−0.3·t) = 50` mit `solve`; `x³ + a·x² + b·x + c = 0`; Systeme wie `c·a = 3`, `c·a⁶ = 5`.
- `∫ tan(x) dx = 1`, nach der Grenze aufgelöst; `1/(s⁵ + s + 1)` mit `invlaplace`; die Inverse von `[α β; γ δ]`. Bei `x·y = 2`, `x⁴ = y` alle fünf Lösungen; Mathcad zeigt drei.

Nur Mathcad:
- Antworten mit Fallunterscheidungen: `e^(−a·t)·Φ(t)` mit `fourier`, `Φ(t − a)` mit `laplace`, `∫` bis zu einem Namen mit einer Polstelle auf dem Weg, `x² + y > 0` nach `x` aufgelöst. Bei einem Integral oder einer Summe schlägt Hypatia eine
  Bedingung vor, die hilft, zum Beispiel `assume, a < π/2`; bei Transformationen und Ungleichungen kann es das nicht.
- `F(s)` und `1/sⁿ` mit `invlaplace`; `Σ 1/(n² + 1)`, `Σ 1/nˣ` und `Π (1 + 1/n²)` bis `∞`; `Σ` ab `−∞`. Ein `Σ` über mehr als 1000 Zahlen.

### Wo die Form eine andere ist
Der Wert ist derselbe. Wenn ein Ergebnis anders aussieht, setz eine Zahl ein oder zieh das eine vom anderen ab.
- **Hypatia rechnet fertig, was Mathcad halb fertig stehen lässt**: `3/2 + 3·x` für `3·(1/2) + 3·x`, `(x + 2)/3` für `(3·(x/3) + 2)/3`, `3/4` für `(3/2)/2`, `80` für `64 + 16`, `e^(2·x)` für `(eˣ)²`.
- **Kein `i`, wo der Wert reell ist**: `eˣ·(2·sin(x) + 3·cos(x))` bleibt mit `simplify` so stehen, Mathcad schreibt Potenzen von `e` mit `i`. `ln(2 − cos(a))` für `ln(cos(a) − 2) − π·1i`.
- **Zahlen statt langer Wurzeln**: Lösungen, die Wurzeln über mehrere Zeilen brauchen (aus einer Gleichung dritten Grades, in Transformationen), sind Zahlen mit 20 Stellen.
- **Reihenfolge und Klammern** in längeren Summen, in Polynomen, die bis zu einem Namen integriert wurden (`a³/6 + 2·a − 3·a²/2` für `a²·(a − 9)/6 + 2·a`), in Integralen der dritten Potenzen von `sin` und `cos`, in Summen mit `combin`.
- **Welche Lösung**: ab Grad 5 die Reihenfolge eines Paars komplexer Lösungen; welche gezeigt wird, wenn es unendlich viele gibt (`x·sin(x) = 1`, `cos(x) = x/5`).
- Mit `float` fällt an manchen Stellen ein Faktor `1.0` weg, und eine ganze Zahl bleibt ohne `.0`, wenn nur eine Grenze ein Komma hatte.

## Tippen
Geht in Mathcad nicht oder nicht so:
- **`²` und `³`** (AltGr+2, AltGr+3) sind Potenzen. In Mathcad sind es Buchstaben: `x²` ist dort ein Name. Nimm dort `^`.
- **`@`** oder `Strg+2` fügt ein Diagramm ein; in Mathcad geht nur `Strg+2` oder der Knopf.
- **`|x|+2`** kann man so tippen, wie man es liest. In Mathcad öffnet das zweite `|` ein weiteres Paar (`|x·|2+▯||`): Geh dort stattdessen mit → aus dem ersten hinaus.
- `.5..2` ist ein Bereich; in Mathcad wird es ein Name, tippe dort also `0.5..2`.
- `Strg+Umschalt+B` fügt ein Bild ein. `Esc` verlässt eine Formel, eine Kopf- oder Fußzeile. `F5` berechnet das ganze Blatt (in Mathcad `Strg+F5`).

Geht in Mathcad, hier nicht:
- Was man gleich nach `=` tippt, ist dort eine Einheit. Hier passiert nichts.
- `Strg+P` druckt dort. Hier fragt es, wohin ein PDF geschrieben werden soll, und `Strg+Umschalt+P` druckt.

Kleine Unterschiede:
- Hat man eine Formel verlassen, nimmt Rückgängig sie als Ganzes zurück; in Mathcad Taste für Taste.
- `Strg+Umschalt+←` und `→` wählen Teile einer Formel aus; in Mathcad verlässt der Cursor die Formel. In einem Text wählt Umschalt mit einer Pfeiltaste eine Formel aus wie einen Buchstaben; in Mathcad geht es in sie hinein.
- Beim Suchen geht Tab ins Feld für die Ersetzung; in Mathcad verlässt es das Feld.

## Texte, Bilder, Kopf- und Fußzeilen
- Eingefügter Text kommt ohne seine Formatierung. In Texten gibt es keine Bilder.
- Dateien kann man aufs Fenster ziehen: Ein Bild landet dort, wo man es loslässt, ein Arbeitsblatt öffnet sich in einem eigenen Fenster. Registerkarten für Arbeitsblätter gibt es nicht.
- Ein angeklicktes Bild hat ein Menü mit „Löschen“.
- Kopf- und Fußzeilen: Wählt man eine andere Form der Seitenzahl oder des Datums, ersetzt sie die alte; in Mathcad muss man die alte zuerst entfernen. Eine Seitenzahl kann man an jeder Stelle anfassen und ziehen.

## Fenster und Aussehen
- Hypatia hat sein eigenes Aussehen. Registerkarten, Gruppen und ihre Reihenfolge sind die von Mathcad, ohne das, was Hypatia nicht hat. In einem schmalen Fenster kommt man mit ◂ und ▸ oder dem Mausrad zu den anderen Gruppen.
- Das Mausrad mit Umschalt bewegt seitwärts. Bereiche neben dem Papier (aus einer Datei) werden gezeichnet und sind erreichbar.
- Andere Schriften: Eine Formel kann etwas breiter oder schmaler sein als in Mathcad. Die Zeilen eines Textes brechen an denselben Stellen um.
- Eine logarithmische Achse über sehr viele Zehnerpotenzen hat andere Zahlen daneben (über 13 Zehnerpotenzen 7 statt 8).

## Grenzen
Eine Formel kann 200 Ebenen tief sein. Ergebnisse, die die Datei zu groß oder zu tief machen würden, werden nicht gespeichert, sondern neu berechnet. Ein Bild oder ein anderer Teil einer Datei darf 64 MB haben, die ganze Datei 512 MB, alle Bilder zusammen
100 Millionen Pixel. Ein Bereich vor `→` darf 10 000 Werte haben, ein PDF 300 Seiten.
