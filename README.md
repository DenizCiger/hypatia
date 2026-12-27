# Hypatia

Ein Rechenblatt für Windows, Mac und Linux, das sich wie Mathcad Prime 11 bedienen lässt: Du schreibst Formeln dorthin aufs Papier, wo du sie haben willst, `=` rechnet aus,
`→` rechnet mit Buchstaben. Hypatia liest und schreibt die `.mcdx`-Dateien von Mathcad.

Gedacht ist es zum Üben daheim, auf jedem Computer, wenn die Prüfung in Mathcad geschrieben wird: dieselben Tasten, der Cursor an denselben Stellen, dieselben Ergebnisse.

![Eine Funktion, ihre Nullstellen, ihr Tiefpunkt, eine Fläche und ein Diagramm in Hypatia](docs/pictures/first-task.png)

*In English: Hypatia is a math worksheet for Windows, macOS and Linux that handles like Mathcad Prime 11 and reads and writes its files. The program and its documents are in German; those for developers are in English, see [CONTRIBUTING.md](CONTRIBUTING.md).*

> Hypatia ist ein eigenes, freies Projekt. Es wird nicht von PTC gemacht, unterstützt oder geprüft und hat mit der Firma nichts zu tun. Mathcad und Mathcad Prime sind Marken von PTC Inc.
> oder ihren Tochterfirmen; sie werden hier nur genannt, um zu sagen, womit Hypatia vergleichbar ist und welche Dateien es liest.

## Stand
**Beta.** Was man in der Schule braucht, ist da und wurde mit mehreren Tausend Formeln mit Mathcad verglichen:

- der Formeleditor mit den Tasten und Menüs von Mathcad, Texte mit Formeln und Listen, Bilder, Kopf- und Fußzeilen, PDF und Drucken
- Zahlen, komplexe Zahlen, Vektoren und Matrizen, Bereiche, Ableitungen, Integrale, Summen, Produkte, Grenzwerte, Statistik und Verteilungen
- `→` mit `solve`, `simplify`, `expand`, `factor`, `float`, `substitute`, `assume`, `laplace`, `fourier` und anderen
- x-y-Diagramme

Es fehlen unter anderem **Einheiten, Programme und Lösungsblöcke**. Eine Datei, in der sie vorkommen, kann man öffnen und speichern, ohne dass sie verloren gehen.
Alles, was anders ist als in Mathcad, steht in [DIFFERENCES.md](docs/DIFFERENCES.md). Lies vor einer Prüfung wenigstens den Anfang davon.

Deine Arbeit wird alle zwei Sekunden gesichert und ist nach einem Absturz wieder da. Bevor Hypatia eine Datei zum ersten Mal überschreibt, hebt es die alte als `name.bak` auf.

![Statistik, eine Matrix und ein Gleichungssystem in Hypatia](docs/pictures/second-sheet.png)

## Installieren
### Windows und Mac
Bei den **[Releases](https://github.com/DenizCiger/hypatia/releases)** die Datei für deinen Computer herunterladen. Alles ist dabei, sonst musst du nichts installieren.

| Computer | Datei |
|---|---|
| Windows 10 oder 11 | `…-Windows-Setup.exe` installiert Hypatia (ohne Administrator). `…-Windows.zip` geht auch: **ganz** entpacken, dann `Hypatia.exe` starten |
| Mac mit Apple-Chip (M1 oder neuer), macOS 14 oder neuer | `…-Mac-Apple.dmg`: öffnen und Hypatia in „Programme“ ziehen |
| Mac mit Intel-Prozessor, macOS 15 oder neuer | `…-Mac-Intel.dmg`, genauso |

Beim ersten Start kommt eine Warnung, weil Hypatia nicht signiert ist; das kostet Geld.
- **Windows**: „Weitere Informationen“, dann „Trotzdem ausführen“.
- **Mac**: die Meldung schließen, dann Systemeinstellungen → Datenschutz & Sicherheit → ganz unten „Dennoch öffnen“.
  Hilft das nicht, im Terminal: `xattr -dr com.apple.quarantine /Applications/Hypatia.app`

Auf dem Mac ist `cmd` das, was hier `Strg` heißt, und die Wahltaste ist `AltGr`. Arbeitsblätter öffnest du mit `cmd+O` oder ziehst sie ins Fenster; ein Doppelklick geht dort noch nicht.

### Linux
Hypatia wird auf deinem Computer gebaut. Das dauert ungefähr 5 Minuten und braucht 3 GB Platz.
Außer Hypatia brauchst du **FriCAS**, ein freies Programm, das die Ergebnisse von `→` berechnet. Die Befehle hier installieren es gleich mit.

#### Arch Linux und Verwandte
```sh
sudo pacman -S --needed git base-devel
git clone https://github.com/DenizCiger/hypatia.git
cd hypatia/packaging
makepkg -si
```
Wenn `makepkg` fragt, welches Paket `cargo` bereitstellen soll, nimm `rust`. Entfernen: `sudo pacman -R hypatia`.

#### Ubuntu 24.04 und 26.04
```sh
sudo apt update
sudo apt install git build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-0 rustup fricas zenity
rustup default stable
git clone https://github.com/DenizCiger/hypatia.git
cd hypatia
cargo build --release --locked -p hypatia
packaging/install
```
Das installiert nur für dich, nach `~/.local`; für alle am Computer: `sudo packaging/install /usr/local`. Entfernen: `packaging/install -r` (oder `sudo packaging/install -r /usr/local`).
Im Menü ist Hypatia sofort; für den Befehl `hypatia` im Terminal musst du dich vielleicht einmal ab- und wieder anmelden.

#### Andere Distributionen
Nicht ausprobiert. Du brauchst Rust 1.95 oder neuer ([rustup.rs](https://rustup.rs)), einen C-Compiler, `pkg-config`, die Entwicklungsdateien von `libxkbcommon`, FriCAS und
für den Dateidialog `zenity` oder ein Desktop-Portal; danach die letzten vier Zeilen von oben.

## Eine erste Aufgabe
*Wo ist f(x) = x² − 4·x + 3 null, wo ist der tiefste Punkt, und wie groß ist die Fläche zwischen der Kurve und der x-Achse?*

Starte **Hypatia** aus dem Menü oder mit `hypatia` im Terminal. Klick auf das Raster: Ein blaues Kreuz zeigt, wo die nächste Formel hinkommt. Dann tippe. → ist die Pfeiltaste.

| Tippen | Das siehst du |
|---|---|
| `f(x):x^2` → `-4*x+3` Eingabe | `f(x) := x² − 4·x + 3`. `:` definiert; → verlässt die Hochzahl |
| `f(5)=` Eingabe Eingabe | `f(5) = 8` |
| `f(x)` `Strg+.` `solve,x` Eingabe Eingabe | die Nullstellen, 3 und 1 |
| `Strg+Umschalt+D` `x` → → `f(x)` `Strg+.` `solve,x` Eingabe Eingabe | wo die Ableitung null ist: 2 |
| `Strg+Umschalt+I` `1` → → `3` → `f(x)` → → `x=` Eingabe Eingabe | das Integral von 1 bis 3: −1.333. Die Fläche ist also 4/3 |
| `Strg+2` `f(x)` Tab Tab `x` Eingabe | das Diagramm |

Nach einer hohen Formel zweimal Eingabe drücken, sonst stößt die nächste an. Klick in eine Formel, um sie zu ändern: Alles darunter wird sofort neu berechnet.
`Strg+S` speichert, `Strg+Z` macht rückgängig, `F2` zeigt alle Funktionen, und alles gibt es auch oben im Menüband.

Mehr Blätter zum Anschauen sind bei den [Beispielen](examples/README.md), alle Tasten in [KEYMAP.md](docs/KEYMAP.md).

**Es gelten die Tasten deiner Tastatur**: Ein Zeichen tippst du wie überall sonst, und ein Tastenkürzel ist `Strg` mit der Taste, die sein Zeichen schreibt. `Strg+#` ist also
auf einer US-Tastatur Strg+Umschalt+3, und `Strg+Umschalt+D` ist überall dasselbe. Die Kürzel selbst sind die vom deutschen Mathcad. Auf einer US-Tastatur gibt es für vier davon keine
Taste: `≡`, den Ableitungsstrich, das Produkt und die Norm. Nimm dafür das Menüband.

## Wenn etwas nicht geht
- **„FriCAS fehlt“ und `?` hinter `→`**: Unter Windows das ZIP ganz entpacken, unter Linux das Paket `fricas` installieren, wie es in der Meldung steht, und `F5` drücken. Alles andere geht auch ohne.
- **`cargo` verlangt ein neueres Rust**: `rustup update stable`.
- **Das Fenster bleibt schwarz oder geht nicht auf**: Starte einmal mit `ICED_BACKEND=tiny-skia hypatia`, das geht ohne die Grafikkarte. Wenn das hilft, melde es bitte mit dem Namen der Karte.
- **Kein Dateidialog unter Linux**: Installiere `zenity`.

Etwas anderes gefunden? Wenn es nicht in [DIFFERENCES.md](docs/DIFFERENCES.md) steht, ist es ein Fehler, und eine [Meldung](https://github.com/DenizCiger/hypatia/issues/new/choose) ist willkommen:
was du getippt hast, was du gesehen hast, was Mathcad zeigt und was `hypatia --version` ausgibt (im Fenster steht die Version, wenn die Maus auf der Meldung ganz unten bleibt).
Sicherheitslücken meldest du bitte [nicht öffentlich](SECURITY.md).

## Mitmachen
[CONTRIBUTING.md](CONTRIBUTING.md) (auf Englisch) erklärt, wie man anfängt und testet; Mathcad braucht man dafür nicht. Nichts hier stammt aus Mathcad, weder Code noch Schriften, Symbole oder Texte, und das muss so bleiben.
In [PLAN.md](docs/PLAN.md) stehen der Aufbau, die Entscheidungen und was offen ist, ebenfalls auf Englisch. Was in welcher Version neu ist: [CHANGELOG.md](CHANGELOG.md).

## Lizenz
Hypatia ist freie Software unter der [GNU General Public License, Version 3](LICENSE). Du darfst es verwenden, ändern und weitergeben; wer eine geänderte Version weitergibt, gibt auch ihren
Quelltext weiter, unter derselben Lizenz. Es gibt keine Garantie.

Bibliotheken und Schriften von anderen und ihre Lizenzen: [LICENCES.md](docs/LICENCES.md) und [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
