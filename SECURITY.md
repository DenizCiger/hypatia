# Sicherheit

## Eine Lücke melden
Bitte **nicht in ein öffentliches Issue schreiben**. Auf der Seite des Projekts bei GitHub: *Security* → *Report a vulnerability*. Das sieht nur, wer das Projekt betreut. Deutsch oder Englisch.

Wenn es den Knopf nicht gibt, öffne ein Issue, in dem nur steht, dass du eine Lücke gefunden hast, aber nicht, welche. Du erfährst dann, wohin du sie schicken kannst.

Schreib dazu, welche Version es ist (`hypatia --version`) und was passiert, und häng die Datei an, die es auslöst, falls es eine gibt. Das hier macht eine Person in ihrer Freizeit: Eine Antwort kann ein paar Tage dauern.
Bitte warte mit dem Veröffentlichen, bis es eine Version ohne die Lücke gibt. Wenn du möchtest, wirst du im Changelog genannt.

Betreut wird nur die neueste Version.

## Was eine Lücke ist
Arbeitsblätter kommen von anderen: per Mail, vom Server der Schule. **Eines zu öffnen darf nie mehr tun, als es anzuzeigen.** Eine Lücke ist also zum Beispiel:

- eine Datei (`.mcdx` oder ein Bild darin), die ein Programm startet oder Dateien liest oder schreibt, außer denen, die du selbst speicherst
- eine Formel oder ein Name in einer Datei, womit ein eigener Befehl zu FriCAS durchkommt. FriCAS kann Programme starten; deshalb bekommt es nur geprüfte Zahlen,
  die Operatoren und Funktionen, die wir kennen, und `v1`, `v2`, … anstelle der Namen
- etwas in der Zwischenablage oder etwas, das aufs Fenster gezogen wird, das so etwas tut

Eine Datei, bei der Hypatia abstürzt, hängt oder den Speicher füllt, ist ein Fehler und keine Lücke: Dafür reicht ein normales Issue. Es gibt Grenzen dagegen (siehe das Ende von [DIFFERENCES.md](docs/DIFFERENCES.md)).

## Gut zu wissen
- Hypatia verwendet das Internet nicht: Es sucht keine Updates und schickt niemandem etwas, auch nicht nach einem Absturz.
- Nicht gespeicherte Arbeit liegt in `~/.local/state/hypatia/recovery`, die alte Version einer Datei daneben als `name.bak`. Beides ist so lesbar wie deine anderen Dateien.
- In Dateien, die Mathcad gespeichert hat, steht, wer sie gemacht hat, und Hypatia lässt das drin. Denk daran, bevor du eine weitergibst oder an ein Issue hängst.
